//! KDE's color schemes: the `kdeglobals` files, the scheme they name, and a scheme that qt6ct uses.

use std::{collections::HashMap, path::Path};

use super::{
    Rgb,
    system::{Desktop, Files, Found},
};

/// What Plasma uses while nobody has chosen a scheme.
const DEFAULT: &str = "BreezeLight";

pub fn read(desktop: &Desktop, files: &mut Files) -> Option<Found> {
    if desktop.kde {
        // The person's own file wins over the system's, and both over the scheme they name.
        let mut settings = Ini::default();
        for folder in files.config.clone().iter().rev() {
            settings.add(&files.read(&folder.join("kdeglobals")).unwrap_or_default());
        }
        let name = settings.get("General", "ColorScheme").unwrap_or(DEFAULT);
        let scheme = Path::new("color-schemes").join(format!("{name}.colors"));
        let mut all = Ini::default();
        if let Some(text) = files.data.clone().iter().find_map(|folder| files.read(&folder.join(&scheme))) {
            all.add(&text);
        }
        all.0.extend(settings.0);
        return found(&all);
    }
    let tool = desktop.qt_tool.as_deref()?;
    let settings = Ini::of(&files.read(&files.config.first()?.join(tool).join(format!("{tool}.conf")))?);
    let scheme = settings.get("Appearance", "color_scheme_path")?;
    found(&Ini::of(&files.read(Path::new(scheme))?))
}

fn found(scheme: &Ini) -> Option<Found> {
    let color = |section, key| rgb(scheme.get(section, key)?);
    Some(Found {
        window: color("Colors:Window", "BackgroundNormal")?,
        view: color("Colors:View", "BackgroundNormal"),
        card: color("Colors:View", "BackgroundAlternate"),
        button: color("Colors:Button", "BackgroundNormal"),
        text: color("Colors:Window", "ForegroundNormal")?,
        dim: color("Colors:Window", "ForegroundInactive"),
        accent: color("General", "AccentColor").or_else(|| color("Colors:Selection", "BackgroundNormal"))?,
        on_accent: color("Colors:Selection", "ForegroundNormal"),
    })
}

/// "230,165,217", with how opaque it is after it or not, or "#e6a5d9".
fn rgb(value: &str) -> Option<Rgb> {
    if let Some(hex) = value.strip_prefix('#') {
        let [_, red, green, blue] = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6)?.to_be_bytes();
        return Some([red, green, blue]);
    }
    let parts: Vec<u8> = value.split(',').map(|part| part.trim().parse()).collect::<Result<_, _>>().ok()?;
    let ([red, green, blue] | [red, green, blue, _]) = parts[..] else { return None };
    Some([red, green, blue])
}

/// Settings by section and key.
#[derive(Default)]
struct Ini(HashMap<(String, String), String>);

impl Ini {
    fn of(text: &str) -> Self {
        let mut ini = Self::default();
        ini.add(text);
        ini
    }

    /// Takes in another file, whose settings win.
    fn add(&mut self, text: &str) {
        let mut section = "";
        for line in text.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
                section = name;
            } else if let Some((key, value)) = line.split_once('=') {
                // "Key[$i]" is a setting that a person cannot change.
                let key = key.split_once("[$").map_or(key, |(key, _)| key);
                self.0.insert((section.into(), key.trim().into()), value.trim().into());
            }
        }
    }

    fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.0.get(&(section.into(), key.into())).map(String::as_str).filter(|value| !value.is_empty())
    }
}
