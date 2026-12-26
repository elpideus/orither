//! Where a Linux desktop's colors are, in the order they are asked, and how a change is heard of.

use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use gtk::{
    gio::{self, prelude::*},
    glib::{self, Variant, VariantTy},
    prelude::{GtkSettingsExt, WidgetExt},
};
use tauri::{AppHandle, Listener, Manager, WebviewWindow};
use tokio::sync::Notify;
use webkit2gtk::{SettingsExt, WebViewExt};

use super::{Rgb, Theme, contrast, css, hex, kde, own, words_on};

/// How far text has to stand out from the window for a scheme to be followed at all.
const READABLE: f64 = 4.5;
/// How far dimmed text is on its way to the window, where a desktop has no color for it.
const DIMMED: f64 = 0.35;
/// How long a change is left to finish. A scheme is written in several files, one after another.
const SETTLE: Duration = Duration::from_millis(150);
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_SETTINGS: &str = "org.freedesktop.portal.Settings";
const PORTAL_TIMEOUT_MS: i32 = 400;
const APPEARANCE: &str = "org.freedesktop.appearance";

/// The colors a source names. A window, its text and an accent are the least that can be followed.
pub struct Found {
    pub window: Rgb,
    pub view: Option<Rgb>,
    pub card: Option<Rgb>,
    pub button: Option<Rgb>,
    pub text: Rgb,
    pub dim: Option<Rgb>,
    pub accent: Rgb,
    pub on_accent: Option<Rgb>,
}

impl Found {
    /// Nothing for a scheme whose text cannot be read on its window. What it does not name is made
    /// from what it does, and the UI puts layers in order that are not.
    fn theme(self) -> Option<Theme> {
        if contrast(self.text, self.window) < READABLE {
            return None;
        }
        let view = self.view.unwrap_or(self.window);
        Some(Theme {
            window: hex(self.window),
            view: hex(view),
            card: self.card.map(hex),
            button: hex(self.button.or(self.card).unwrap_or(view)),
            text: hex(self.text),
            dim: hex(self.dim.unwrap_or_else(|| mix(self.text, self.window, DIMMED))),
            accent: hex(self.accent),
            on_accent: hex(self.on_accent.unwrap_or_else(|| words_on(self.accent))),
        })
    }
}

pub fn mix(from: Rgb, to: Rgb, share: f64) -> Rgb {
    std::array::from_fn(|part| (f64::from(from[part]) * (1.0 - share) + f64::from(to[part]) * share).round() as u8)
}

/// The name of the GTK theme in use, and whether its dark side is. GTK may only be asked on the
/// main thread, which writes them here.
static GTK_THEME: Mutex<(String, bool)> = Mutex::new((String::new(), false));

/// What the session says of itself.
#[derive(Default)]
pub struct Desktop {
    /// Its colors are KDE's: Plasma, or a session whose Qt apps look as they do there.
    pub kde: bool,
    /// The tool that dresses Qt apps in a session that is not KDE's: "qt6ct" or "qt5ct".
    pub qt_tool: Option<String>,
    pub gnome: bool,
    pub gtk_theme: String,
    pub gtk_dark: bool,
}

impl Desktop {
    fn here() -> Self {
        let said = |name| env::var(name).unwrap_or_default();
        let desktop = said("XDG_CURRENT_DESKTOP");
        let platform = said("QT_QPA_PLATFORMTHEME");
        let is_platform = |name: &str| platform.split([':', ';']).any(|one| one.eq_ignore_ascii_case(name));
        let (gtk_theme, gtk_dark) = GTK_THEME.lock().unwrap_or_else(PoisonError::into_inner).clone();
        Self {
            kde: desktop.split(':').any(|one| one == "KDE") || is_platform("kde"),
            qt_tool: ["qt6ct", "qt5ct"].into_iter().find(|tool| is_platform(tool)).map(Into::into),
            gnome: desktop.split(':').any(|one| one == "GNOME"),
            gtk_theme,
            gtk_dark,
        }
    }
}

