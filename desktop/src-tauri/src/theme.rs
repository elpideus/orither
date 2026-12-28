//! Follows the desktop's colors, the moment they change. On Linux they come from KDE's color
//! scheme, else from the GTK colors the person set, else from the GTK theme in use, else from the
//! light or dark preference and the accent every desktop states through the XDG portal
//! (`theme/linux.rs`). Windows keeps the last two in the registry (`theme/windows.rs`). Anywhere
//! else the UI keeps its own default: neutral greys, with the icon's green for an accent.

#[cfg(target_os = "linux")]
mod css;
#[cfg(target_os = "linux")]
mod kde;
#[cfg(target_os = "linux")]
#[path = "theme/linux.rs"]
mod system;
#[cfg(windows)]
#[path = "theme/windows.rs"]
mod system;

use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewWindowBuilder, window::Color};

/// What the app hears whenever the colors change.
pub const CHANGED: &str = "theme";
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Theme {
    pub window: String,
    pub view: String,
    /// Between the view and a button, where the desktop has one.
    pub card: Option<String>,
    pub button: String,
    pub text: String,
    pub dim: String,
    pub accent: String,
    pub on_accent: String,
}

type Rgb = [u8; 3];

/// How far text, and what is drawn in the accent, has to stand out from the window.
const STANDS_OUT: f64 = 4.5;

/// What was read last, and whether anything was yet. Nothing is what a desktop without colors has.
static SEEN: Mutex<Option<Option<Theme>>> = Mutex::new(None);

#[tauri::command(async)]
pub fn theme() -> Option<Theme> {
    seen()
}

/// The desktop's colors, or else Orither's own, which the UI keeps too.
pub fn current() -> Theme {
    seen().unwrap_or_else(|| own(false, None))
}

fn seen() -> Option<Theme> {
    SEEN.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(read).clone()
}

#[cfg(any(target_os = "linux", windows))]
fn read() -> Option<Theme> {
    system::read()
}

#[cfg(not(any(target_os = "linux", windows)))]
fn read() -> Option<Theme> {
    None
}

/// Makes Orither's window, not shown yet, in the desktop's background from its first moment. The
/// page asks for the colors itself, but draws before it has them. Called on the main thread.
pub fn open_window(app: &AppHandle) -> tauri::Result<()> {
    #[cfg(target_os = "linux")]
    system::note_gtk_theme();
    let mut window = WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?;
    // Windows would put it where its cascade has got to, which on a laptop's screen leaves the
    // bottom of this window, and the first run's button, behind the taskbar.
    #[cfg(windows)]
    {
        window = window.center().prevent_overflow();
    }
    if let Some(theme) = seen()
        && let Ok(color) = theme.window.parse::<Color>()
    {
        window = window.background_color(color).initialization_script(first_colors(&theme));
    }
    let window = window.build()?;
    #[cfg(target_os = "linux")]
    system::hide_until_drawn(&window);
    #[cfg(windows)]
    crate::edge::keep_out(&window);
    #[cfg(not(any(target_os = "linux", windows)))]
    drop(window);
    Ok(())
}

/// What the page runs before anything else. WebView2 does so before there is an element to color. The
/// splash (`index.html`) has colors of its own, which stay as they are when the page takes on all others.
fn first_colors(theme: &Theme) -> String {
    let (window, mark) = (&theme.window, mark(theme));
    format!(
        r#"{{
  const colors = {{ "--bg": "{window}", "--splash": "{window}", "--mark": "{mark}" }};
  const paint = () => document.documentElement && (Object.entries(colors).forEach((color) => document.documentElement.style.setProperty(...color)), true);
  if (!paint()) new MutationObserver((_, waiting) => paint() && waiting.disconnect()).observe(document, {{ childList: true }});
}}"#
    )
}

/// What the splash draws Orither's mark in: the accent, only as far toward black or white as it takes
/// to stand out from the window.
fn mark(theme: &Theme) -> String {
    const STEPS: u8 = 25;
    let rgb = |color: &str| color.parse::<Color>().map(|Color(red, green, blue, _)| [red, green, blue]);
    let (Ok(window), Ok(accent)) = (rgb(&theme.window), rgb(&theme.accent)) else { return own(false, None).accent };
    let away = words_on(window);
    let seen = |color: &Rgb| contrast(*color, window) >= STANDS_OUT;
    hex((0..STEPS).map(|step| mix(accent, away, f64::from(step) / f64::from(STEPS))).find(seen).unwrap_or(away))
}

