//! Starts Orither with the computer once a phone is linked, because a link that
//! only works while the app happens to be open would be no link at all.

use tauri::AppHandle;

const ASKED: &str = "autostart-set";

/// Only ever does this once, so that turning it off in Settings stays off.
pub fn enable_once(app: &AppHandle) {
    use tauri_plugin_autostart::ManagerExt;

    if cfg!(debug_assertions) || crate::preferences::read::<bool>(app, ASKED).is_some() {
        return;
    }
    crate::preferences::write(app, ASKED, &true);
    if let Err(err) = app.autolaunch().enable() {
        tracing::warn!("could not start with the computer: {err}");
    }
}

/// Puts the path in the line Orither starts with at login in quotes, which Windows needs for a
/// folder with a space in it: up to auto-launch 0.6.0 it was written without, and it is only
/// written anew when turned on again. Turned off in Task Manager, it stays off.
#[cfg(windows)]
pub fn quote_start_line(app: &AppHandle) {
    use winreg::{
        RegKey,
        enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE},
    };

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let Ok(program) = std::env::current_exe() else { return };
    let name = app.package_info().name.as_str();
    let Ok(run) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN, KEY_QUERY_VALUE | KEY_SET_VALUE) else { return };
    let line = run.get_value::<String, _>(name).ok().and_then(|line| quoted(&line, &program.display().to_string()));
    if let Some(line) = line
        && let Err(err) = run.set_value(name, &line)
    {
        tracing::warn!("could not quote the line Orither starts with: {err}");
    }
}

/// `line` with `program` at its start in quotes, if that is how it starts.
#[cfg(any(windows, test))]
fn quoted(line: &str, program: &str) -> Option<String> {
    let rest = line.strip_prefix(program)?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| format!("\"{program}\"{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_unquoted_line_for_this_program_is_quoted() {
        let program = r"C:\Users\Zoë Rossi\AppData\Local\Orither\orither.exe";
        let line = format!("{program} --background");
        assert_eq!(quoted(&line, program), Some(format!("\"{program}\" --background")));
        assert_eq!(quoted(program, program), Some(format!("\"{program}\"")));
        assert_eq!(quoted(&format!("\"{program}\" --background"), program), None);
        assert_eq!(quoted(&format!("{program}x --background"), program), None);
        assert_eq!(quoted(r"C:\Other\orither.exe --background", program), None);
    }
}
