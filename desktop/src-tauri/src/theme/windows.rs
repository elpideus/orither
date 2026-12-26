//! Windows' light or dark setting for apps, and its accent color, from Settings > Personalization
//! > Colors. Both are in the registry, which says when they change.

use windows::{
    Win32::{
        Foundation::{COLORREF, HANDLE, HWND, WAIT_OBJECT_0},
        Graphics::Dwm::{DWMWA_CAPTION_COLOR, DwmSetWindowAttribute},
        System::{
            Registry::{HKEY, REG_NOTIFY_CHANGE_LAST_SET, RegNotifyChangeKeyValue},
            Threading::{CreateEventW, INFINITE, WaitForMultipleObjects},
        },
    },
    core::{Error, Result},
};
use tauri::{AppHandle, Manager};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

use super::{Rgb, Theme, own};

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const DWM: &str = r"Software\Microsoft\Windows\DWM";

pub fn read() -> Option<Theme> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let value = |path: &str, name: &str| user.open_subkey(path).and_then(|key| key.get_value::<u32, _>(name)).ok();
    // Windows from before its dark mode has no such value, and was light.
    let light = value(PERSONALIZE, "AppsUseLightTheme").is_none_or(|light| light != 0);
    Some(own(light, value(DWM, "AccentColor").map(accent_color)))
}

/// Gives title bars the window's color, so that the two are one. Windows 10 has no such setting,
/// refuses, and keeps its own.
pub fn color_title_bars(app: &AppHandle, theme: Option<&Theme>) {
    let Some(color) = theme.and_then(|theme| u32::from_str_radix(theme.window.trim_start_matches('#'), 16).ok()) else { return };
    // Windows counts its colors from blue, the other way round.
    let color = COLORREF(color.swap_bytes() >> 8);
    for window in app.webview_windows().values() {
        let Ok(handle) = window.hwnd() else { continue };
        // SAFETY: the window is Orither's own, and the color is there for as long as the call takes.
        let _ = unsafe { DwmSetWindowAttribute(HWND(handle.0), DWMWA_CAPTION_COLOR, (&raw const color).cast(), size_of::<COLORREF>() as u32) };
    }
}

/// Windows keeps its accent as 0xAABBGGRR.
fn accent_color(value: u32) -> Rgb {
    let [red, green, blue, _] = value.to_le_bytes();
    [red, green, blue]
}

pub fn watch(tell: impl Fn(Option<Theme>) + Send + 'static) {
    let follow = move || {
        if let Err(err) = follow(&tell) {
            tracing::warn!("Windows' colors are not followed: {err}");
        }
    };
    if let Err(err) = std::thread::Builder::new().name("theme".into()).spawn(follow) {
        tracing::warn!("Windows' colors are not followed: {err}");
    }
}

fn follow(tell: &impl Fn(Option<Theme>)) -> Result<()> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let keys: Vec<RegKey> = [PERSONALIZE, DWM].into_iter().filter_map(|path| user.open_subkey(path).ok()).collect();
    // SAFETY: plain events that reset themselves, kept for as long as this thread runs.
    let changed = keys.iter().map(|_| unsafe { CreateEventW(None, false, false, None) }).collect::<Result<Vec<_>>>()?;
    // Asked for before looking, so that no change falls between the two. Each asks for one change.
    for (key, changed) in keys.iter().zip(&changed) {
        notify(key, *changed)?;
    }
    loop {
        tell(read());
        // SAFETY: the events are open.
        let first = unsafe { WaitForMultipleObjects(&changed, false, INFINITE) }.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        let (Some(key), Some(changed)) = (keys.get(first), changed.get(first)) else { return Err(Error::from_thread()) };
        notify(key, *changed)?;
    }
}

fn notify(key: &RegKey, changed: HANDLE) -> Result<()> {
    // SAFETY: the key and the event are open, and this thread, which the notice lasts as long as, waits for it.
    unsafe { RegNotifyChangeKeyValue(HKEY(key.raw_handle() as _), false, REG_NOTIFY_CHANGE_LAST_SET, Some(changed), true) }.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_accent() {
        assert_eq!(accent_color(0xffd4_7800), [0x00, 0x78, 0xd4]);
        assert_eq!(own(true, Some(accent_color(0xff84_dc3d))).accent, "#3ddc84");
    }
}
