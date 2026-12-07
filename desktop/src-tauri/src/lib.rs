//! The Orither desktop app. Everything specific to one feature lives in
//! [`features`]; a feature that only shows the phone's data needs nothing here
//! at all, because the UI's calls pass straight through to the phone.

mod adb;
mod agents;
mod autostart;
mod features;
#[cfg(target_os = "linux")]
mod gstreamer;
mod link;
mod media;
mod preferences;
mod theme;
mod tray;

use std::time::{Duration, Instant};

use anyhow::Context;
use orither_link::{Device, DeviceKind, NodeConfig};
use serde_json::json;
use tauri::{AppHandle, Manager, RunEvent, WindowEvent, async_runtime};
use tauri_plugin_autostart::MacosLauncher;

use crate::{features::screen::OPEN_APP, link::Link};

/// Passed when the session starts Orither at login, which stays in the tray.
pub(crate) const BACKGROUND: &str = "--background";
/// Runs this program as a window onto the phone, see [`orither_viewer`].
pub(crate) const VIEWER: &str = "--viewer";
/// How long an app opened from the launcher waits for the phone.
const PHONE_APPEARS_IN: Duration = Duration::from_secs(20);

/// Decides what this process is: a window onto the phone, or Orither itself.
pub fn start() {
    #[cfg(target_os = "linux")]
    keep_inherited_files();
    #[cfg(target_os = "linux")]
    gstreamer::prepare();
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some(VIEWER) => {}
        // An MCP server for AI tools, which reaches the Orither that runs: nothing of the app starts.
        Some(agents::MCP) => std::process::exit(agents::mcp::run(args)),
        _ => return run(),
    }
    let Some(options) = orither_viewer::Options::from_args(args) else {
        return eprintln!("the viewer needs a title, an app id, an icon and a mode");
    };
    if let Err(err) = orither_viewer::run(options) {
        eprintln!("{err:#}");
        std::process::exit(1);
    }
}

/// Keeps what this process was started with to itself. An AppImage's runtime hands its
/// program a pipe, and unmounts the image and exits once every holder of that pipe is
/// gone. Programs Orither starts inherited it, and adb's server, which outlives Orither,
/// kept the runtime and its mount alive for days after Orither quit, and after each update.
#[cfg(target_os = "linux")]
fn keep_inherited_files() {
    let Ok(entries) = std::fs::read_dir("/proc/self/fd") else { return };
    let inherited: Vec<i32> = entries
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter(|fd| *fd > 2)
        .collect();
    for fd in inherited {
        // SAFETY: only reads and sets the close-on-exec flag of a descriptor this process
        // holds; one that closed meanwhile makes fcntl fail, which changes nothing.
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFD);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
            }
        }
    }
}

/// The app that `args` asks to open, if they ask for one.
fn requested_app(args: &[String]) -> Option<String> {
    args.iter().position(|arg| arg == OPEN_APP).and_then(|index| args.get(index + 1)).cloned()
}