/// The folders settings and data are in, the person's own first, and every file that was looked
/// for in them, there or not: a change to one of these can change the colors.
#[derive(Default)]
pub struct Files {
    pub home: PathBuf,
    pub config: Vec<PathBuf>,
    pub data: Vec<PathBuf>,
    asked: BTreeSet<PathBuf>,
}

impl Files {
    fn here() -> Self {
        let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let folders = |own: &str, or: &str, all: &str, or_all: &str| {
            let own = env::var_os(own).filter(|folder| !folder.is_empty()).map_or_else(|| home.join(or), PathBuf::from);
            let all = env::var_os(all).filter(|folders| !folders.is_empty()).unwrap_or_else(|| or_all.into());
            std::iter::once(own).chain(env::split_paths(&all)).collect()
        };
        Self {
            config: folders("XDG_CONFIG_HOME", ".config", "XDG_CONFIG_DIRS", "/etc/xdg"),
            data: folders("XDG_DATA_HOME", ".local/share", "XDG_DATA_DIRS", "/usr/local/share:/usr/share"),
            asked: BTreeSet::new(),
            home,
        }
    }

    pub fn read(&mut self, path: &Path) -> Option<String> {
        self.asked.insert(path.into());
        // A link is followed to its file, which is the one that changes.
        self.asked.extend(path.canonicalize());
        fs::read_to_string(path).ok()
    }

    /// Where GTK themes are.
    pub fn themes(&self) -> Vec<PathBuf> {
        let (own, all) = self.data.split_first().map_or((None, &[][..]), |(own, all)| (Some(own), all));
        own.map(|own| own.join("themes")).into_iter().chain([self.home.join(".themes")]).chain(all.iter().map(|folder| folder.join("themes"))).collect()
    }
}

pub fn read() -> Option<Theme> {
    look().0
}

/// The colors, and the files they depend on.
fn look() -> (Option<Theme>, BTreeSet<PathBuf>) {
    let (desktop, mut files) = (Desktop::here(), Files::here());
    let theme = in_files(&desktop, &mut files).or_else(|| preference(&desktop, &portal_says));
    (theme, files.asked)
}

/// The first source that can be followed: KDE's scheme, the GTK colors the person set, the GTK
/// theme in use.
fn in_files(desktop: &Desktop, files: &mut Files) -> Option<Theme> {
    let sources: [fn(&Desktop, &mut Files) -> Option<Found>; 3] = [kde::read, |_, files| css::own(files), css::theme_in_use];
    sources.iter().find_map(|source| source(desktop, files)?.theme())
}

/// Light or dark, and the accent, as every desktop says them through the portal, on Orither's own greys.
fn preference(desktop: &Desktop, says: &dyn Fn(&str) -> Option<Variant>) -> Option<Theme> {
    const DARK: u32 = 1;
    const LIGHT: u32 = 2;
    let light = match says("color-scheme")?.get::<u32>()? {
        DARK => false,
        LIGHT => true,
        // GNOME has no word for light but "none".
        _ => desktop.gnome && !desktop.gtk_dark && !desktop.gtk_theme.ends_with("-dark"),
    };
    Some(own(light, says("accent-color").and_then(|accent| accent_color(accent.get()?))))
}

/// Portal colors run from 0 to 1, and anything outside that means none was chosen.
fn accent_color((red, green, blue): (f64, f64, f64)) -> Option<Rgb> {
    let parts = [red, green, blue];
    parts.iter().all(|part| (0.0..=1.0).contains(part)).then(|| parts.map(|part| (part * 255.0).round() as u8))
}

