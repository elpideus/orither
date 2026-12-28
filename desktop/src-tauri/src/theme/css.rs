//! The colors GTK style sheets name: those in a person's own `gtk.css`, which is where matugen,
//! Gradience and the like write them, and those of the theme in use.

use std::{collections::HashMap, path::PathBuf};

use gtk::{gdk::RGBA, gio, glib};

use super::{
    Rgb, mix,
    system::{Desktop, Files, Found},
};

/// GTK's own themes, which are what nobody has chosen. The desktop's light or dark says more.
const GTKS_OWN: [&str; 4] = ["", "Adwaita", "Adwaita-dark", "Default"];
/// How deep a color may be made from others, and a sheet import others.
const DEPTH: u8 = 12;

/// The colors the person set for all of GTK's apps.
pub fn own(files: &mut Files) -> Option<Found> {
    let config = files.config.first()?.clone();
    ["gtk-4.0", "gtk-3.0"].iter().find_map(|version| {
        let mut sheet = Sheet::default();
        sheet.take_in(&At::Disk(config.join(version).join("gtk.css")), files, DEPTH);
        sheet.found()
    })
}

/// The colors of the GTK theme in use. The theme itself is read, not asked of GTK, because the
/// AppImage runs Orither's own GTK with another one.
pub fn theme_in_use(desktop: &Desktop, files: &mut Files) -> Option<Found> {
    let name = desktop.gtk_theme.as_str();
    if GTKS_OWN.contains(&name) || name.contains('/') {
        return None;
    }
    let sheets: &[&str] = if desktop.gtk_dark { &["gtk-dark.css", "gtk.css"] } else { &["gtk.css"] };
    for folder in files.themes() {
        for version in ["gtk-3.20", "gtk-3.0", "gtk-4.0"] {
            for file in sheets {
                let mut sheet = Sheet::default();
                sheet.take_in(&At::Disk(folder.join(name).join(version).join(file)), files, DEPTH);
                if let Some(found) = sheet.found() {
                    return Some(found);
                }
            }
        }
    }
    // GTK carries its high-contrast themes in itself.
    let mut sheet = Sheet::default();
    sheet.take_in(&At::Resource(format!("/org/gtk/libgtk/theme/{name}/gtk.css")), files, DEPTH);
    sheet.found()
}

/// Where a sheet is: on disk, or packed into a theme's `gtk.gresource`.
enum At {
    Disk(PathBuf),
    Resource(String),
}

impl At {
    /// The sheet that this one imports as `name`.
    fn beside(&self, name: &str) -> Self {
        if let Some(path) = name.strip_prefix("resource://") {
            return Self::Resource(path.into());
        }
        match self {
            Self::Disk(sheet) => Self::Disk(sheet.parent().unwrap_or(sheet).join(name.strip_prefix("file://").unwrap_or(name))),
            Self::Resource(sheet) => Self::Resource(format!("{}/{name}", sheet.rsplit_once('/').map_or("", |(folder, _)| folder))),
        }
    }
}

/// The colors a sheet names, as they are written. GTK's `window_bg_color` and libadwaita's newer
/// `--window-bg-color` are the same one.
#[derive(Default)]
struct Sheet {
    colors: HashMap<String, String>,
    packed: Option<gio::Resource>,
}

impl Sheet {
    fn take_in(&mut self, at: &At, files: &mut Files, depth: u8) {
        let text = match at {
            At::Disk(path) => {
                let text = files.read(path);
                if text.is_some() && self.packed.is_none() {
                    self.packed = path.parent().map(|folder| folder.join("gtk.gresource")).filter(|packed| packed.exists()).and_then(|packed| gio::Resource::load(packed).ok());
                }
                text
            }
            At::Resource(path) => self.unpack(path),
        };
        let Some(text) = text.filter(|_| depth > 0) else { return };
        for statement in statements(&text) {
            if let Some(import) = statement.strip_prefix("@import") {
                if let Some(name) = imported(import) {
                    self.take_in(&at.beside(name), files, depth - 1);
                }
            } else if let Some((name, value)) = statement.strip_prefix("@define-color").and_then(|color| color.trim().split_once(char::is_whitespace)) {
                self.colors.insert(plain(name), value.trim().into());
            } else if let Some((name, value)) = statement.strip_prefix("--").and_then(|color| color.split_once(':')) {
                self.colors.insert(plain(name.trim()), value.trim().into());
            }
        }
    }

