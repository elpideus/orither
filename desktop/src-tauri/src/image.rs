//! Orither as an AppImage. Its runtime mounts the image and hands the program the reading end
//! of a pipe: once no process holds that any more, the runtime takes the image away. Programs
//! Orither starts must not get it, and WebKit's, which run from the image, must not lose the
//! image before they have ended.

use std::{
    collections::HashMap,
    fs,
    os::{fd::RawFd, unix::process::CommandExt},
    path::Path,
    process::{Command, Stdio},
    sync::OnceLock,
};

/// The pipes this process was started with, the runtime's among them.
static PIPES: OnceLock<Vec<RawFd>> = OnceLock::new();

/// Waits for the processes named after it to end, five seconds at the most.
const WAIT: &str = "n=0; for p; do while [ -e /proc/$p ] && [ $n -lt 100 ]; do sleep 0.05; n=$((n+1)); done; done";

/// Keeps what this process was started with to itself. An AppImage's runtime hands its
/// program a pipe, and unmounts the image and exits once every holder of that pipe is
/// gone. Programs Orither starts inherited it, and adb's server, which outlives Orither,
/// kept the runtime and its mount alive for days after Orither quit, and after each update.
pub fn keep_inherited_files() {
    let Ok(entries) = fs::read_dir("/proc/self/fd") else { return };
    let inherited: Vec<RawFd> = entries
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter(|fd| *fd > 2)
        .collect();
    let mut pipes = Vec::new();
    for fd in inherited {
        if close_on_exec(fd, true) && is_pipe(fd) {
            pipes.push(fd);
        }
    }
    let _ = PIPES.set(pipes);
}

/// Sets or clears the close-on-exec flag of a descriptor, and says whether there is one: the
/// one that listed the folder is gone by now.
fn close_on_exec(fd: RawFd, close: bool) -> bool {
    // SAFETY: only reads and sets a flag of a descriptor of this process; on one that is not
    // open, fcntl fails and changes nothing.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFD);
        let flags = if close { flags | libc::FD_CLOEXEC } else { flags & !libc::FD_CLOEXEC };
        flags >= 0 && libc::fcntl(fd, libc::F_SETFD, flags) == 0
    }
}

fn is_pipe(fd: RawFd) -> bool {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: fstat fills `stat` whenever it returns 0.
    let stat = unsafe { (libc::fstat(fd, stat.as_mut_ptr()) == 0).then(|| stat.assume_init()) };
    stat.is_some_and(|stat| stat.st_mode & libc::S_IFMT == libc::S_IFIFO)
}

/// Called as Orither ends. WebKit's processes run from the image and end only once Orither
/// has, so without this the image went from under them and each quit left two crash dumps
/// (SIGBUS). A small program from the computer's own system holds the pipe until they are
/// gone.
pub fn hold_for_children() {
    let Some(image) = std::env::var_os("APPDIR") else { return };
    let running = running_from(Path::new(&image));
    let Some(pipes) = PIPES.get().filter(|pipes| !pipes.is_empty() && !running.is_empty()) else { return };
    if let Err(err) = hold(pipes, &running) {
        tracing::warn!("keeping the image until WebKit has ended: {err}");
    }
}

fn hold(pipes: &[RawFd], running: &[u32]) -> std::io::Result<()> {
    for &pipe in pipes {
        close_on_exec(pipe, false);
    }
    Command::new("/bin/sh")
        .args(["-c", WAIT, "sh"])
        .args(running.iter().map(u32::to_string))
        // The image's libraries and settings are not for the system's own programs.
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    Ok(())
}

/// The processes this one started, and those they started, whose programs are in `image`.
fn running_from(image: &Path) -> Vec<u32> {
    let mut parents = HashMap::new();
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse::<u32>().ok()) else { continue };
        // The parent is the second field after the name, which is in brackets and may hold anything.
        let stat = fs::read_to_string(entry.path().join("stat")).unwrap_or_default();
        let parent = stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().nth(1)?.parse::<u32>().ok());
        parents.extend(parent.map(|parent| (pid, parent)));
    }
    let own = std::process::id();
    parents
        .keys()
        .copied()
        .filter(|&pid| {
            std::iter::successors(parents.get(&pid), |parent| parents.get(*parent))
                .take(parents.len())
                .any(|parent| *parent == own)
        })
        .filter(|pid| fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|program| program.starts_with(image)))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{os::fd::AsRawFd, time::Instant};

    use super::*;

    #[test]
    fn programs_it_starts_do_not_inherit_what_it_was_given() {
        // As an AppImage's runtime hands one over: open, and without close-on-exec.
        // SAFETY: plain descriptor calls on a descriptor this test owns.
        let given = unsafe {
            let fd = libc::open(c"/dev/null".as_ptr(), libc::O_RDONLY);
            assert!(fd >= 0);
            let high = libc::dup2(fd, 200);
            libc::close(fd);
            high
        };
        assert_eq!(given, 200);
        keep_inherited_files();
        let listed = Command::new("ls").arg("/proc/self/fd").output().unwrap();
        let listed = String::from_utf8(listed.stdout).unwrap();
        assert!(!listed.lines().any(|fd| fd == "200"), "the child got it: {listed}");
        // SAFETY: closes the descriptor opened above.
        unsafe { libc::close(given) };
    }

    #[test]
    fn a_pipe_stays_held_until_the_processes_have_ended() {
        let (reader, mut writer) = std::io::pipe().unwrap();
        let mut child = Command::new("sleep").arg("1").spawn().unwrap();
        hold(&[reader.as_raw_fd()], &[child.id()]).unwrap();
        close_on_exec(reader.as_raw_fd(), true);
        drop(reader);
        // Reaped as soon as it ends, as the system does once Orither is gone.
        let waiting = std::thread::spawn(move || child.wait());
        let started = Instant::now();
        while std::io::Write::write_all(&mut writer, b"x").is_ok() {
            assert!(started.elapsed().as_secs() < 8, "the pipe was never let go");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(started.elapsed().as_millis() > 800, "let go after {:?}", started.elapsed());
        waiting.join().unwrap().unwrap();
    }

    #[test]
    fn only_what_it_started_from_the_image_counts() {
        let mut child = Command::new("sleep").arg("5").spawn().unwrap();
        // For a moment, a new process is still the program that started it.
        let own = std::env::current_exe().unwrap();
        let program = loop {
            let program = fs::read_link(format!("/proc/{}/exe", child.id())).unwrap();
            if program != own {
                break program;
            }
            std::thread::yield_now();
        };
        let folder = program.parent().unwrap();
        assert!(running_from(folder).contains(&child.id()));
        assert!(!running_from(Path::new("/nowhere")).contains(&child.id()));
        // Not this process, and not others on the system that run from there.
        assert!(!running_from(folder).contains(&std::process::id()));
        assert!(!running_from(Path::new("/")).contains(&1));
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
