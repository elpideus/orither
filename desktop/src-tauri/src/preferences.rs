//! Small choices that belong to this computer, each kept in a file of its own.

use std::{collections::HashMap, fs, path::PathBuf};

use orither_link::PeerId;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use tauri::{AppHandle, Manager};

fn path(app: &AppHandle, name: &str) -> Option<PathBuf> {
    Some(app.path().app_config_dir().ok()?.join(format!("{name}.json")))
}

pub fn read<T: DeserializeOwned>(app: &AppHandle, name: &str) -> Option<T> {
    serde_json::from_slice(&fs::read(path(app, name)?).ok()?).ok()
}

pub fn write(app: &AppHandle, name: &str, value: &impl Serialize) {
    let saved = path(app, name).and_then(|path| {
        fs::create_dir_all(path.parent()?).ok()?;
        fs::write(path, serde_json::to_vec(value).ok()?).ok()
    });
    if saved.is_none() {
        tracing::warn!("could not remember {name}");
    }
}

/// Gives what is kept for a phone under its `old` id to its `new` one, which keeps what it has of its
/// own already. Returns whether anything changed.
pub fn hand_over<T>(kept: &mut HashMap<String, T>, old: &PeerId, new: &PeerId) -> bool {
    let Some(value) = kept.remove(&old.to_string()) else { return false };
    kept.entry(new.to_string()).or_insert(value);
    true
}

/// The same for what is kept under `name`, by phone.
pub fn hand_over_file(app: &AppHandle, name: &str, old: &PeerId, new: &PeerId) {
    let mut kept: HashMap<String, Value> = read(app, name).unwrap_or_default();
    if hand_over(&mut kept, old, new) {
        write(app, name, &kept);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_kept_for_a_phone_goes_to_its_new_id() {
        let [old, new, other] = [
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
            "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025",
        ]
        .map(|id| id.parse::<PeerId>().unwrap());
        let mut kept = HashMap::from([(old.to_string(), 1), (other.to_string(), 2)]);
        assert!(hand_over(&mut kept, &old, &new));
        assert_eq!(kept, HashMap::from([(new.to_string(), 1), (other.to_string(), 2)]));
        assert!(!hand_over(&mut kept, &old, &new));
        // What the person chose since stays.
        kept.insert(old.to_string(), 3);
        assert!(hand_over(&mut kept, &old, &new));
        assert_eq!(kept, HashMap::from([(new.to_string(), 1), (other.to_string(), 2)]));
    }
}
