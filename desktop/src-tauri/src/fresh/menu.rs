//! The entries that Orither wrote into the programs menu for the phone's apps: a `.desktop` file each on
//! Linux, a shortcut in a folder of its own on Windows. A person may have put others beside them, so one
//! counts as Orither's only if it is named and says so as every version wrote it.

use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use crate::features::screen::{ENTRY_SAYS, OPEN_APP};

/// Those in the folder `menu`. A link is none.
pub fn entries(menu: &Path) -> Vec<PathBuf> {
    let files = fs::read_dir(menu).into_iter().flatten().flatten();
    let files = files.filter(|file| file.file_type().is_ok_and(|kind| kind.is_file())).map(|file| file.path());
    files.filter(|file| ours(file)).collect()
}

fn ours(file: &Path) -> bool {
    let named = |kind: &str| file.extension() == Some(OsStr::new(kind));
    let name = file.file_stem().and_then(OsStr::to_str).unwrap_or_default();
    match name.strip_prefix("orither-") {
        Some(package) if named("desktop") => fs::read_to_string(file).is_ok_and(|entry| opens(&entry, package)),
        _ if named("lnk") => fs::read(file).is_ok_and(|shortcut| says(&shortcut, ENTRY_SAYS) && says(&shortcut, OPEN_APP)),
        _ => false,
    }
}

/// Whether a `.desktop` file is Orither's, for this app of the phone.
fn opens(entry: &str, package: &str) -> bool {
    let comment = format!("Comment={ENTRY_SAYS}");
    let program = format!(" {OPEN_APP} {package}");
    entry.lines().any(|line| line == comment) && entry.lines().any(|line| line.starts_with("Exec=") && line.ends_with(&program))
}

/// Whether a shortcut has these words, which Windows writes in UTF-16.
fn says(shortcut: &[u8], words: &str) -> bool {
    let words: Vec<u8> = words.encode_utf16().flat_map(u16::to_le_bytes).collect();
    shortcut.windows(words.len()).any(|part| part == words)
}

/// Removes the folder that was the entries' own, if nothing else is in it.
pub fn tidy(menu: &Path) {
    if cfg!(windows) {
        let _ = fs::remove_dir(menu);
    }
}
