//! The control channel: how `orither --mcp` reaches the running Orither. A Unix socket at
//! `$XDG_RUNTIME_DIR/orither/control.sock` (the folder 0700, the socket 0600, and only this
//! user's processes let in), or a named pipe of this user's on Windows.
//!
//! One JSON object a line each way. The client asks for tools by name; it never names a
//! feature or a method, so nothing reaches the phone that the catalogue does not offer:
//!
//! ```text
//! → {"id": 1, "op": "tool", "name": "calls_dial", "arguments": {"number": "…"}, "client": "Claude Code"}
//! → {"op": "cancel", "of": 1}
//! ← {"id": 1, "ok": {"content": [{"type": "text", "text": "…"}]}}
//! ← {"id": 1, "error": "The person said no."}
//! ```

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    sync::{mpsc, oneshot},
    task::AbortHandle,
};

use super::mcp::Backend;

/// A line on the control channel is at most this long: a file to write, in base64, and more.
pub const LONGEST_LINE: usize = 32 * 1024 * 1024;

/// Where the running Orither listens, unless told otherwise.
#[cfg(unix)]
pub fn default_path() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|dir| !dir.is_empty())?;
    Some(PathBuf::from(runtime).join("orither").join("control.sock"))
}

/// This user's pipe. Pipes share one namespace on a computer, so the name carries the account's
/// SID, which no two accounts have in common, unlike their names once made fit for a pipe.
#[cfg(windows)]
pub fn default_path() -> Option<PathBuf> {
    let sid = windows_pipe::my_sid().ok()?;
    Some(PathBuf::from(format!(r"\\.\pipe\orither-control-{sid}")))
}

/// Reads a line, at most [`LONGEST_LINE`] long; the rest of a longer one is skipped.
pub async fn read_line(input: &mut (impl AsyncBufRead + Unpin), line: &mut Vec<u8>) -> std::io::Result<usize> {
    let mut total = 0;
    loop {
        let buffer = input.fill_buf().await?;
        if buffer.is_empty() {
            return Ok(total);
        }
        let (used, ended) = match buffer.iter().position(|byte| *byte == b'\n') {
            Some(at) => (at + 1, true),
            None => (buffer.len(), false),
        };
        if line.len() < LONGEST_LINE {
            line.extend_from_slice(&buffer[..used.min(LONGEST_LINE - line.len())]);
        }
        input.consume(used);
        total += used;
        if ended {
            return Ok(total);
        }
    }
}

/// Writes each line it is handed, in order, until the channel or the writer closes.
fn writer(mut output: impl AsyncWrite + Unpin + Send + 'static) -> mpsc::UnboundedSender<Value> {
    let (send, mut lines) = mpsc::unbounded_channel::<Value>();
    tokio::spawn(async move {
        while let Some(line) = lines.recv().await {
            let mut text = line.to_string();
            text.push('\n');
            if output.write_all(text.as_bytes()).await.is_err() || output.flush().await.is_err() {
                break;
            }
        }
    });
    send
}

// The app's side.

/// Runs one tool for one client, as the app does it.
#[async_trait]
pub trait Runner: Send + Sync + 'static {
    async fn run(&self, name: String, arguments: Value, client: String) -> Result<Vec<Value>, String>;
}

