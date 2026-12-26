//! The helper program, `orither-whatsapp` (`helpers/whatsapp`), and how Orither
//! speaks with it: one line of JSON each way per message.
//!
//! - Orither says `{"do":"send","n":1,"chat":"<jid>","text":"…"}` and other
//!   orders (`download`, `picture`, `read`, `chat_set`, …), each with a number
//!   `n` the answer carries back, and `{"do":"sign_out"}` to unlink. A `send`
//!   that has not gone yet never goes once `{"do":"take_back","id":…}` named it.
//! - The helper says `{"event":"qr","code":"…"}` (to scan, a new one now and
//!   then), `{"event":"pair_code","code":"ABCD-EFGH"}` (to type on the phone),
//!   `{"event":"account","id","name","phone"}` as it starts, if the keys have
//!   one, `{"event":"linked",…}`, the same, at each connection, `connecting` when it is lost, `caught_up` once what waited meanwhile has come, and
//!   `{"event":"answer","n":1,…}` or `{"event":"answer","n":1,"error":"…"}`.
//!   `{"event":"gone","why"}` says the phone unlinked it (after `sign_out`
//!   with `told`: whether WhatsApp confirmed it), and
//!   `{"event":"stopped","why"}` that WhatsApp ended the session for good.
//! - Chats: `same` (the ids of one person), `name`, `chat`, `chat_state`,
//!   `message`, `better` (a better copy of a picture), `edit`, `deleted`,
//!   `deleted_for_me`, `reaction`, `vote`, `receipt`, `read_elsewhere`,
//!   `played`, `cleared`, `typing`, `presence`, `picture`, `older`.
//!
//! `ORITHER_WHATSAPP_ONLY_TO` in Orither's surroundings turns the helper's guard
//! on (`helpers/whatsapp/src/guard.rs`): messages go only to the chats in that
//! file. The helper then says `{"event":"guard","allowed":[…]}` first of all,
//! and one that does not is ended before it is asked anything.
//!
//! What every event means is in [`super::store`], which keeps what they say.

use std::{
    collections::HashMap,
    fmt,
    fs::{self, File},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt},
    sync::{mpsc, oneshot},
};

pub const NAME: &str = if cfg!(windows) { "orither-whatsapp.exe" } else { "orither-whatsapp" };

/// Where the helper is: beside Orither's own program, where an installer puts
/// a Tauri sidecar; in a development build, also in its own workspace's build.
pub fn find(exe: Option<PathBuf>) -> Option<PathBuf> {
    let exe = exe?;
    let folder = exe.parent()?;
    let beside = folder.join(NAME);
    if beside.is_file() {
        return Some(beside);
    }
    #[cfg(debug_assertions)]
    for up in folder.ancestors() {
        for kind in ["debug", "release"] {
            let built = up.join("helpers").join("whatsapp").join("target").join(kind).join(NAME);
            if built.is_file() {
                return Some(built);
            }
        }
    }
    None
}

/// The switch of the helper's guard, which the helper reads by itself.
const GUARD: &str = "ORITHER_WHATSAPP_ONLY_TO";

/// Whether this Orither is for tries on a real account, and may reach only the chats on a list.
pub fn guarded() -> bool {
    std::env::var_os(GUARD).is_some()
}

/// What Orither asks of the helper while it runs.
pub enum Order {
    /// An order with an answer.
    Ask { what: Value, done: oneshot::Sender<Result<Value>> },
    /// Unlinks Orither from the phone, then the helper ends. Says whether the
    /// helper said it was unlinked.
    SignOut { done: oneshot::Sender<bool> },
}

/// How long the helper has to say it is gone after signing out.
const SIGNING_OUT: std::time::Duration = std::time::Duration::from_secs(8);

/// The helper's log starts anew past this size; the one before is kept beside it.
const LOG: u64 = 1024 * 1024;

fn stopped() -> anyhow::Error {
    anyhow!("WhatsApp's helper stopped")
}

