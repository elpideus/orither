//! The few things Orither does with an administrator's rights. Each is one task, done by a copy
//! of Orither that Windows starts once the person agrees: `orither --elevated <task>`. A task
//! takes nothing from its caller, not even a path, so that no one can turn it against anything
//! but Orither itself.

#[cfg(windows)]
use anyhow::{Context, Result};

/// Starts Orither as the copy that does one task and ends.
pub const FLAG: &str = "--elevated";
/// Lets phones on the local network reach Orither through Windows Firewall.
#[cfg(any(windows, test))]
pub const ALLOW_NETWORK: &str = "allow-network";

/// What the elevated copy does for one task.
#[cfg(windows)]
type Work = fn() -> Result<()>;
/// The tasks by name.
#[cfg(windows)]
const TASKS: [(&str, Work); 1] = [(ALLOW_NETWORK, crate::features::firewall::allow_this_program)];

/// The whole work of the elevated copy. Returns its exit code.
pub fn run(args: impl Iterator<Item = String>) -> i32 {
    let Some(task) = task(args) else { return 2 };
    #[cfg(windows)]
    if let Some((_, work)) = TASKS.iter().find(|(name, _)| *name == task) {
        return match work() {
            Ok(()) => 0,
            Err(_) => 1,
        };
    }
    #[cfg(not(windows))]
    let _ = task;
    2
}

/// The task the command line names, if it names one and nothing else.
fn task(mut args: impl Iterator<Item = String>) -> Option<String> {
    match (args.next(), args.next()) {
        (Some(task), None) => Some(task),
        _ => None,
    }
}

/// Asks Windows to run `task` with an administrator's rights, which shows its own question,
/// and waits for it to end. False when the person said no.
///
/// Blocks, so call it from a thread of its own. `window` is where the question belongs to.
#[cfg(windows)]
pub fn ask(task: &str, window: Option<isize>) -> Result<bool> {
    use windows::{
        Win32::{
            Foundation::{CloseHandle, ERROR_CANCELLED, HWND, WAIT_OBJECT_0},
            System::{
                Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
                Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
            },
            UI::{
                Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
                WindowsAndMessaging::SW_HIDE,
            },
        },
        core::{HSTRING, PCWSTR, w},
    };

    let program = HSTRING::from(std::env::current_exe().context("finding Orither")?.as_path());
    let arguments = HSTRING::from(format!("{FLAG} {task}"));
    let mut start = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: window.map_or_else(HWND::default, |window| HWND(window as *mut _)),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: COM is ready on this thread for the call, the strings outlive it, and the
    // handle it gives is this function's to wait for and close.
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let started = ShellExecuteExW(&mut start);
        let outcome = match started {
            Err(err) if err.code() == ERROR_CANCELLED.to_hresult() => Ok(false),
            Err(err) => Err(err).context("starting Orither as administrator"),
            Ok(()) => {
                let process = start.hProcess;
                let mut code = 1;
                let ended = WaitForSingleObject(process, INFINITE) == WAIT_OBJECT_0;
                let read = GetExitCodeProcess(process, &mut code);
                let _ = CloseHandle(process);
                if ended && read.is_ok() && code == 0 {
                    Ok(true)
                } else {
                    Err(anyhow::anyhow!("Windows did not do it (code {code})"))
                }
            }
        };
        if com.is_ok() {
            CoUninitialize();
        }
        outcome
    }
}

/// Whether the window in front belongs to a program with more rights than this one, as one run
/// as administrator has. Windows keeps this program's input away from it, and says nothing.
#[cfg(windows)]
pub fn window_in_front_is_above() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    let mut process = 0;
    // SAFETY: a window that is gone, or none at all, leaves `process` as it is.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process)) };
    process != 0 && is_above(process)
}

/// Whether process `id` has more rights than this one.
#[cfg(windows)]
fn is_above(id: u32) -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE},
        Security::{
            GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
            TokenIntegrityLevel,
        },
        System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
    };

    /// How far Windows trusts a process: 0x2000 for an ordinary program, 0x3000 for one run as
    /// administrator.
    fn level(process: HANDLE) -> windows::core::Result<u32> {
        let mut token = HANDLE::default();
        // SAFETY: `token` receives a handle, closed below.
        unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token)? };
        // Room for the label and the SID it points to, aligned for both.
        let mut label = [0u64; 16];
        let (size, mut written) = (size_of_val(&label) as u32, 0);
        // SAFETY: Windows writes at most `size` bytes to `label`.
        let read =
            unsafe { GetTokenInformation(token, TokenIntegrityLevel, Some(label.as_mut_ptr().cast()), size, &mut written) };
        // SAFETY: the token is open.
        let _ = unsafe { CloseHandle(token) };
        read?;
        // SAFETY: Windows wrote a TOKEN_MANDATORY_LABEL, whose SID is in the same buffer and
        // has at least one part, the level.
        unsafe {
            let sid = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
            let last = u32::from(*GetSidSubAuthorityCount(sid)) - 1;
            Ok(*GetSidSubAuthority(sid, last))
        }
    }

    // SAFETY: the pseudo handle of this process needs no closing.
    let Ok(own) = level(unsafe { GetCurrentProcess() }) else { return false };
    // SAFETY: the handle is closed once its level is read.
    let theirs = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) }.and_then(|process| {
        let theirs = level(process);
        let _ = unsafe { CloseHandle(process) };
        theirs
    });
    match theirs {
        Ok(theirs) => theirs > own,
        // One that may not even be asked about takes no input from here either.
        Err(err) => err.code() == E_ACCESSDENIED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> impl Iterator<Item = String> {
        words.iter().map(|word| (*word).to_owned())
    }

    #[test]
    fn a_task_is_one_name_and_nothing_else() {
        assert_eq!(task(args(&[ALLOW_NETWORK])), Some(ALLOW_NETWORK.to_owned()));
        assert_eq!(task(args(&[])), None);
        assert_eq!(task(args(&[ALLOW_NETWORK, r"C:\Windows"])), None);
    }

    #[test]
    fn an_unknown_task_does_nothing() {
        assert_eq!(run(args(&["install-everything"])), 2);
        assert_eq!(run(args(&[ALLOW_NETWORK, "--also"])), 2);
    }

    #[cfg(windows)]
    #[test]
    fn a_program_is_not_above_itself() {
        assert!(!is_above(std::process::id()));
    }

    /// Run by hand from a program that was not started as administrator, with the id of one
    /// that was.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs a program run as administrator, named in ORITHER_TEST_ELEVATED_PID"]
    fn a_program_run_as_administrator_is_above() {
        let id = std::env::var("ORITHER_TEST_ELEVATED_PID").unwrap().parse().unwrap();
        assert!(is_above(id));
    }
}
