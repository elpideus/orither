//! The phone's camera in the list that programs look for cameras in (`orither-camera`), for this
//! person only. The keys, all under `HKEY_CURRENT_USER\Software\Classes\CLSID`:
//!
//! - `{class}`, and in it `InprocServer32` with the DLL's path and `ThreadingModel`
//! - `{860BB310-5D01-11D0-BD3B-00A0C911CE86}\Instance\{class}`, DirectShow's list of cameras, with
//!   the name programs show (`FriendlyName`) and the class (`CLSID`)
//!
//! Programs that film hold the DLL, so an update could not replace it where the installer puts it.
//! They load a copy instead, named after its contents, and copies nobody holds any more go.

use std::{
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use tauri::{AppHandle, Manager};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

/// What programs call the camera.
pub const NAME: &str = "Orither Camera";
const CLASSES: &str = r"Software\Classes\CLSID";
/// DirectShow's cameras.
const CAMERAS: &str = "{860BB310-5D01-11D0-BD3B-00A0C911CE86}";

fn class() -> String {
    let [a, b, c, d, e] = [96, 80, 64, 48, 0].map(|at| orither_camera::CLASS >> at);
    format!("{{{a:08X}-{:04X}-{:04X}-{:04X}-{:012X}}}", b & 0xffff, c & 0xffff, d & 0xffff, e & 0xffff_ffff_ffff)
}

/// The DLL as the installer puts it, beside Orither.
fn installed() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("orither_camera.dll"))
}

/// Whether this Orither came with its camera.
pub fn available() -> bool {
    installed().is_ok_and(|dll| dll.is_file())
}

fn copies(app: &AppHandle) -> Result<PathBuf> {
    Ok(app.path().app_local_data_dir()?.join("camera"))
}

/// Puts the camera in the list, or repairs it there.
pub fn add(app: &AppHandle) -> Result<()> {
    let dll = copy(&installed()?, &copies(app)?).context("copying the camera")?;
    let (classes, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(CLASSES)?;
    write(&classes, &dll).context("adding the camera for this person")
}

/// Takes it out. A program that films goes on until it stops.
pub fn remove(app: &AppHandle) -> Result<()> {
    match RegKey::predef(HKEY_CURRENT_USER).open_subkey(CLASSES) {
        Ok(classes) => erase(&classes)?,
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    tidy(&copies(app)?, None);
    Ok(())
}

fn write(classes: &RegKey, dll: &Path) -> Result<()> {
    let class = class();
    // The list last, so that whoever finds the camera there finds the rest too.
    let (server, _) = classes.create_subkey(format!(r"{class}\InprocServer32"))?;
    server.set_value("", &dll.as_os_str())?;
    server.set_value("ThreadingModel", &"Both")?;
    let (listed, _) = classes.create_subkey(format!(r"{CAMERAS}\Instance\{class}"))?;
    listed.set_value("FriendlyName", &NAME)?;
    listed.set_value("CLSID", &class)?;
    Ok(())
}

fn erase(classes: &RegKey) -> io::Result<()> {
    let class = class();
    for key in [format!(r"{CAMERAS}\Instance\{class}"), class] {
        match classes.delete_subkey_all(&key) {
            Err(err) if err.kind() != ErrorKind::NotFound => return Err(err),
            _ => {}
        }
    }
    Ok(())
}

/// Copies the DLL to `folder` under a name of its contents, unless it is there, and removes others.
fn copy(from: &Path, folder: &Path) -> io::Result<PathBuf> {
    let dll = fs::read(from)?;
    let name = format!("orither-camera-{}.dll", &blake3::hash(&dll).to_hex()[..16]);
    let to = folder.join(&name);
    if !fs::read(&to).is_ok_and(|there| there == dll) {
        fs::create_dir_all(folder)?;
        let part = to.with_extension("part");
        fs::write(&part, &dll)?;
        fs::rename(&part, &to)?;
    }
    tidy(folder, Some(&name));
    Ok(to)
}

/// Removes what is in `folder` but `keep`. What a program still holds goes another time.
fn tidy(folder: &Path, keep: Option<&str>) {
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        if keep.is_none_or(|keep| file.file_name() != keep) {
            let _ = fs::remove_file(file.path());
        }
    }
    let _ = fs::remove_dir(folder);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_class_is_written_as_windows_writes_it() {
        assert_eq!(class(), "{8A89E45E-5287-4C34-853E-5E7C837609B2}");
    }

    #[test]
    fn uninstalling_removes_the_same_keys() {
        let hooks = include_str!("../../../windows/hooks.nsh");
        for key in [format!(r"{CLASSES}\{CAMERAS}\Instance\{}", class()), format!(r"{CLASSES}\{}", class())] {
            assert!(hooks.contains(&format!("DeleteRegKey HKCU \"{key}\"")), "{key}");
        }
    }

    #[test]
    fn the_camera_comes_and_goes_without_a_trace() {
        // Not where programs look.
        let place = format!(r"Software\Orither tests\{}", std::process::id());
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let (classes, _) = user.create_subkey(&place).unwrap();
        erase(&classes).unwrap();
        for dll in [r"C:\one.dll", r"C:\two.dll"] {
            write(&classes, Path::new(dll)).unwrap();
            let server = classes.open_subkey(format!(r"{}\InprocServer32", class())).unwrap();
            assert_eq!(server.get_value::<String, _>("").unwrap(), dll);
            assert_eq!(server.get_value::<String, _>("ThreadingModel").unwrap(), "Both");
        }
        let cameras = classes.open_subkey(format!(r"{CAMERAS}\Instance")).unwrap();
        assert_eq!(cameras.enum_keys().map(Result::unwrap).collect::<Vec<_>>(), [class()]);
        assert_eq!(cameras.open_subkey(class()).unwrap().get_value::<String, _>("FriendlyName").unwrap(), NAME);
        erase(&classes).unwrap();
        assert_eq!(cameras.enum_keys().count(), 0);
        assert!(classes.open_subkey(class()).is_err());
        user.delete_subkey_all(place).unwrap();
    }

    #[test]
    fn programs_that_film_keep_the_dll_they_have() {
        let folder = std::env::temp_dir().join(format!("orither-camera-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (from, copies) = (folder.join("orither_camera.dll"), folder.join("copies"));
        fs::write(&from, "one").unwrap();
        let one = copy(&from, &copies).unwrap();
        assert_eq!(copy(&from, &copies).unwrap(), one);
        // A file that somebody changed is put right.
        fs::write(&one, "other").unwrap();
        assert_eq!(fs::read(copy(&from, &copies).unwrap()).unwrap(), b"one");
        fs::write(&from, "two").unwrap();
        let two = copy(&from, &copies).unwrap();
        assert!(one != two && two.is_file() && !one.exists());
        tidy(&copies, None);
        assert!(!copies.exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