/// Why WhatsApp, or the helper, did not do something: a word for the kind of
/// reason, and what the library said. Shown, it is the reason in plain words.
#[derive(Debug)]
pub struct Refusal {
    pub kind: String,
    said: String,
    /// What the person can do about it, where only Orither knows.
    pub advice: Option<&'static str>,
}

impl Refusal {
    /// The helper's own reasons start with their word, as in "gone: 404".
    pub fn new(error: &str) -> Self {
        const KINDS: [&str; 8] = ["offline", "gone", "phone", "locked", "unreadable", "disk", "failed", "guarded"];
        let (kind, said) = error.split_once(": ").filter(|(kind, _)| KINDS.contains(kind)).unwrap_or(("", error));
        Self { kind: kind.to_owned(), said: said.to_owned(), advice: None }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind.as_str() {
            "offline" => f.write_str("WhatsApp is not connected right now."),
            "gone" => f.write_str("WhatsApp no longer has it, and neither does your phone."),
            "phone" | "locked" => write!(f, "WhatsApp no longer has it. {}", self.advice.unwrap_or("Open it on your phone.")),
            "unreadable" => f.write_str("Orither did not get what fetching it needs. Open it on your phone."),
            "disk" => write!(f, "It could not be kept on this computer: {}", self.said),
            "failed" => f.write_str("It could not be fetched. Try again."),
            "guarded" => f.write_str("This copy of Orither is for tries, and may not do that in this chat."),
            _ => write!(f, "WhatsApp did not do it: {}", self.said),
        }
    }
}

impl std::error::Error for Refusal {}

/// Speaks with the helper until it ends, or until Orither has no more orders,
/// which closes its input and so ends it. Every event goes to `heard`.
async fn talk<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(
    read: R,
    mut write: W,
    heard: mpsc::Sender<Value>,
    mut orders: mpsc::Receiver<Order>,
    guarded: bool,
) -> Result<()> {
    let mut lines = read.lines();
    if guarded {
        let first = lines.next_line().await.context("WhatsApp's helper could not be read")?.ok_or_else(stopped)?;
        let first: Value = serde_json::from_str(&first).unwrap_or_default();
        ensure!(first["event"] == "guard", "WhatsApp's helper has no guard, which this copy of Orither needs");
        if heard.send(first).await.is_err() {
            return Ok(());
        }
    }
    let mut waiting: HashMap<u64, oneshot::Sender<Result<Value>>> = HashMap::new();
    let mut n = 0u64;
    loop {
        tokio::select! {
            got = lines.next_line() => {
                let line = got.context("WhatsApp's helper could not be read")?.ok_or_else(stopped)?;
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                let event = v["event"].as_str().map(str::to_owned);
                match event.as_deref() {
                    Some("answer") => {
                        let answer = match v["error"].as_str() {
                            Some(error) => {
                                tracing::debug!("WhatsApp's helper refused: {error}");
                                Err(Refusal::new(error).into())
                            }
                            None => Ok(v.clone()),
                        };
                        if let Some(done) = v["n"].as_u64().and_then(|n| waiting.remove(&n)) {
                            let _ = done.send(answer);
                        }
                    }
                    Some(_) if heard.send(v).await.is_err() => return Ok(()),
                    _ => {}
                }
            }
            order = orders.recv() => match order {
                Some(Order::Ask { mut what, done }) => {
                    n += 1;
                    what["n"] = json!(n);
                    let said = what.to_string() + "\n";
                    if write.write_all(said.as_bytes()).await.is_err() || write.flush().await.is_err() {
                        let _ = done.send(Err(stopped()));
                        return Err(stopped());
                    }
                    waiting.insert(n, done);
                }
                Some(Order::SignOut { done }) => {
                    let _ = write.write_all(b"{\"do\":\"sign_out\"}\n").await;
                    let _ = write.flush().await;
                    // Until the helper says it is gone and ends.
                    let mut said = false;
                    let gone = async {
                        while let Ok(Some(line)) = lines.next_line().await {
                            if let Ok(v) = serde_json::from_str::<Value>(&line)
                                && v["event"] == "gone"
                            {
                                said = true;
                                let _ = heard.send(v).await;
                            }
                        }
                    };
                    let _ = tokio::time::timeout(SIGNING_OUT, gone).await;
                    let _ = done.send(said);
                    return Ok(());
                }
                // Orither stops it: its input closes as `write` goes, and it ends.
                None => return Ok(()),
            },
        }
    }
}