/// "Read" and not the newer "ReadOne", which Ubuntu 22.04 does not have. It wraps its answer once more.
fn portal_says(setting: &str) -> Option<Variant> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
    let ask = (APPEARANCE, setting).to_variant();
    let reply = VariantTy::new("(v)").ok()?;
    let answer = bus.call_sync(Some(PORTAL), PORTAL_PATH, PORTAL_SETTINGS, "Read", Some(&ask), Some(reply), gio::DBusCallFlags::NONE, PORTAL_TIMEOUT_MS, gio::Cancellable::NONE);
    let mut value = answer.ok()?.child_value(0);
    while value.is::<Variant>() {
        value = value.as_variant()?;
    }
    Some(value)
}

/// What the page says once it has drawn (`main.tsx`), and how long that may take.
const DRAWN: &str = "drawn";
const DRAWS_WITHIN: Duration = Duration::from_secs(3);
/// As good as none, but GTK draws nothing at all for none, and WebKitGTK then waits with its first picture.
const UNSEEN: f64 = 0.004;

/// Lets the window's own background show until the page has drawn, since WebKitGTK's first picture
/// is sometimes an empty one, in black.
pub fn hide_until_drawn(window: &WebviewWindow) {
    let _ = window.with_webview(|view| {
        let view = view.inner();
        view.set_opacity(UNSEEN);
        // Started in the background, the page draws nothing before the window is first shown.
        view.connect_map(|view| {
            let view = view.clone();
            glib::timeout_add_local_once(DRAWS_WITHIN, move || view.set_opacity(1.0));
        });
    });
    let drawn = window.clone();
    window.once(DRAWN, move |_| drop(drawn.with_webview(|view| view.inner().set_opacity(1.0))));
}

/// The size of a web page's text, before anything else is said of it.
const TEXT_PX: f64 = 16.0;

/// Gives the window's text the desktop's font and its size, now and whenever they change. The web
/// view follows the desktop's text scaling itself, but not the font's size, and its `system-ui`
/// stays the font it first was. So the page writes in `sans-serif` (`core/theme.ts`).
pub fn follow_font(app: &AppHandle) {
    let (Some(settings), Some(window)) = (gtk::Settings::default(), app.get_webview_window("main")) else { return };
    let fit = move |settings: &gtk::Settings| {
        let font = settings.gtk_font_name().unwrap_or_default();
        let size = text_px(&font);
        let family = gtk::pango::FontDescription::from_string(&font).family();
        let _ = window.with_webview(move |view| {
            if let Some(settings) = WebViewExt::settings(&view.inner()) {
                settings.set_sans_serif_font_family(family.as_deref().unwrap_or("sans-serif"));
                settings.set_default_font_size(size);
            }
        });
    };
    fit(&settings);
    settings.connect_gtk_font_name_notify(fit);
}

/// 10 and 11 points are what desktops start with, and are both the usual size here.
fn text_px(font: &str) -> u32 {
    let font = gtk::pango::FontDescription::from_string(font);
    let size = f64::from(font.size()) / f64::from(gtk::pango::SCALE);
    let points = if font.is_size_absolute() { size * 0.75 } else { size };
    let scale = if points > 11.0 { points / 11.0 } else if points > 0.0 && points < 10.0 { points / 10.0 } else { 1.0 };
    (TEXT_PX * scale).round() as u32
}

/// Keeps the GTK theme's name for whoever looks: only the main thread may ask GTK.
pub fn note_gtk_theme() {
    let Some(settings) = gtk::Settings::default() else { return };
    let theme = (settings.gtk_theme_name().unwrap_or_default().into(), settings.is_gtk_application_prefer_dark_theme());
    *GTK_THEME.lock().unwrap_or_else(PoisonError::into_inner) = theme;
}

/// Looks again whenever a file, the GTK theme or the portal's settings change.
pub fn watch(tell: impl Fn(Option<Theme>) + Send + 'static) {
    let changed = Arc::new(Notify::new());
    if let Some(settings) = gtk::Settings::default() {
        let note = {
            let changed = changed.clone();
            move |_: &gtk::Settings| {
                note_gtk_theme();
                changed.notify_one();
            }
        };
        settings.connect_gtk_theme_name_notify(note.clone());
        settings.connect_gtk_application_prefer_dark_theme_notify(note);
    }
    let follow = move || {
        let context = glib::MainContext::new();
        let _ = context.with_thread_default(|| context.block_on(follow(&tell, &changed)));
    };
    if let Err(err) = std::thread::Builder::new().name("theme".into()).spawn(follow) {
        tracing::warn!("the desktop's colors are not followed: {err}");
    }
}

