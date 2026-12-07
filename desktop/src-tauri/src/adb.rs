//! Android's adb, which starts Orither's helper on a phone and sets a phone up over USB.
//!
//! A copy of adb the person installed comes first: two different adb versions on one computer
//! stop each other's server, so Orither uses theirs when there is one. Otherwise it uses the
//! copy the installer carries (`resources/adb`), so nobody has to install anything.

use std::{
    env,
    path::{Path, PathBuf},
    process::Output,
    sync::OnceLock,
};

use anyhow::{Context, Result};
use tauri::{AppHandle, Manager};
use tokio::process::Command;

/// The adb that came with Orither, found once at start.
static BUNDLED: OnceLock<Option<PathBuf>> = OnceLock::new();

const NAME: &str = if cfg!(windows) { "adb.exe" } else { "adb" };

pub const MISSING: &str = "Orither could not find Android's adb tool, which it needs to reach your phone over USB. Reinstalling Orither brings it back.";

/// Remembers where the installer put Orither's own adb.
pub fn locate(app: &AppHandle) {
    let bundled = app.path().resource_dir().ok().map(|dir| dir.join("adb").join(NAME)).filter(|path| path.is_file());
    let _ = BUNDLED.set(bundled);
}

/// The adb to run: one the person installed, else Orither's own, else whatever `adb` the PATH finds.
pub fn tool() -> PathBuf {
    installed().or_else(|| BUNDLED.get().cloned().flatten()).unwrap_or_else(|| NAME.into())
}

/// Whether there is any adb at all.
pub fn available() -> bool {
    let tool = tool();
    tool.is_absolute() || on_path(&tool).is_some()
}

/// adb from the Android SDK, or from the system's packages, where the person installed it.
fn installed() -> Option<PathBuf> {
    let in_sdk = |sdk: PathBuf| sdk.join("platform-tools").join(NAME);
    let mut sdks: Vec<PathBuf> = ["ANDROID_HOME", "ANDROID_SDK_ROOT"].iter().filter_map(env::var_os).map(PathBuf::from).collect();
    if cfg!(windows) {
        sdks.extend(env::var_os("LOCALAPPDATA").map(|local| Path::new(&local).join("Android").join("Sdk")));
    } else {
        sdks.extend(env::var_os("HOME").map(|home| Path::new(&home).join("Android/Sdk")));
    }
    sdks.into_iter().map(in_sdk).find(|path| path.is_file()).or_else(|| on_path(Path::new(NAME)))
}

fn on_path(name: &Path) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?).map(|dir| dir.join(name)).find(|path| path.is_file())
}

/// A command running adb, which on Windows opens no console window of its own.
pub fn command() -> Command {
    let tool = tool();
    let own = BUNDLED.get().and_then(Option::as_ref).is_some_and(|bundled| *bundled == tool);
    let mut command = Command::new(&tool);
    // Orither's own adb finds phones by cable. Its search of the local network listens on
    // every network, so Windows asked to let "adb, publisher unknown" through the firewall,
    // a program the person never installed. The server takes this from the command that
    // starts it. Someone's own adb is theirs to set up.
    if own {
        command.env("ADB_MDNS", "0");
    }
    #[cfg(windows)]
    {
        /// CREATE_NO_WINDOW: adb is a console program, and Orither is not.
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    // adb's server outlives Orither, and would keep the folder it started in busy,
    // which inside an AppImage is the mounted image.
    #[cfg(unix)]
    command.current_dir("/");
    command.kill_on_drop(true);
    command
}

/// Runs adb with `args` and returns what it printed.
pub async fn run(args: &[&str]) -> Result<Output> {
    command().args(args).output().await.context(MISSING)
}

/// The port of the adb server Orither's adb talks to.
pub fn server_port() -> u16 {
    env::var("ANDROID_ADB_SERVER_PORT").ok().and_then(|port| port.parse().ok()).unwrap_or(5037)
}

/// A phone plugged in over USB with USB debugging on, as the system sees it, whether or not an
/// adb server lists it. `path` is the USB path adb shows as `usb:<path>`.
#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct UsbPhone {
    pub path: String,
    pub name: String,
}

/// An adb server running on this computer. Only one server can hold a phone, so a server other
/// than Orither's that holds it hides it from Orither: one left by Android Studio, scrcpy or a test.
#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct Server {
    pub pid: u32,
    pub port: u16,
    /// The program, as a path where the system tells it.
    pub program: String,
    /// The name of the program that started it.
    pub parent: String,
    pub age_secs: u64,
    /// Whether it is this person's, which Orither may stop.
    pub stoppable: bool,
    /// Whether it is the server Orither's adb talks to.
    pub orithers: bool,
}