#[cfg(any(test, debug_assertions))]
pub use super::stand_in::StandIn;

#[derive(Clone)]
pub enum Way {
    /// The helper program, where it is (`None`: not with this Orither).
    Helper(Option<PathBuf>),
    #[cfg(any(test, debug_assertions))]
    StandIn(std::sync::Arc<StandIn>),
}

impl Way {
    /// The helper beside this program, or, in a development build started with
    /// `ORITHER_DEV_WHATSAPP=stand-in`, its stand-in.
    pub fn here() -> Self {
        #[cfg(debug_assertions)]
        if std::env::var("ORITHER_DEV_WHATSAPP").as_deref() == Ok("stand-in") {
            tracing::info!("WhatsApp: the helper's stand-in, with made-up chats");
            return Way::StandIn(std::sync::Arc::new(StandIn {
                linger: std::time::Duration::from_secs(6),
                only_to: std::env::var_os(GUARD).map(|list| {
                    let list = fs::read_to_string(list).unwrap_or_default();
                    list.lines().map(str::trim).filter(|line| !line.starts_with('#') && line.contains('@')).map(str::to_owned).collect()
                }),
                ..StandIn::default()
            }));
        }
        let found = find(std::env::current_exe().ok());
        // Another in its place, as the test session starts it with (tools/testbed/desktop.sh).
        #[cfg(debug_assertions)]
        let found = std::env::var_os("ORITHER_DEV_WHATSAPP_HELPER").map(PathBuf::from).or(found);
        match &found {
            Some(path) => tracing::info!("WhatsApp's helper: {}", path.display()),
            None => {
                tracing::info!("WhatsApp's helper ({NAME}) is not with this Orither, so its own client cannot link")
            }
        }
        Way::Helper(found)
    }

    pub fn is_missing(&self) -> bool {
        matches!(self, Way::Helper(None))
    }

    /// Runs the helper for the store in `folder` until it ends, linking by a code
    /// typed on the phone when `phone` is a number.
    pub async fn run(
        self,
        folder: PathBuf,
        phone: Option<String>,
        heard: mpsc::Sender<Value>,
        orders: mpsc::Receiver<Order>,
    ) -> Result<()> {
        match self {
            Way::Helper(None) => bail!("WhatsApp's helper ({NAME}) is not with this Orither"),
            Way::Helper(Some(program)) => {
                fs::create_dir_all(&folder)?;
                let log = log_in(&folder)?;
                let before = log.metadata()?.len();
                let mut command = tokio::process::Command::new(program);
                command.arg("--store").arg(folder.join("whatsapp.db"));
                if let Some(phone) = &phone {
                    command.arg("--phone").arg(phone);
                }
                #[cfg(windows)]
                {
                    // No console window of its own.
                    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                    command.creation_flags(CREATE_NO_WINDOW);
                }
                let mut child = command
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .stderr(log)
                    .kill_on_drop(true)
                    .spawn()
                    .context("WhatsApp's helper did not start")?;
                let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
                    bail!("WhatsApp's helper has no input or output");
                };
                let ended = talk(tokio::io::BufReader::new(stdout), stdin, heard, orders, guarded()).await;
                // Its input closed, it ends by itself; one that does not is ended on drop.
                let left = tokio::time::timeout(std::time::Duration::from_secs(3), child.wait()).await;
                match (ended, left) {
                    // It ended by itself: how, and what it said last, is what there is to go by.
                    (Err(err), Ok(Ok(status))) => {
                        let last = last_lines(&folder.join("helper.log"), before);
                        Err(err.context(if last.is_empty() {
                            format!("{status}, without a word in its log")
                        } else {
                            format!("{status}, and the last it said was:\n{last}")
                        }))
                    }
                    (ended, _) => ended,
                }
            }
            #[cfg(any(test, debug_assertions))]
            Way::StandIn(s) => {
                let (ours, its) = tokio::io::duplex(64 * 1024);
                let guarded = s.only_to.is_some();
                tokio::spawn(super::stand_in::run(s, phone, folder, its));
                let (read, write) = tokio::io::split(ours);
                talk(tokio::io::BufReader::new(read), write, heard, orders, guarded).await
            }
        }
    }
}