/// Serves one client until it hangs up. Its calls run side by side; any still running when it
/// hangs up stop, which takes back a question still shown to the person.
pub async fn serve_client(stream: impl AsyncRead + AsyncWrite + Send + 'static, runner: Arc<dyn Runner>) {
    let (read, write) = tokio::io::split(stream);
    let answers = writer(write);
    let running: Arc<Mutex<HashMap<u64, AbortHandle>>> = Arc::default();
    let mut read = BufReader::new(read);
    let mut line = Vec::new();
    loop {
        line.clear();
        match read_line(&mut read, &mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let Ok(request) = serde_json::from_slice::<Value>(&line) else {
            let _ = answers.send(json!({ "id": null, "error": "Orither read no request there" }));
            continue;
        };
        match request["op"].as_str() {
            Some("cancel") => {
                if let Some(task) = request["of"].as_u64().and_then(|of| running.lock().unwrap().remove(&of)) {
                    task.abort();
                }
            }
            Some("tool") => {
                let Some(id) = request["id"].as_u64() else { continue };
                let name = request["name"].as_str().unwrap_or_default().to_owned();
                let arguments = request.get("arguments").cloned().unwrap_or(Value::Null);
                let client = request["client"].as_str().unwrap_or("An AI tool").to_owned();
                let (runner, answers, tracked) = (runner.clone(), answers.clone(), running.clone());
                let mut tasks = running.lock().unwrap();
                let task = tokio::spawn(async move {
                    let answer = match runner.run(name, arguments, client).await {
                        Ok(content) => json!({ "id": id, "ok": { "content": content } }),
                        Err(why) => json!({ "id": id, "error": why }),
                    };
                    tracked.lock().unwrap().remove(&id);
                    let _ = answers.send(answer);
                });
                tasks.insert(id, task.abort_handle());
            }
            _ => {
                let _ = answers.send(json!({ "id": request.get("id"), "error": "Orither knows no such request" }));
            }
        }
    }
    for (_, task) in running.lock().unwrap().drain() {
        task.abort();
    }
}

/// Listens where [`default_path`] says, for as long as the app runs, and hands each client of
/// this user's to `runner`. Returns where it listens.
#[cfg(unix)]
pub fn listen(runner: Arc<dyn Runner>) -> anyhow::Result<PathBuf> {
    let path = anyhow::Context::context(default_path(), "no runtime folder (XDG_RUNTIME_DIR), so AI tools cannot reach Orither")?;
    listen_at(path, runner)
}

/// Listens at a socket of this user's alone, in a folder that is theirs alone.
#[cfg(unix)]
pub fn listen_at(path: PathBuf, runner: Arc<dyn Runner>) -> anyhow::Result<PathBuf> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    use anyhow::{Context, bail};

    let folder = path.parent().context("the socket needs a folder")?;
    std::fs::create_dir_all(folder).context("making the control folder")?;
    let owner = std::fs::metadata(folder)?.uid();
    // SAFETY: getuid cannot fail and touches nothing.
    let me = unsafe { libc::getuid() };
    if owner != me {
        bail!("{} belongs to another user", folder.display());
    }
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    if path.exists() {
        if std::os::unix::net::UnixStream::connect(&path).is_ok() {
            bail!("another Orither already listens at {}", path.display());
        }
        std::fs::remove_file(&path).context("taking away a socket left behind")?;
    }
    let listener = tokio::net::UnixListener::bind(&path).with_context(|| format!("listening at {}", path.display()))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else { continue };
            // The folder already keeps others out; this says so again, for each client.
            match stream.peer_cred() {
                Ok(peer) if peer.uid() == me => {}
                Ok(peer) => {
                    tracing::warn!("refused a control connection from user {}", peer.uid());
                    continue;
                }
                Err(err) => {
                    tracing::warn!("refused a control connection: {err}");
                    continue;
                }
            }
            tokio::spawn(serve_client(stream, runner.clone()));
        }
    });
    Ok(path)
}

#[cfg(windows)]
pub fn listen(runner: Arc<dyn Runner>) -> anyhow::Result<PathBuf> {
    use anyhow::Context;
    use tokio::net::windows::named_pipe::ServerOptions;

    let path = default_path().context("no pipe name")?;
    let name = path.to_string_lossy().into_owned();
    let make = move |first: bool| -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
        let mut options = ServerOptions::new();
        options.first_pipe_instance(first).reject_remote_clients(true);
        windows_pipe::create_for_me(&options, &name)
    };
    // The first instance fails if anyone else made a pipe of this name first.
    let mut server = make(true).with_context(|| format!("making the pipe {}", path.display()))?;
    tokio::spawn(async move {
        loop {
            // A client that gave up before it was taken leaves the instance useless.
            if let Err(err) = server.connect().await {
                tracing::debug!("the control pipe: {err}");
                server = renewed(&make).await;
                continue;
            }
            let connected = server;
            server = renewed(&make).await;
            tokio::spawn(serve_client(connected, runner.clone()));
        }
    });
    Ok(path)
}

/// The pipe's next instance. Making one can fail while Windows is short of something, so it
/// tries again, ever more slowly, rather than leave AI tools without Orither until a restart.
#[cfg(windows)]
async fn renewed(
    make: &impl Fn(bool) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeServer>,
) -> tokio::net::windows::named_pipe::NamedPipeServer {
    let mut wait = std::time::Duration::from_millis(100);
    loop {
        match make(false) {
            Ok(server) => return server,
            Err(err) => {
                tracing::warn!("the control pipe: {err}, trying again in {wait:?}");
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(std::time::Duration::from_secs(60));
            }
        }
    }
}