async fn follow(tell: &impl Fn(Option<Theme>), changed: &Arc<Notify>) {
    let bus = gio::bus_get_future(gio::BusType::Session).await;
    if let Ok(bus) = &bus {
        let changed = changed.clone();
        bus.signal_subscribe(Some(PORTAL), Some(PORTAL_SETTINGS), Some("SettingChanged"), Some(PORTAL_PATH), Some(APPEARANCE), gio::DBusSignalFlags::NONE, move |_, _, _, _, _, _| {
            changed.notify_one();
        });
    }
    // The files, and what tells of each for as long as it is kept.
    let mut watched = (BTreeSet::new(), Vec::new());
    loop {
        let (theme, files) = look();
        tell(theme);
        let files: BTreeSet<PathBuf> = files.iter().map(|file| nearest(file)).collect();
        if files != watched.0 {
            let monitors = files.iter().filter_map(|file| monitor(file, changed)).collect();
            watched = (files, monitors);
            // One of them may have changed before it was watched.
            continue;
        }
        changed.notified().await;
        glib::timeout_future(SETTLE).await;
    }
}

/// The file, or while there is no folder for it, the first folder on the way that is missing.
fn nearest(file: &Path) -> PathBuf {
    let mut at = file;
    while let Some(folder) = at.parent().filter(|folder| !folder.exists()) {
        at = folder;
    }
    at.into()
}