    fn unpack(&self, path: &str) -> Option<String> {
        let none = gio::ResourceLookupFlags::NONE;
        let ours = self.packed.as_ref().and_then(|packed| packed.lookup_data(path, none).ok());
        let bytes: glib::Bytes = ours.or_else(|| gio::resources_lookup_data(path, none).ok())?;
        String::from_utf8(bytes.to_vec()).ok()
    }

    fn found(&self) -> Option<Found> {
        let on = |under: Rgb, name| Some(over(self.named(name, DEPTH)?, under));
        // What would be seen through a window is not known, so it counts as solid.
        let window = |name| self.named(name, DEPTH).map(|[red, green, blue, _]| over([red, green, blue, 1.0], [0; 3]));
        let libadwaitas = || {
            let window = window("window_bg_color")?;
            let accent = on(window, "accent_bg_color").or_else(|| on(window, "accent_color"))?;
            Some(Found {
                window,
                view: on(window, "view_bg_color"),
                card: on(window, "card_bg_color"),
                button: on(window, "popover_bg_color"),
                text: on(window, "window_fg_color")?,
                dim: None,
                accent,
                on_accent: on(accent, "accent_fg_color"),
            })
        };
        let gtk3s = || {
            let window = window("theme_bg_color")?;
            let accent = on(window, "theme_selected_bg_color")?;
            Some(Found {
                window,
                view: on(window, "theme_base_color"),
                card: None,
                button: None,
                text: on(window, "theme_fg_color")?,
                dim: None,
                accent,
                on_accent: on(accent, "theme_selected_fg_color"),
            })
        };
        libadwaitas().or_else(gtk3s)
    }

    fn named(&self, name: &str, depth: u8) -> Option<[f64; 4]> {
        self.color(self.colors.get(&plain(name))?, depth.checked_sub(1)?)
    }

    /// A color as GTK writes them: by name, as a color of its own, or made from others.
    fn color(&self, value: &str, depth: u8) -> Option<[f64; 4]> {
        let value = value.trim();
        if let Some(name) = value.strip_prefix('@') {
            return self.named(name, depth);
        }
        if let Some((function, inside)) = value.strip_suffix(')').and_then(|value| value.split_once('(')) {
            let parts = arguments(inside);
            let part = |at: usize| self.color(parts.get(at)?, depth.checked_sub(1)?);
            let number = |at: usize| parts.get(at)?.trim().parse::<f64>().ok();
            match function.trim().to_ascii_lowercase().as_str() {
                "rgb" | "rgba" => return parts_of(inside),
                "var" => return self.named(parts.first()?.trim(), depth).or_else(|| part(1)),
                "shade" => return Some(shade(part(0)?, number(1)?)),
                "lighter" => return Some(shade(part(0)?, 1.3)),
                "darker" => return Some(shade(part(0)?, 0.7)),
                "alpha" => return part(0).and_then(|[red, green, blue, alpha]| Some([red, green, blue, (alpha * number(1)?).clamp(0.0, 1.0)])),
                "mix" => {
                    let (from, to, share) = (part(0)?, part(1)?, number(2)?);
                    return Some(std::array::from_fn(|at| (from[at] + (to[at] - from[at]) * share).clamp(0.0, 1.0)));
                }
                _ => {}
            }
        }
        RGBA::parse(value).ok().map(|color| [color.red(), color.green(), color.blue(), color.alpha()])
    }
}

/// What a sheet states outside of rules and in `:root`, one after another. Rules for the parts of
/// a window, and what only holds for some screens, are left out.
fn statements(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut now = String::new();
    // For each open block, whether what it states holds everywhere.
    let mut blocks: Vec<bool> = Vec::new();
    let mut rest = text;
    while let Some(letter) = rest.chars().next() {
        if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.split_once("*/").map_or("", |(_, after)| after);
            continue;
        }
        if let '"' | '\'' = letter {
            let end = rest[1..].find(letter).map_or(rest.len(), |end| end + 2);
            now.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        rest = &rest[letter.len_utf8()..];
        match letter {
            '{' => {
                blocks.push(blocks.iter().all(|holds| *holds) && now.trim() == ":root");
                now.clear();
            }
            ';' | '}' => {
                if blocks.iter().all(|holds| *holds) && !now.trim().is_empty() {
                    found.push(now.trim().to_owned());
                }
                now.clear();
                if letter == '}' {
                    blocks.pop();
                }
            }
            letter => now.push(letter),
        }
    }
    found
}

/// The file in `url("colors.css")` or `"colors.css"`.
fn imported(import: &str) -> Option<&str> {
    let import = import.trim();
    let name = import.strip_prefix("url(").and_then(|url| url.split_once(')')).map_or(import, |(name, _)| name).trim();
    match name.chars().next()? {
        quote @ ('"' | '\'') => Some(name[1..].split_once(quote)?.0),
        _ => Some(name),
    }
}