/// A pipe only this user can open: its access list names this user and the system, no one else.
#[cfg(windows)]
mod windows_pipe {
    use std::ffi::c_void;

    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use windows::{
        Win32::{
            Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree},
            Security::{
                Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
                GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
            },
            System::Threading::{GetCurrentProcess, OpenProcessToken},
        },
        core::{HSTRING, PWSTR},
    };

    pub fn my_sid() -> std::io::Result<String> {
        // SAFETY: plain token queries on this process's own token, into buffers sized as asked.
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
            let mut needed = 0u32;
            let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
            let mut buffer = vec![0u8; needed as usize];
            let read = GetTokenInformation(token, TokenUser, Some(buffer.as_mut_ptr().cast()), needed, &mut needed);
            let _ = CloseHandle(token);
            read?;
            let user = &*(buffer.as_ptr() as *const TOKEN_USER);
            let mut text = PWSTR::null();
            ConvertSidToStringSidW(user.User.Sid, &mut text)?;
            let sid = text.to_string().map_err(|_| std::io::Error::other("an unreadable SID"))?;
            let _ = LocalFree(Some(HLOCAL(text.0.cast())));
            Ok(sid)
        }
    }

    pub fn create_for_me(options: &ServerOptions, name: &str) -> std::io::Result<NamedPipeServer> {
        let sddl = HSTRING::from(format!("D:P(A;;GA;;;SY)(A;;GA;;;{})", my_sid()?));
        // SAFETY: the descriptor is made by Windows from a fixed text, lives until the pipe is
        // made, and is freed after; the attributes point at it for that call only.
        unsafe {
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut descriptor, None)?;
            let mut attributes = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let made = options.create_with_security_attributes_raw(name, (&mut attributes as *mut SECURITY_ATTRIBUTES).cast::<c_void>());
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
            made
        }
    }
}

// The client's side, in `orither --mcp`.

/// One connection to the running Orither, opened at the first tool call and again after it ends.
pub struct Client {
    path: Option<PathBuf>,
    connection: tokio::sync::Mutex<Option<Connection>>,
    next: AtomicU64,
}

/// The callers waiting for an answer, by request; none at all once the connection ended.
type Waiting = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Value>>>>>;

#[derive(Clone)]
struct Connection {
    requests: mpsc::UnboundedSender<Value>,
    waiting: Waiting,
}

impl Connection {
    fn alive(&self) -> bool {
        self.waiting.lock().unwrap().is_some() && !self.requests.is_closed()
    }
}

/// Tells Orither a call is no longer wanted, should the caller stop waiting for it.
struct Pending {
    id: u64,
    requests: mpsc::UnboundedSender<Value>,
    answered: bool,
}

impl Drop for Pending {
    fn drop(&mut self) {
        if !self.answered {
            let _ = self.requests.send(json!({ "op": "cancel", "of": self.id }));
        }
    }
}

const NOT_RUNNING: &str = "Orither is not running on this computer, so its tools cannot be used now. Start Orither, then try again.";

impl Client {
    /// `path` overrides where Orither is looked for, as `--socket` or `ORITHER_CONTROL` say.
    pub fn new(path: Option<PathBuf>) -> Self {
        let path = path.or_else(|| std::env::var_os("ORITHER_CONTROL").filter(|path| !path.is_empty()).map(PathBuf::from));
        Self { path, connection: tokio::sync::Mutex::new(None), next: AtomicU64::new(1) }
    }

    fn path(&self) -> Result<PathBuf, String> {
        self.path.clone().or_else(default_path).ok_or_else(|| {
            "Orither's control channel cannot be found: XDG_RUNTIME_DIR is not set. Start this server with --socket and the path of control.sock in Orither's runtime folder.".into()
        })
    }

    async fn connection(&self) -> Result<Connection, String> {
        let mut held = self.connection.lock().await;
        if let Some(connection) = held.as_ref().filter(|connection| connection.alive()) {
            return Ok(connection.clone());
        }
        let path = self.path()?;
        let connection = open(&path).await.map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => NOT_RUNNING.to_owned(),
            std::io::ErrorKind::PermissionDenied => format!("Orither's control channel at {} belongs to another user.", path.display()),
            _ => format!("Orither could not be reached at {}: {err}", path.display()),
        })?;
        *held = Some(connection.clone());
        Ok(connection)
    }
}

#[cfg(unix)]
async fn open(path: &std::path::Path) -> std::io::Result<Connection> {
    Ok(connect(tokio::net::UnixStream::connect(path).await?))
}

#[cfg(windows)]
async fn open(path: &std::path::Path) -> std::io::Result<Connection> {
    use tokio::net::windows::named_pipe::ClientOptions;
    let name = path.to_string_lossy();
    // A pipe whose every instance is busy says so; another comes within moments.
    for _ in 0..50 {
        match ClientOptions::new().open(&*name) {
            Ok(pipe) => return Ok(connect(pipe)),
            Err(err) if err.raw_os_error() == Some(231) => tokio::time::sleep(std::time::Duration::from_millis(20)).await,
            Err(err) if err.raw_os_error() == Some(2) => return Err(std::io::ErrorKind::NotFound.into()),
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::other("every instance of Orither's pipe stayed busy"))
}

/// Starts reading answers from a connected stream, and hands each to its caller.
fn connect(stream: impl AsyncRead + AsyncWrite + Send + 'static) -> Connection {
    let (read, write) = tokio::io::split(stream);
    let requests = writer(write);
    let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));
    let answers = waiting.clone();
    tokio::spawn(async move {
        let mut read = BufReader::new(read);
        let mut line = Vec::new();
        loop {
            line.clear();
            match read_line(&mut read, &mut line).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let Ok(answer) = serde_json::from_slice::<Value>(&line) else { continue };
            let Some(id) = answer["id"].as_u64() else { continue };
            let waiter = answers.lock().unwrap().as_mut().and_then(|waiting| waiting.remove(&id));
            if let Some(waiter) = waiter {
                let _ = waiter.send(answer);
            }
        }
        // Every caller still waiting hears that Orither went, by its sender going.
        answers.lock().unwrap().take();
    });
    Connection { requests, waiting }
}