fn monitor(file: &Path, changed: &Arc<Notify>) -> Option<gio::FileMonitor> {
    let monitor = gio::File::for_path(file).monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE).ok()?;
    let changed = changed.clone();
    monitor.connect_changed(move |_, _, _, _| changed.notify_one());
    Some(monitor)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const UI: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/dev/schemes.json");

    fn fixture(name: &str) -> Files {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/theme/fixtures").join(name);
        Files { config: vec![root.join("config")], data: vec![root.join("data")], home: root.join("home"), asked: BTreeSet::new() }
    }

    fn session(name: &str) -> Desktop {
        let gtk_theme = match name {
            "greybird" => "Greybird",
            "mint-y-dark" => "Mint-Y-Dark",
            _ => "Adwaita",
        };
        Desktop { kde: fixture(name).config[0].join("kdeglobals").exists(), gtk_theme: gtk_theme.into(), ..Desktop::default() }
    }

    fn follow(name: &str) -> Option<Theme> {
        in_files(&session(name), &mut fixture(name))
    }

    /// The UI's tests and pictures are of these same schemes, as they are read here.
    #[test]
    fn reads_every_scheme_as_the_ui_is_tried_with_it() {
        let fixtures = fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/theme/fixtures")).unwrap();
        let names = fixtures.map(|folder| folder.unwrap().file_name().into_string().unwrap()).filter(|name| name != "broken");
        let read: BTreeMap<String, serde_json::Value> = names.map(|name| (name.clone(), serde_json::to_value(follow(&name)).unwrap())).collect();
        let tried: BTreeMap<String, serde_json::Value> = serde_json::from_str(&fs::read_to_string(UI).unwrap()).unwrap();
        assert_eq!(read, tried, "{}", serde_json::to_string_pretty(&read).unwrap());
    }

    #[test]
    fn a_broken_scheme_gives_way_to_the_next_source() {
        assert_eq!(follow("broken"), follow("matugen"));
        assert!(follow("broken").is_some());
    }

    #[test]
    fn kde_wins_over_gtk_and_a_persons_colors_over_the_theme() {
        let mut files = fixture("grey-pink");
        files.config.push(fixture("matugen").config.remove(0));
        files.data.push(fixture("mint-y-dark").data.remove(0));
        let desktop = |kde| Desktop { kde, gtk_theme: "Mint-Y-Dark".into(), ..Desktop::default() };
        assert_eq!(in_files(&desktop(true), &mut files), follow("grey-pink"));
        // Not a KDE session: its settings, still there from another day, count for nothing.
        assert_eq!(in_files(&desktop(false), &mut files), follow("mint-y-dark"));
        files.config.remove(0);
        assert_eq!(in_files(&desktop(false), &mut files), follow("matugen"));
    }

    #[test]
    fn a_scheme_that_qt6ct_uses_is_followed() {
        let folder = std::env::temp_dir().join(format!("orither-theme-{}", std::process::id()));
        let scheme = fixture("breeze-dark").data[0].join("color-schemes/BreezeDark.colors");
        fs::create_dir_all(folder.join("qt6ct")).unwrap();
        fs::write(folder.join("qt6ct/qt6ct.conf"), format!("[Appearance]\ncolor_scheme_path={}\n", scheme.display())).unwrap();
        let mut files = Files { config: vec![folder.clone()], ..Files::default() };
        let desktop = Desktop { qt_tool: Some("qt6ct".into()), ..Desktop::default() };
        assert_eq!(in_files(&desktop, &mut files), follow("breeze-dark"));
        assert!(files.asked.contains(&scheme));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn gtks_own_theme_leaves_it_to_the_desktops_preference() {
        assert_eq!(in_files(&Desktop { gtk_theme: "Adwaita".into(), ..Desktop::default() }, &mut Files::default()), None);
        let says = |scheme: u32, accent: (f64, f64, f64)| move |setting: &str| Some(if setting == "color-scheme" { scheme.to_variant() } else { accent.to_variant() });
        let none = (-1.0, -1.0, -1.0);
        let (any, gnome) = (Desktop::default(), Desktop { gnome: true, ..Desktop::default() });
        let dark = Desktop { gnome: true, gtk_theme: "Adwaita-dark".into(), ..Desktop::default() };
        assert_eq!(preference(&any, &says(2, none)), Some(own(true, None)));
        assert_eq!(preference(&any, &says(1, (1.0, 0.0, 0.2))), Some(own(false, Some([255, 0, 51]))));
        assert_eq!(preference(&any, &says(0, none)), Some(own(false, None)));
        assert_eq!(preference(&gnome, &says(0, none)), Some(own(true, None)));
        assert_eq!(preference(&dark, &says(0, none)), Some(own(false, None)));
        assert_eq!(preference(&any, &|_| None), None);
    }

    #[test]
    fn text_is_as_large_as_the_desktops() {
        assert_eq!(["Adwaita Sans 11", "Noto Sans,  10", "Sans", ""].map(text_px), [16; 4]);
        assert_eq!(["Noto Serif 14", "Noto Sans Bold 9", "Sans 24px"].map(text_px), [20, 14, 26]);
    }

    #[test]
    fn a_missing_file_is_watched_from_the_folder_there_is() {
        let folder = fixture("grey-pink").config.remove(0);
        assert_eq!(nearest(&folder.join("gtk-4.0/deep/gtk.css")), folder.join("gtk-4.0"));
        assert_eq!(nearest(&folder.join("kdeglobals")), folder.join("kdeglobals"));
    }

    #[test]
    fn what_a_scheme_leaves_out_is_made_from_the_rest() {
        let least = Found { window: [0x17; 3], view: None, card: None, button: None, text: [0xeb; 3], dim: None, accent: [0xe6, 0xa5, 0xd9], on_accent: None };
        let theme = least.theme().unwrap();
        assert_eq!([&theme.view, &theme.button, &theme.dim, &theme.on_accent], ["#171717", "#171717", "#a1a1a1", "#141414"]);
    }
}
