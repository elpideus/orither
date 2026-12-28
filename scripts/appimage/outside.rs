//! Two programs of Orither's AppImage in one: `AppRun`, which the image starts with, and the image's
//! `xdg-open`, which Orither opens links and files with. scripts/appimage.mjs puts them in.
//!
//! Orither runs with the image's libraries (`LD_LIBRARY_PATH`), and hands them to what it starts.
//! Programs of a newer system do not run on them: bash ends at once on the older readline, and on
//! Ubuntu 26.04 even `env` does on the older libsystemd. So these two must come before any of the
//! system's programs, and be linked statically: nobody's libraries reach them.

use std::{
    env,
    ffi::{OsStr, OsString},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    path::Path,
    process::{Command, exit},
};

/// What the image's launcher adds itself to, and what it points at itself.
const LISTS: [&str; 20] = [
    "PATH",
    "LD_LIBRARY_PATH",
    "XDG_DATA_DIRS",
    "PYTHONHOME",
    "PYTHONPATH",
    "PERLLIB",
    "QT_PLUGIN_PATH",
    "GSETTINGS_SCHEMA_DIR",
    "GI_TYPELIB_PATH",
    "GIO_MODULE_DIR",
    "GTK_DATA_PREFIX",
    "GTK_EXE_PREFIX",
    "GTK_PATH",
    "GTK_IM_MODULE_FILE",
    "GDK_PIXBUF_MODULE_FILE",
    "GST_PLUGIN_PATH",
    "GST_PLUGIN_PATH_1_0",
    "GST_PLUGIN_SYSTEM_PATH",
    "GST_PLUGIN_SCANNER_1_0",
    "GST_PTP_HELPER_1_0",
];

/// What the launcher, the image's runtime and Orither set for Orither alone.
const SETTINGS: [&str; 10] = [
    "APPDIR",
    "APPIMAGE",
    "ARGV0",
    "OWD",
    "GTK_THEME",
    "PYTHONDONTWRITEBYTECODE",
    "GST_REGISTRY_REUSE_PLUGIN_SCANNER",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "GST_REGISTRY_1_0",
    "WEBKIT_GST_DISABLE_GL_SINK",
];

fn main() {
    let Ok(own) = env::current_exe() else { fail("no /proc") };
    let (Some(folder), Some(name)) = (own.parent(), own.file_name()) else { fail("no name") };
    if name == "xdg-open" { open(folder) } else { start(folder) }
}

/// Starts Orither through the launcher's script, which bash runs with the system's libraries. A
/// version that updated itself hands over its own image's libraries, which are of no use any more.
/// Someone's own, such as a driver's, wait under another name until the script has done its part.
fn start(image: &Path) -> ! {
    let mut script = Command::new(image.join("AppRun.sh"));
    script.args(env::args_os().skip(1)).env_remove("LD_LIBRARY_PATH").env_remove("ORITHER_LIBRARIES");
    if let Some(theirs) = kept("LD_LIBRARY_PATH", |folder| !of_an_image(folder)) {
        script.env("ORITHER_LIBRARIES", theirs);
    }
    fail(&format!("starting Orither: {}", script.exec()))
}

/// Hands a link or a file to the computer's own xdg-open, with nothing of the image's.
fn open(bin: &Path) -> ! {
    let image = bin.parent().and_then(Path::parent).unwrap_or(bin);
    let named = env::var_os("APPDIR").filter(|folder| !folder.is_empty());
    let outside = |entry: &Path| !of_an_image(entry) && !entry.starts_with(image) && !named.as_ref().is_some_and(|named| entry.starts_with(named));
    let path = kept("PATH", outside).unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into());
    let Some(program) = env::split_paths(&path).map(|folder| folder.join("xdg-open")).find(|file| file.is_file()) else {
        // As a shell says it. Orither then tries the desktop's other ways.
        eprintln!("xdg-open: not found");
        exit(127)
    };
    let mut command = Command::new(program);
    // Orither runs in the image's folder, which a browser started here would keep in use for as long
    // as it is open. What Orither opens has its whole path.
    command.args(env::args_os().skip(1)).current_dir("/");
    for name in LISTS {
        match kept(name, outside) {
            // Where nothing was set, the launcher puts this, and the usual places are two.
            Some(value) if name == "XDG_DATA_DIRS" && value == "/usr/share" => command.env_remove(name),
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    for name in SETTINGS {
        command.env_remove(name);
    }
    fail(&format!("xdg-open: {}", command.exec()))
}

/// The entries of a list in the environment that `wanted` takes, if any.
fn kept(name: &str, wanted: impl Fn(&Path) -> bool) -> Option<OsString> {
    let value = env::var_os(name)?;
    let entries = value.as_bytes().split(|byte| *byte == b':');
    let entries: Vec<&[u8]> = entries.filter(|entry| !entry.is_empty() && wanted(Path::new(OsStr::from_bytes(entry)))).collect();
    (!entries.is_empty()).then(|| OsString::from_vec(entries.join(&b':')))
}

/// Whether a folder is in an AppImage, mounted or unpacked: this one, or one it was started from.
fn of_an_image(folder: &Path) -> bool {
    folder.iter().any(|part| part.as_bytes().starts_with(b".mount_") || part.as_bytes().starts_with(b"appimage_extracted_"))
}

fn fail(why: &str) -> ! {
    eprintln!("{why}");
    exit(127)
}
