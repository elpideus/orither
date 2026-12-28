//! The Orither desktop app. Everything specific to one feature lives in
//! [`features`]; a feature that only shows the phone's data needs nothing here
//! at all, because the UI's calls pass straight through to the phone.

#[cfg(windows)]
mod activation;
mod adb;
mod afar;
mod agents;
mod autostart;
#[cfg(any(target_os = "linux", windows))]
mod drag;
#[cfg(any(windows, test))]
mod edge;
mod elevation;
mod features;
mod fresh;
#[cfg(target_os = "linux")]
mod gstreamer;
#[cfg(target_os = "linux")]
mod image;
mod link;
mod media;
#[cfg(target_os = "linux")]
mod playing;
mod preferences;
#[cfg(any(windows, test))]
mod sound;
mod theme;
mod tray;
mod usb;

use std::time::{Duration, Instant};

use anyhow::Context;
use orither_link::{Device, DeviceKind, NodeConfig};
use serde_json::json;
#[cfg(windows)]
use tauri::Listener as _;
use tauri::{AppHandle, Manager, RunEvent, WindowEvent, async_runtime};
use tauri_plugin_autostart::MacosLauncher;

use crate::{features::screen::OPEN_APP, link::Link};

/// Passed when the session starts Orither at login, which stays in the tray.
pub(crate) const BACKGROUND: &str = "--background";
/// Runs this program as a window onto the phone, see [`orither_viewer`].
pub(crate) const VIEWER: &str = "--viewer";
/// How long an app opened from the launcher waits for the phone.
pub(crate) const PHONE_APPEARS_IN: Duration = Duration::from_secs(20);

/// Decides what this process is: a window onto the phone, or Orither itself.
pub fn start() {
    #[cfg(target_os = "linux")]
    image::keep_inherited_files();
    #[cfg(target_os = "linux")]
    gstreamer::prepare();
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some(VIEWER) => {}
        // An MCP server for AI tools, which reaches the Orither that runs: nothing of the app starts.
        Some(agents::MCP) => std::process::exit(agents::mcp::run(args)),
        // One task with an administrator's rights, asked for by the running Orither.
        Some(elevation::FLAG) => std::process::exit(elevation::run(args)),
        #[cfg(target_os = "linux")]
        Some(gstreamer::LOOK) => std::process::exit(gstreamer::look()),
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
    features::logs::start();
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
            link::unpair,
            link::call,
            link::selected,
            link::select,
            fresh::started_afresh,
            theme::theme,
        ])
        .setup(|app| {
            // Before anything of Orither is read or written.
            let began = match fresh::begin(app.handle()) {
                Ok(began) => began,
                Err(err) => {
                    fresh::give_up(app.handle(), &err);
                    return Ok(());
                }
            };
            match app.path().app_log_dir() {
                Ok(folder) => features::logs::keep(&folder),
                Err(err) => tracing::warn!("no log folder: {err}"),
            }
            began.log();
            theme::open_window(app.handle())?;
            adb::locate(app.handle());
            #[cfg(target_os = "linux")]
            gstreamer::ready();
            #[cfg(target_os = "linux")]
            playing::prepare(app.handle());
            let data_dir = app.path().app_data_dir().context("no data directory")?;
            let name = gethostname::gethostname().to_string_lossy().into_owned();
            let device = Device { name, kind: DeviceKind::Desktop };
            let config = NodeConfig { data_dir, device, offline: false };
            let link = async_runtime::block_on(Link::start(app.handle().clone(), config))?;
            app.manage(link);
            agents::listen(app.handle());
            tray::install(app.handle())?;
            theme::watch(app.handle().clone());
            #[cfg(windows)]
            autostart::quote_start_line(app.handle());
            #[cfg(unix)]
            quit_on_terminate(app.handle().clone());
            let args: Vec<String> = std::env::args().collect();
            let background = args.iter().any(|arg| arg == BACKGROUND);
            let clicked = features::restarted_by_click(app.handle());
            match requested_app(&args) {
                Some(package) => open_app(app.handle(), package),
                // Nothing works until a phone is linked anew, so the window says why at once.
                None if !background || clicked || began.afresh => first_show(app.handle()),
                None => {}
            }
            Ok(())
        })
        .on_page_load(|_webview, _page| {
            #[cfg(target_os = "linux")]
            if _webview.label() == "main"
                && matches!(_page.event(), tauri::webview::PageLoadEvent::Started)
                && let Some(playing) = _webview.try_state::<std::sync::Arc<playing::Playing>>()
            {
                playing.close_all();
            }
        })
        .on_window_event(|window, event| {
            // Closing the window keeps the phone linked, as the tray icon shows.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                features::say_it_stays(window.app_handle());
            }
        })
        .build(tauri::generate_context!())
        .expect("starting Orither")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                if let Some(link) = app.try_state::<Link>() {
                    async_runtime::block_on(link.shutdown());
                }
                #[cfg(target_os = "linux")]
                image::hold_for_children();
            }
        });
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

/// When the window's page first asked a feature something, which its parts do as they begin to
/// listen. That the page has loaded says less: the browser holds that back for as long as one
/// picture from the phone is on its way, and then every click on a toast had to wait too.
#[cfg(windows)]
static PAGE_ASKED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

#[cfg(windows)]
pub(crate) fn page_asks() {
    PAGE_ASKED.get_or_init(Instant::now);
}

/// Waits for the window's page to listen, which one that was just started does not yet: what it
/// is told before that is lost. Gives up after ten seconds.
#[cfg(windows)]
pub(crate) async fn window_listens() {
    let waited = Instant::now();
    while PAGE_ASKED.get().is_none_or(|at| at.elapsed() < Duration::from_secs(1)) && waited.elapsed() < Duration::from_secs(10) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The most the first window waits for its page before it is shown.
#[cfg(windows)]
const DRAWS_WITHIN: Duration = Duration::from_secs(2);

/// Shows the window as Orither starts. On Windows once its page has drawn: a window shown while
/// the web view still has nothing in it is now and then drawn at the screen's top left corner
/// for a frame, before it appears in its place.
fn first_show(app: &AppHandle) {
    #[cfg(windows)]
    if let Some(window) = app.get_webview_window("main") {
        let (drew, drawn) = tokio::sync::oneshot::channel::<()>();
        // The page says so after its second frame (`index.html`).
        window.once("drawn", move |_| {
            let _ = drew.send(());
        });
        let app = app.clone();
        async_runtime::spawn(async move {
            let _ = tokio::time::timeout(DRAWS_WITHIN, drawn).await;
            show_window(&app);
        });
        return;
    }
    show_window(app);
}

/// Whether the window is on the screen, if perhaps behind others.
pub(crate) fn window_shown(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|window| {
        let is = |asked: tauri::Result<bool>| asked.unwrap_or(false);
        is(window.is_visible()) && !is(window.is_minimized())
    })
}

/// Whether the window is what the person looks at: on the screen, and in front of the others.
pub(crate) fn window_in_front(app: &AppHandle) -> bool {
    window_shown(app) && app.get_webview_window("main").is_some_and(|window| window.is_focused().unwrap_or(false))
}

pub(crate) fn show_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
