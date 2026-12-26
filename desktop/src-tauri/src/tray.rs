//! The tray icon, which is what is left of Orither when its window is closed.

use std::sync::Mutex;

use serde_json::{Value, json};
use tauri::{
    AppHandle, Manager, Wry, async_runtime,
    menu::{IsMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use crate::link::Link;

const TRAY: &str = "main";

/// What the tray says beside the usual.
#[derive(Default)]
struct News {
    /// The version ready to install.
    update: Option<String>,
    /// Who sees this computer's screens, where the system does not say so itself.
    #[cfg(windows)]
    watching: Option<String>,
    /// The phone that films for a program on this computer.
    #[cfg(windows)]
    filming: Option<String>,
}

static NEWS: Mutex<News> = Mutex::new(News {
    update: None,
    #[cfg(windows)]
    watching: None,
    #[cfg(windows)]
    filming: None,
});

impl News {
    fn menu(&self, app: &AppHandle) -> tauri::Result<Menu<Wry>> {
        let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
        let mut items = vec![item("open", "Open Orither")?];
        #[cfg(windows)]
        if self.watching.is_some() {
            items.push(item("stop-screens", "Stop showing this computer's screens")?);
        }
        #[cfg(windows)]
        if self.filming.is_some() {
            items.push(item("stop-camera", "Turn off the phone's camera")?);
        }
        if let Some(version) = &self.update {
            items.push(item("update", &format!("Restart to update to {version}"))?);
        }
        items.push(item("quit", "Quit")?);
        let items: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|item| item as _).collect();
        Menu::with_items(app, &items)
    }

    fn tooltip(&self) -> String {
        #[cfg(windows)]
        match (&self.watching, &self.filming) {
            (Some(watching), None) => return format!("{watching} can see this computer's screens"),
            (None, Some(filming)) => return format!("{filming}'s camera is on"),
            (Some(watching), Some(filming)) => return format!("{watching} can see this computer's screens, and {filming}'s camera is on"),
            (None, None) => {}
        }
        self.update.as_ref().map_or("Orither".into(), |version| format!("Orither, {version} is ready to install"))
    }
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    TrayIconBuilder::with_id(TRAY)
        .icon(app.default_window_icon().cloned().expect("the bundle has an icon"))
        .tooltip("Orither")
        .menu(&News::default().menu(app)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => crate::show_window(app),
            "update" => call(app, "updates", "install", json!({})),
            #[cfg(windows)]
            "stop-screens" => call(app, "screens", "stop", json!({})),
            #[cfg(windows)]
            "stop-camera" => call(app, "hardware", "set", json!({ "id": "camera", "on": false })),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                crate::show_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn call(app: &AppHandle, feature: &'static str, method: &'static str, body: Value) {
    let app = app.clone();
    async_runtime::spawn(async move {
        if let Err(err) = app.state::<Link>().call(feature, method, body).await {
            tracing::warn!("{feature} {method} from the tray: {err:#}");
        }
    });
}

/// Offers to install the update to `version` from the tray, or stops offering with `None`.
pub fn offer_update(app: &AppHandle, version: Option<&str>) {
    show(app, |news| news.update = version.map(Into::into));
}

/// Marks the icon and offers to stop it while phones see this computer's screens.
#[cfg(windows)]
pub fn screens_shared_with(app: &AppHandle, phones: &[String]) {
    mark(app, |news| news.watching = (!phones.is_empty()).then(|| phones.join(", ")));
}

/// The same while a phone's camera films for a program on this computer.
#[cfg(windows)]
pub fn phone_films(app: &AppHandle, phone: Option<&str>) {
    mark(app, |news| news.filming = phone.map(Into::into));
}

/// The icon has a red dot for as long as there is something to watch out for.
#[cfg(windows)]
fn mark(app: &AppHandle, change: impl FnOnce(&mut News)) {
    show(app, change);
    let marks = {
        let news = NEWS.lock().unwrap();
        news.watching.is_some() || news.filming.is_some()
    };
    let (Some(tray), Some(icon)) = (app.tray_by_id(TRAY), app.default_window_icon()) else { return };
    let icon = if marks {
        tauri::image::Image::new_owned(marked(icon.rgba(), icon.width() as usize, 0.26), icon.width(), icon.height())
    } else {
        icon.clone()
    };
    let _ = tray.set_icon(Some(icon));
    // Windows 11 keeps new icons out of sight behind an arrow, so the window's button in the
    // taskbar has the dot too.
    if let Some(window) = app.get_webview_window("main") {
        const SIDE: usize = 32;
        let dot = marked(&[0; SIDE * SIDE * 4], SIDE, 0.5);
        let dot = marks.then(|| tauri::image::Image::new_owned(dot, SIDE as u32, SIDE as u32));
        let _ = window.set_overlay_icon(dot);
    }
}

fn show(app: &AppHandle, change: impl FnOnce(&mut News)) {
    let mut news = NEWS.lock().unwrap();
    change(&mut news);
    let Some(tray) = app.tray_by_id(TRAY) else { return };
    match news.menu(app) {
        Ok(menu) => {
            let _ = tray.set_menu(Some(menu));
            let _ = tray.set_tooltip(Some(news.tooltip()));
        }
        Err(err) => tracing::warn!("tray menu: {err}"),
    }
}

/// An icon of this width with a red dot in its lower right corner, whose radius is this share of
/// its side.
#[cfg(any(windows, test))]
fn marked(rgba: &[u8], width: usize, radius: f32) -> Vec<u8> {
    let mut marked = rgba.to_vec();
    let height = rgba.len() / 4 / width;
    let radius = width.min(height) as f32 * radius;
    let middle = (width as f32 - radius, height as f32 - radius);
    for (at, pixel) in marked.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((at % width) as f32 + 0.5, (at / width) as f32 + 0.5);
        if (x - middle.0).hypot(y - middle.1) <= radius {
            pixel.copy_from_slice(&[0xE5, 0x39, 0x35, 0xFF]);
        }
    }
    marked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_covers_only_the_lower_right_corner() {
        let plain = vec![7; 32 * 32 * 4];
        let marked = marked(&plain, 32, 0.26);
        let pixel = |x: usize, y: usize| &marked[(y * 32 + x) * 4..][..4];
        assert_eq!(pixel(24, 24), [0xE5, 0x39, 0x35, 0xFF]);
        assert_eq!(pixel(0, 0), [7; 4]);
        assert_eq!(pixel(12, 24), [7; 4]);
        assert_eq!(marked.len(), plain.len());
    }
}