/// Opens an app for its launcher entry, waiting for the phone if it has to.
fn open_app(app: &AppHandle, package: String) {
    let app = app.clone();
    async_runtime::spawn(async move {
        let link = app.state::<Link>();
        let waited = Instant::now();
        while link.phone().session().is_err() && waited.elapsed() < PHONE_APPEARS_IN {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        if let Err(err) = link.call("screen", "app", json!({ "package": package })).await {
            tracing::warn!("opening {package}: {err:#}");
            show_window(&app);
        }
    });
}

fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    #[cfg(windows)]
    own_app_id();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| match requested_app(&args) {
            Some(package) => open_app(app, package),
            None => show_window(app),
        }))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![BACKGROUND])))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("orither", media::serve)
        .invoke_handler(tauri::generate_handler![
            link::device,
            link::peers,
            link::invite,
            link::cancel_invite,
            link::unpair,
            link::call,
            link::selected,
            link::select,
            link::unlinked,
            link::forget_unlinked,
            theme::theme,
        ])
        .setup(|app| {
            adb::locate(app.handle());
            let data_dir = app.path().app_data_dir().context("no data directory")?;
            let name = gethostname::gethostname().to_string_lossy().into_owned();
            let device = Device { name, kind: DeviceKind::Desktop };
            let config = NodeConfig { data_dir, device, offline: false };
            let link = async_runtime::block_on(Link::start(app.handle().clone(), config))?;
            let unlinked = link.unlinked_now().to_vec();
            app.manage(link);
            agents::listen(app.handle());
            tray::install(app.handle())?;
            theme::watch(app.handle().clone());
            #[cfg(unix)]
            quit_on_terminate(app.handle().clone());
            let args: Vec<String> = std::env::args().collect();
            let background = args.iter().any(|arg| arg == BACKGROUND);
            let clicked = features::restarted_by_click(app.handle());
            match requested_app(&args) {
                Some(package) => open_app(app.handle(), package),
                // Nothing works until a phone is linked again, so the window says why at once.
                None if !background || clicked || !unlinked.is_empty() => show_window(app.handle()),
                None => {}
            }
            if !unlinked.is_empty() {
                tell_unlinked(app.handle(), &unlinked);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps the phone linked, as the tray icon shows.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("starting Orither")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                async_runtime::block_on(app.state::<Link>().shutdown());
            }
        });
}

/// The update unlinked the phones: said in a notification too, for someone away from the window.
fn tell_unlinked(app: &AppHandle, phones: &[String]) {
    use tauri_plugin_notification::NotificationExt;
    let (title, body) = unlinked_words(phones);
    let told = app.notification().builder().title(title).body(body).show();
    if let Err(err) = told {
        tracing::warn!("saying the phones were unlinked: {err}");
    }
}

/// What the notification says about the phones the update unlinked.
fn unlinked_words(phones: &[String]) -> (&'static str, String) {
    let names = match phones {
        [] => "your phones".to_owned(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    if phones.len() > 1 {
        ("Link your phones again", format!("This update unlinked {names} once, to keep them safe. Open Orither to link them again."))
    } else {
        ("Link your phone again", format!("This update unlinked {names} once, to keep it safe. Open Orither to link it again."))
    }
}

/// A logout or a `kill` asks with SIGTERM. Quitting the usual way tells the phone, and
/// takes away the devices Orither added.
#[cfg(unix)]
fn quit_on_terminate(app: AppHandle) {
    use tokio::signal::unix::{SignalKind, signal};

    async_runtime::spawn(async move {
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            terminate.recv().await;
            app.exit(0);
        }
    });
}

/// Windows gives a program the app id of the shortcut that started it. Started from a phone app's
/// shortcut, Orither would take that app's taskbar button and name, so it states its own: the one
/// its installer's shortcut and its notifications use.
#[cfg(windows)]
fn own_app_id() {
    use windows::{Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID, core::HSTRING};

    if let Err(err) = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from("dev.orither.desktop")) } {
        tracing::warn!("setting Orither's app id: {err}");
    }
}

pub(crate) fn show_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg(test)]
mod words {
    use super::unlinked_words;

    #[test]
    fn the_notification_names_the_phones_it_unlinked() {
        let one = unlinked_words(&["POCO F7".into()]);
        assert_eq!(one.0, "Link your phone again");
        assert_eq!(one.1, "This update unlinked POCO F7 once, to keep it safe. Open Orither to link it again.");
        let three = unlinked_words(&["POCO F7".into(), "Pixel 8".into(), "Work phone".into()]);
        assert_eq!(three.0, "Link your phones again");
        assert!(three.1.starts_with("This update unlinked POCO F7, Pixel 8 and Work phone once, to keep them safe."));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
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
        super::keep_inherited_files();
        let listed = std::process::Command::new("ls").arg("/proc/self/fd").output().unwrap();
        let listed = String::from_utf8(listed.stdout).unwrap();
        assert!(!listed.lines().any(|fd| fd == "200"), "the child got it: {listed}");
        // SAFETY: closes the descriptor opened above.
        unsafe { libc::close(given) };
    }
}