/// Tells the UI whenever the colors change. Called on the main thread, once.
pub fn watch(app: AppHandle) {
    #[cfg(target_os = "linux")]
    system::follow_font(&app);
    #[cfg(any(target_os = "linux", windows))]
    system::watch(move |theme| {
        #[cfg(windows)]
        system::color_title_bars(&app, theme.as_ref());
        let seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner).replace(theme.clone());
        if seen != Some(theme.clone()) {
            if let Some(theme) = &theme {
                paint_behind(&app, theme);
            }
            let _ = app.emit(CHANGED, &theme);
        }
    });
    #[cfg(not(any(target_os = "linux", windows)))]
    drop(app);
}

/// Along its edges, a window that grows shows its own background before the page's.
fn paint_behind(app: &AppHandle, Theme { window, .. }: &Theme) {
    if let (Some(shown), Ok(color)) = (app.get_webview_window("main"), window.parse()) {
        let _ = shown.set_background_color(Some(color));
    }
}

/// Orither's own colors in the wanted brightness, around the wanted accent or its own. The UI
/// starts with the same ones (`core/palette.ts`), and makes any accent readable where it needs to be.
fn own(light: bool, accent: Option<Rgb>) -> Theme {
    let [window, view, card, button, text, dim, own, on_own] = if light {
        ["#f3f3f3", "#f9f9f9", "#fdfdfd", "#ffffff", "#1b1b1b", "#5c5c5c", "#136f3d", "#ffffff"]
    } else {
        ["#171717", "#1c1c1c", "#202020", "#252525", "#ebebeb", "#a0a0a0", "#3ddc84", "#062012"]
    };
    Theme {
        window: window.into(),
        view: view.into(),
        card: Some(card.into()),
        button: button.into(),
        text: text.into(),
        dim: dim.into(),
        accent: accent.map_or(own.into(), hex),
        on_accent: accent.map_or(on_own.into(), |accent| hex(words_on(accent))),
    }
}

fn hex([red, green, blue]: Rgb) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

fn mix(from: Rgb, to: Rgb, share: f64) -> Rgb {
    std::array::from_fn(|part| (f64::from(from[part]) * (1.0 - share) + f64::from(to[part]) * share).round() as u8)
}

/// How far two colors stand out from each other, from 1 to 21, as WCAG measures it.
fn contrast(one: Rgb, other: Rgb) -> f64 {
    let luminance = |color: Rgb| {
        let [red, green, blue] = color.map(|part| {
            let part = f64::from(part) / 255.0;
            if part <= 0.040_45 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    };
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// Black or white words, whichever can be read better on the color.
fn words_on(color: Rgb) -> Rgb {
    const BLACK: Rgb = [0x14; 3];
    const WHITE: Rgb = [0xff; 3];
    if contrast(BLACK, color) > contrast(WHITE, color) { BLACK } else { WHITE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_own_colors_keep_text_readable_on_the_accent() {
        assert_eq!(own(false, Some([0xe6, 0xa5, 0xd9])).on_accent, "#141414");
        assert_eq!(own(true, Some([0, 0, 120])).on_accent, "#ffffff");
        assert_eq!(own(false, None).on_accent, "#062012");
        assert_eq!(own(true, None).accent, "#136f3d");
    }

    #[test]
    fn the_splash_draws_the_mark_in_an_accent_that_can_be_seen() {
        assert_eq!(mark(&own(false, None)), "#3ddc84");
        assert_eq!(mark(&own(true, None)), "#136f3d");
        assert_eq!(mark(&own(false, Some([0xe6, 0xa5, 0xd9]))), "#e6a5d9");
        // Breeze's blue is too light for its own light window.
        let blue = own(true, Some([0x3d, 0xae, 0xe9]));
        let shown = mark(&blue).parse::<Color>().map(|Color(red, green, blue, _)| [red, green, blue]).unwrap();
        assert!(shown != [0x3d, 0xae, 0xe9] && contrast(shown, [0xf3; 3]) >= STANDS_OUT);
    }

    #[test]
    fn contrast_is_measured_as_wcag_does() {
        assert!((contrast([0; 3], [255; 3]) - 21.0).abs() < 0.001);
        assert!((contrast([0x77; 3], [255; 3]) - 4.478).abs() < 0.001);
    }
}