/// A color's name, however it is written.
fn plain(name: &str) -> String {
    name.trim_start_matches('-').replace('-', "_")
}

/// What stands between a function's outermost commas.
fn arguments(inside: &str) -> Vec<&str> {
    let mut depth = 0;
    inside
        .split(|letter| {
            match letter {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            letter == ',' && depth == 0
        })
        .collect()
}

/// The inside of `rgba(0, 0, 6, 0.8)` and of the newer `rgb(0 0 6 / 80%)`.
fn parts_of(inside: &str) -> Option<[f64; 4]> {
    let part = |text: &str, whole: f64| match text.strip_suffix('%') {
        Some(percent) => percent.parse::<f64>().ok().map(|percent| percent / 100.0),
        None => text.parse::<f64>().ok().map(|part| part / whole),
    };
    let parts: Vec<&str> = inside.split([',', '/', ' ']).filter(|part| !part.is_empty()).collect();
    let (color, alpha) = parts.split_at_checked(3)?;
    let alpha = alpha.first().map_or(Some(1.0), |alpha| part(alpha, 1.0))?;
    Some([part(color[0], 255.0)?, part(color[1], 255.0)?, part(color[2], 255.0)?, alpha.clamp(0.0, 1.0)])
}

/// The color as it looks on another.
fn over([red, green, blue, alpha]: [f64; 4], under: Rgb) -> Rgb {
    mix(under, [red, green, blue].map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8), alpha)
}

/// GTK's `shade()`: the color's lightness and saturation, both times `factor`.
fn shade([red, green, blue, alpha]: [f64; 4], factor: f64) -> [f64; 4] {
    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let (lightness, spread) = (f64::midpoint(most, least), most - least);
    if spread == 0.0 {
        let grey = (lightness * factor).clamp(0.0, 1.0);
        return [grey, grey, grey, alpha];
    }
    let saturation = spread / (1.0 - (2.0 * lightness - 1.0).abs());
    let (lighter, fuller) = ((lightness * factor).clamp(0.0, 1.0), (saturation * factor).clamp(0.0, 1.0));
    let spread_now = fuller * (1.0 - (2.0 * lighter - 1.0).abs());
    let [red, green, blue] = [red, green, blue].map(|part| lighter + (part - lightness) / spread * spread_now);
    [red, green, blue, alpha]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(css: &str, name: &str) -> Option<[u8; 4]> {
        let colors = statements(css).iter().filter_map(|line| line.strip_prefix("@define-color")?.trim().split_once(' ').map(|(name, value)| (plain(name), value.into()))).collect();
        Sheet { colors, packed: None }.named(name, DEPTH).map(|color| color.map(|part| (part * 255.0).round() as u8))
    }

    #[test]
    fn makes_colors_as_gtk_does() {
        let css = "@define-color base #808080; @define-color red rgb(100%, 0%, 0%);
            @define-color lit shade(@base, 1.5); @define-color dim alpha(@red, 0.5); @define-color half mix(@red, white, 0.5);
            @define-color deep shade(mix(@red, rgba(255, 255, 255, 1), 0.5), 0.9); @define-color new RGB(0 0 6 / 80%);";
        assert_eq!(color(css, "lit"), Some([192, 192, 192, 255]));
        assert_eq!(color(css, "dim"), Some([255, 0, 0, 128]));
        assert_eq!(color(css, "half"), Some([255, 128, 128, 255]));
        assert_eq!(color(css, "deep"), Some([247, 98, 98, 255]));
        assert_eq!(color(css, "new"), Some([0, 0, 6, 204]));
    }

    #[test]
    fn a_color_that_is_made_from_itself_is_none() {
        assert_eq!(color("@define-color one @two; @define-color two shade(@one, 1.1);", "one"), None);
        assert_eq!(color("@define-color one oops(1);", "one"), None);
        assert_eq!(color("@define-color one", "one"), None);
    }

    #[test]
    fn only_what_holds_everywhere_is_taken() {
        let css = "/* a; b */ @import url(\"a;b.css\"); button { --x: 1; color: red } :root { --y: 2 } @media print { :root { --z: 3; } } @define-color c red;";
        assert_eq!(statements(css), ["@import url(\"a;b.css\")", "--y: 2", "@define-color c red"]);
        assert_eq!(statements("a { b: \"never closed"), [""; 0]);
        assert_eq!([" url('a.css')", " \"a.css\"", " url(a.css)"].map(imported), [Some("a.css"); 3]);
    }
}