#[async_trait]
impl Backend for Client {
    async fn tool(&self, name: &str, arguments: Value, client: &str) -> Result<Vec<Value>, String> {
        let connection = self.connection().await?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (send, answer) = oneshot::channel();
        match connection.waiting.lock().unwrap().as_mut() {
            Some(waiting) => waiting.insert(id, send),
            None => return Err(NOT_RUNNING.into()),
        };
        let request = json!({ "id": id, "op": "tool", "name": name, "arguments": arguments, "client": client });
        connection.requests.send(request).map_err(|_| NOT_RUNNING.to_owned())?;
        let mut pending = Pending { id, requests: connection.requests.clone(), answered: false };
        let answer = answer.await.map_err(|_| "Orither stopped while this was under way.".to_owned())?;
        pending.answered = true;
        match (answer.get("ok"), answer.get("error")) {
            (Some(ok), _) => Ok(ok["content"].as_array().cloned().unwrap_or_default()),
            (None, Some(error)) => Err(error.as_str().unwrap_or("Orither could not do this.").to_owned()),
            (None, None) => Err("Orither gave an answer this server cannot read.".into()),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Duration;

    use super::*;

    /// Says what it ran, slowly for `slow`.
    struct Echo {
        stopped: Arc<Mutex<Vec<String>>>,
    }

    struct Stops(Arc<Mutex<Vec<String>>>, String);

    impl Drop for Stops {
        fn drop(&mut self) {
            self.0.lock().unwrap().push(self.1.clone());
        }
    }

    #[async_trait]
    impl Runner for Echo {
        async fn run(&self, name: String, arguments: Value, client: String) -> Result<Vec<Value>, String> {
            let _stops = Stops(self.stopped.clone(), name.clone());
            match name.as_str() {
                "slow" => {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    Ok(vec![])
                }
                "no" => Err("The person said no.".into()),
                _ => Ok(vec![json!({ "type": "text", "text": format!("{name} {arguments} {client}") })]),
            }
        }
    }

    #[tokio::test]
    async fn a_client_reaches_the_app_and_a_call_it_gives_up_stops_there() {
        let folder = std::env::temp_dir().join(format!("orither-control-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("control.sock");
        let _ = std::fs::remove_file(&path);
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        let stopped = Arc::new(Mutex::new(Vec::new()));
        let runner: Arc<dyn Runner> = Arc::new(Echo { stopped: stopped.clone() });
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                tokio::spawn(serve_client(stream, runner.clone()));
            }
        });

        let client = Client::new(Some(path.clone()));
        let said = client.tool("phones_list", json!({}), "Claude Code").await.unwrap();
        assert_eq!(said[0]["text"], "phones_list {} Claude Code");
        assert_eq!(client.tool("no", json!({}), "x").await.unwrap_err(), "The person said no.");

        // A call the client stops waiting for is stopped in the app too.
        let given_up = tokio::time::timeout(Duration::from_millis(200), client.tool("slow", json!({}), "x")).await;
        assert!(given_up.is_err());
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(stopped.lock().unwrap().contains(&"slow".to_owned()), "the app went on with a call nobody wanted");

        // Without Orither, a plain sentence.
        let nowhere = Client::new(Some(folder.join("none.sock")));
        assert_eq!(nowhere.tool("phones_list", json!({}), "x").await.unwrap_err(), NOT_RUNNING);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[tokio::test]
    async fn a_long_line_is_cut_not_held_whole() {
        let text = [vec![b'a'; LONGEST_LINE + 10], b"\nnext\n".to_vec()].concat();
        let mut input = BufReader::new(text.as_slice());
        let mut line = Vec::new();
        assert_eq!(read_line(&mut input, &mut line).await.unwrap(), LONGEST_LINE + 11);
        assert_eq!(line.len(), LONGEST_LINE);
        line.clear();
        read_line(&mut input, &mut line).await.unwrap();
        assert_eq!(line, b"next\n");
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    #[test]
    fn the_pipe_is_named_after_the_account() {
        let path = super::default_path().unwrap().to_string_lossy().into_owned();
        assert!(path.starts_with(r"\\.\pipe\orither-control-S-1-"), "{path}");
    }
}