/// Every phone with an adb interface on USB: interface class ff, subclass 42, protocol 01.
#[cfg(target_os = "linux")]
pub fn usb_phones() -> Vec<UsbPhone> {
    let root = Path::new("/sys/bus/usb/devices");
    let read = |path: PathBuf| std::fs::read_to_string(path).map(|text| text.trim().to_owned()).unwrap_or_default();
    let mut phones = std::collections::BTreeMap::new();
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((device, _)) = name.split_once(':') else { continue };
        let interface = |file: &str| read(entry.path().join(file));
        if interface("bInterfaceClass") != "ff" || interface("bInterfaceSubClass") != "42" || interface("bInterfaceProtocol") != "01" {
            continue;
        }
        let about = |file: &str| read(root.join(device).join(file));
        let name = format!("{} {}", about("manufacturer"), about("product")).trim().to_owned();
        phones.insert(device.to_owned(), if name.is_empty() { "A phone".to_owned() } else { name });
    }
    phones.into_iter().map(|(path, name)| UsbPhone { path, name }).collect()
}

#[cfg(not(target_os = "linux"))]
pub fn usb_phones() -> Vec<UsbPhone> {
    Vec::new()
}

/// Every adb server running on this computer, Orither's own included.
#[cfg(target_os = "linux")]
pub fn servers() -> Vec<Server> {
    // SAFETY: plain queries of this process's user and of a system constant.
    let (me, ticks) = unsafe { (libc::getuid(), libc::sysconf(libc::_SC_CLK_TCK).max(1) as f64) };
    let uptime = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|text| text.split_whitespace().next()?.parse::<f64>().ok())
        .unwrap_or(0.0);
    let ours = server_port();
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
        .filter_map(|pid| server(pid, me, ticks, uptime, ours))
        .collect()
}

#[cfg(not(target_os = "linux"))]
pub fn servers() -> Vec<Server> {
    Vec::new()
}

/// The adb server that process `pid` is, if it is one.
#[cfg(target_os = "linux")]
fn server(pid: u32, me: u32, ticks: f64, uptime: f64, ours: u16) -> Option<Server> {
    let dir = PathBuf::from(format!("/proc/{pid}"));
    let args = arguments(&std::fs::read(dir.join("cmdline")).ok()?);
    if !is_server(&args) {
        return None;
    }
    let environ = std::fs::read(dir.join("environ")).ok().map(|bytes| arguments(&bytes)).unwrap_or_default();
    let from_env = environ.iter().find_map(|pair| pair.strip_prefix("ANDROID_ADB_SERVER_PORT=")?.parse().ok());
    let port = port_in(&args).or(from_env).unwrap_or(5037);
    let status = std::fs::read_to_string(dir.join("status")).ok()?;
    let uid: u32 = status.lines().find_map(|line| line.strip_prefix("Uid:"))?.split_whitespace().next()?.parse().ok()?;
    let stat = std::fs::read_to_string(dir.join("stat")).ok()?;
    // The fields after the command's name, which may hold spaces, in parentheses.
    let fields: Vec<&str> = stat.get(stat.rfind(')')? + 2..)?.split_whitespace().collect();
    let ppid: u32 = fields.get(1)?.parse().ok()?;
    let started: f64 = fields.get(19)?.parse().ok()?;
    let parent = program_name(ppid);
    let program = std::fs::read_link(dir.join("exe")).map(|exe| exe.display().to_string()).unwrap_or_else(|_| args[0].clone());
    Some(Server {
        pid,
        port,
        program,
        parent,
        age_secs: (uptime - started / ticks).max(0.0) as u64,
        stoppable: uid == me,
        orithers: port == ours,
    })
}

/// A program's name as a person knows it: a script by its own name rather than its shell's, and in
/// full, where the system's short name for a process stops at 15 characters.
#[cfg(target_os = "linux")]
fn program_name(pid: u32) -> String {
    let base = |path: &str| Path::new(path).file_name().and_then(|name| name.to_str()).unwrap_or(path).to_owned();
    let args = std::fs::read(format!("/proc/{pid}/cmdline")).map(|bytes| arguments(&bytes)).unwrap_or_default();
    let interpreters = ["sh", "bash", "zsh", "fish", "dash", "python", "python3", "node", "perl", "env"];
    match args.as_slice() {
        [first, script, ..] if interpreters.contains(&base(first).as_str()) && !script.starts_with('-') => base(script),
        [first, ..] => base(first),
        [] => std::fs::read_to_string(format!("/proc/{pid}/comm")).map(|name| name.trim().to_owned()).unwrap_or_default(),
    }
}

/// A NUL-separated list, as `/proc` keeps a command line and an environment.
fn arguments(bytes: &[u8]) -> Vec<String> {
    bytes.split(|byte| *byte == 0).filter(|part| !part.is_empty()).map(|part| String::from_utf8_lossy(part).into_owned()).collect()
}