/// The helper's log, added to: what it said before it stopped is still there
/// once it runs again.
fn log_in(folder: &Path) -> std::io::Result<File> {
    let path = folder.join("helper.log");
    if fs::metadata(&path).is_ok_and(|meta| meta.len() > LOG) {
        fs::rename(&path, folder.join("helper.old.log"))?;
    }
    File::options().create(true).append(true).open(path)
}

/// The last lines a run of the helper wrote into its log, which was `before`
/// long as it started. Long numbers are people's, and stay out of Orither's log.
fn last_lines(log: &Path, before: u64) -> String {
    const LINES: usize = 10;
    let said = fs::read(log).unwrap_or_default();
    let said = String::from_utf8_lossy(said.get(before as usize..).unwrap_or_default()).into_owned();
    let lines: Vec<&str> = said.lines().filter(|line| !line.trim().is_empty()).collect();
    let mut masked = String::new();
    let mut digits = String::new();
    for c in lines[lines.len().saturating_sub(LINES)..].join("\n").chars().chain(['\n']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        masked.push_str(if digits.len() > 6 { "(number)" } else { &digits });
        digits.clear();
        masked.push(c);
    }
    masked.truncate(masked.trim_end().len());
    masked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_helper_beside_the_program() {
        let folder = std::env::temp_dir().join(format!("orither-helper-find-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("orither");
        assert_eq!(find(Some(exe.clone())), None);
        std::fs::write(folder.join(NAME), b"").unwrap();
        assert_eq!(find(Some(exe)), Some(folder.join(NAME)));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn answers_come_back_to_who_asked_and_events_go_on() {
        let (ours, theirs) = tokio::io::duplex(4096);
        let (heard_tx, mut heard) = mpsc::channel(8);
        let (orders_tx, orders) = mpsc::channel(8);
        let (read, write) = tokio::io::split(ours);
        let talking = tokio::spawn(talk(tokio::io::BufReader::new(read), write, heard_tx, orders, false));
        let (their_read, mut their_write) = tokio::io::split(theirs);
        let (done, answer) = oneshot::channel();
        orders_tx.send(Order::Ask { what: json!({ "do": "picture", "id": "1@s.whatsapp.net" }), done }).await.unwrap();
        let mut asked = tokio::io::BufReader::new(their_read).lines();
        let order: Value = serde_json::from_str(&asked.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(order["do"], "picture");
        assert_eq!(order["n"], 1);
        let said =
            "{\"event\":\"typing\",\"chat\":\"1@s.whatsapp.net\"}\n{\"event\":\"answer\",\"n\":1,\"url\":null}\n";
        their_write.write_all(said.as_bytes()).await.unwrap();
        assert_eq!(heard.recv().await.unwrap()["event"], "typing");
        assert_eq!(answer.await.unwrap().unwrap()["url"], Value::Null);
        // No more orders: it ends, and the helper's input closes.
        drop(orders_tx);
        talking.await.unwrap().unwrap();
        assert!(asked.next_line().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_refusal_is_an_error_for_who_asked() {
        let (ours, theirs) = tokio::io::duplex(4096);
        let (heard_tx, _heard) = mpsc::channel(8);
        let (orders_tx, orders) = mpsc::channel(8);
        let (read, write) = tokio::io::split(ours);
        tokio::spawn(talk(tokio::io::BufReader::new(read), write, heard_tx, orders, false));
        let (their_read, mut their_write) = tokio::io::split(theirs);
        let (done, answer) = oneshot::channel();
        orders_tx.send(Order::Ask { what: json!({ "do": "send" }), done }).await.unwrap();
        // The helper answers what it was asked.
        tokio::io::BufReader::new(their_read).lines().next_line().await.unwrap().unwrap();
        their_write.write_all(b"{\"event\":\"answer\",\"n\":1,\"error\":\"not on WhatsApp\"}\n").await.unwrap();
        let error = answer.await.unwrap().unwrap_err().to_string();
        assert!(error.contains("not on WhatsApp"), "{error}");
    }

    #[tokio::test]
    async fn a_helper_without_the_guard_is_asked_nothing_where_there_must_be_one() {
        for (first, goes) in [("{\"event\":\"guard\",\"allowed\":[]}\n", true), ("{\"event\":\"account\"}\n", false), ("\n", false)] {
            let (ours, theirs) = tokio::io::duplex(4096);
            let (heard_tx, mut heard) = mpsc::channel(8);
            let (orders_tx, orders) = mpsc::channel(8);
            let (read, write) = tokio::io::split(ours);
            let (done, _answer) = oneshot::channel();
            orders_tx.send(Order::Ask { what: json!({ "do": "send" }), done }).await.unwrap();
            let talking = tokio::spawn(talk(tokio::io::BufReader::new(read), write, heard_tx, orders, true));
            let (their_read, mut their_write) = tokio::io::split(theirs);
            their_write.write_all(first.as_bytes()).await.unwrap();
            let asked = tokio::io::BufReader::new(their_read).lines().next_line().await.unwrap();
            assert_eq!(asked.is_some(), goes, "{first}");
            assert_eq!(heard.recv().await.is_some(), goes, "{first}");
            if !goes {
                assert!(talking.await.unwrap().unwrap_err().to_string().contains("no guard"));
            }
        }
    }

    #[test]
    fn a_refusal_says_why_in_plain_words() {
        let gone = Refusal::new("gone: HTTP 410");
        assert_eq!((gone.kind.as_str(), gone.to_string().contains("410")), ("gone", false));
        // Words of the library's that only look like a reason of the helper's.
        assert!(Refusal::new("server: busy").to_string().ends_with("server: busy"));
    }

    #[test]
    fn the_log_of_the_run_before_is_kept() {
        use std::io::Write;
        let folder = std::env::temp_dir().join(format!("orither-helper-log-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        log_in(&folder).unwrap().write_all(b"first\n").unwrap();
        log_in(&folder).unwrap().write_all(b"second\n").unwrap();
        assert_eq!(fs::read(folder.join("helper.log")).unwrap(), b"first\nsecond\n");
        fs::write(folder.join("helper.log"), vec![b'x'; LOG as usize + 1]).unwrap();
        drop(log_in(&folder).unwrap());
        assert_eq!(fs::metadata(folder.join("helper.log")).unwrap().len(), 0);
        assert!(folder.join("helper.old.log").is_file());
        fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_helper_that_ends_by_itself_says_how() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("orither-helper-end-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join("ends");
        fs::write(&program, "#!/bin/sh\necho 'no answer from 15550002@s.whatsapp.net' >&2\nexit 7\n").unwrap();
        fs::write(folder.join("helper.log"), "the run before\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        let (heard, _heard) = mpsc::channel(8);
        let (_orders, orders) = mpsc::channel(8);
        let ended = Way::Helper(Some(program)).run(folder.clone(), None, heard, orders).await.unwrap_err();
        let ended = format!("{ended:#}");
        assert!(ended.contains("exit status: 7"), "{ended}");
        assert!(ended.contains("no answer from (number)@s.whatsapp.net"), "{ended}");
        assert!(!ended.contains("the run before"), "{ended}");
        fs::remove_dir_all(folder).unwrap();
    }
}