/// Whether a command line is an adb server's, as against an adb command that asks one.
fn is_server(args: &[String]) -> bool {
    let program = args.first().map(|first| Path::new(first).file_name().and_then(|name| name.to_str()).unwrap_or_default());
    matches!(program, Some("adb" | "adb.exe")) && args.iter().any(|arg| arg == "server" || arg == "fork-server")
}

/// The port an adb command line names, with `-P <port>` or `-L tcp:[host:]<port>`.
fn port_in(args: &[String]) -> Option<u16> {
    args.windows(2).find_map(|pair| match pair[0].as_str() {
        "-P" => pair[1].parse().ok(),
        "-L" => pair[1].rsplit(':').next()?.parse().ok(),
        _ => None,
    })
}

/// Stops one of this person's adb servers, checked again right before, so that a process that took
/// the same number meanwhile is never touched: politely, then for good after two seconds.
#[cfg(unix)]
pub async fn stop(pid: u32) -> Result<()> {
    let server = servers().into_iter().find(|server| server.pid == pid).context("That adb has already stopped.")?;
    anyhow::ensure!(server.stoppable, "That adb belongs to another user of this computer, so Orither cannot stop it.");
    // A process that ended has no command line left, even before its parent collects it.
    let gone = || !std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|bytes| is_server(&arguments(&bytes)));
    // SAFETY: signals a process just checked to be this person's adb server.
    unsafe { libc::kill(pid as i32, libc::SIGTERM) };
    for _ in 0..20 {
        if gone() {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    if servers().iter().any(|server| server.pid == pid) {
        // SAFETY: the same process, still an adb server of this person's.
        unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    }
    Ok(())
}

#[cfg(not(unix))]
pub async fn stop(_pid: u32) -> Result<()> {
    anyhow::bail!("Orither cannot stop other programs' adb on this system yet.")
}

/// Starts Orither's own adb server afresh: one that started while another server held a phone may
/// not take the phone up when it comes free.
pub async fn restart() -> Result<()> {
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), run(&["kill-server"])).await;
    for server in servers().into_iter().filter(|server| server.orithers && server.stoppable) {
        stop(server.pid).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn tells_servers_from_commands() {
        assert!(is_server(&line("adb -L tcp:5037 fork-server server --reply-fd 5")));
        assert!(is_server(&line("/home/a/Android/Sdk/platform-tools/adb -a -P 5037 nodaemon server start")));
        assert!(!is_server(&line("adb -s 18a0 shell dumpsys package dev.orither")));
        assert!(!is_server(&line("adbd --root_seclabel=u:r:su:s0")));
        assert!(!is_server(&line("bash -c adb server")));
    }

    #[test]
    fn reads_the_port_a_server_listens_on() {
        assert_eq!(port_in(&line("adb -L tcp:5040 fork-server server --reply-fd 4")), Some(5040));
        assert_eq!(port_in(&line("adb -L tcp:localhost:5041 fork-server server")), Some(5041));
        assert_eq!(port_in(&line("adb -a -P 5039 nodaemon server start")), Some(5039));
        assert_eq!(port_in(&line("adb fork-server server")), None);
    }

    #[test]
    fn reads_proc_lists() {
        assert_eq!(arguments(b"adb\0-L\0tcp:5037\0\0"), ["adb", "-L", "tcp:5037"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn names_a_script_by_its_own_name_not_its_shell() {
        let dir = std::env::temp_dir().join(format!("orither-name-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("a-launcher-with-a-long-name");
        std::fs::write(&script, "sleep 5\n").unwrap();
        // As the kernel runs a script with #!/bin/sh: the shell, then the script.
        let mut child = std::process::Command::new("/bin/sh").arg(&script).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(program_name(child.id()), "a-launcher-with-a-long-name");
        child.kill().unwrap();
        child.wait().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn finds_an_adb_server_it_started_and_stops_it() {
        use std::os::unix::process::CommandExt;
        // A stand-in that calls itself adb, with a server's command line, on a port nothing else uses.
        let mut child = std::process::Command::new("python3")
            .arg0("/tmp/orither-test/adb")
            .args(["-c", "import time; time.sleep(30)", "-L", "tcp:5999", "fork-server", "server"])
            .spawn()
            .unwrap();
        let pid = child.id();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let found = servers().into_iter().find(|server| server.pid == pid).expect("the stand-in is listed");
        assert_eq!((found.port, found.stoppable, found.orithers), (5999, true, false));
        tokio::runtime::Runtime::new().unwrap().block_on(stop(pid)).unwrap();
        assert!(child.wait().is_ok());
        assert!(!servers().iter().any(|server| server.pid == pid));
    }
}
