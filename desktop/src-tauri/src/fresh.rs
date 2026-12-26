//! The clean start. Orither 0.7.0 begins like a first installation: at its first start over what an older
//! version left, all that Orither keeps on this computer goes, once, and each phone is linked anew.
//!
//! What it may delete is in the lists below, and nothing else is: names inside Orither's own folders
//! ([`DATA`], [`SETTINGS`], [`SESSION`], [`PAGES`], [`CACHE`]), and the phone apps' entries in the programs
//! menu ([`menu`]), which are told by what is in them. A link is removed as a link, and what it leads to
//! stays. What stays on purpose:
//!
//! - all that a person saved or received, which is in their own folders, and `opened` in the cache: files
//!   of the phone that a program on this computer opened, and may have changed
//! - what was set up with a password (the camera's module, the rule for the touchpad, the firewall's)
//! - starting with the computer, and `autostart-set.json`, without which turning that off would not last
//! - `gstreamer-plugins` and `gstreamer-registry.bin` in the cache, which are about this program and not
//!   about who uses it, and are in use by now
//! - any name that is not in the lists
//!
//! Once only: [`MARK`] says that the data is of 0.7.0 or later, whatever its version, and is written last.
//! Before the first deletion [`NOTE`] says that a clean start is under way. So a start that ended in the
//! middle, by a crash or a power cut, is followed by one that begins it again, and nothing of Orither runs
//! on what was left in between. The note stays until a phone is linked, for the page to say why none is.

mod menu;
mod whatsapp;

use std::{
    fs::{self, File},
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, async_runtime};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

pub use whatsapp::Account;

use crate::features::whatsapp::native::helper::Way;

/// In the data folder: what is there is of 0.7.0 or later, and stays.
const MARK: &str = "data-form";
/// In the data folder: a clean start is under way, or was done and no phone is linked since.
const NOTE: &str = "starting-afresh.json";
/// What every version wrote at its first start, so this computer had Orither before.
const IDENTITY: &str = "identity.key";

/// In the data folder: who this computer is, its phones, and what it kept of them. Orither does not start
/// on any of it.
const DATA: [&str; 12] = [
    IDENTITY,
    "identity.tmp",
    "peers.json",
    "peers.tmp",
    "places.json",
    "places.tmp",
    "port",
    "port.tmp",
    "ai-log.json",
    // The icons of the phone's apps.
    "apps",
    // The account of Orither's own WhatsApp client, and its chats.
    ACCOUNT,
    SESSION,
];
const ACCOUNT: &str = "whatsapp-client";
/// WhatsApp Web's session: in the data folder, and on Windows in the local one.
const SESSION: &str = "whatsapp-web";

/// In the settings' folder, each a `.json` file. Nor on any of these.
const SETTINGS: [&str; 26] = [
    "ai-control",
    "ai-tools",
    "auto-update",
    "cable-phones",
    "calls-audio",
    "clipboard-enabled",
    "hardware-camera-size",
    "hardware-wanted",
    "helper-contact",
    "helper-explained",
    "input-restore-token",
    "monitor-restore-token",
    "nearby-phones",
    "notifications-enabled",
    "phone-marks",
    "phone-updates-told",
    "phone-updates-tried",
    "replaced-phones",
    "screens-allowed",
    "screens-restore-token",
    "selected-phone",
    "told-it-stays",
    "unlinked-after-pairing-fix",
    "unlinked-phones",
    "update-attempts",
    "whatsapp-client",
];

/// In the data folder, and on Windows in the local one: the logs, and what the window's page kept, by the
/// names that WebKit and WebView2 have for it. Should one resist, Orither starts all the same.
const PAGES: [&str; 15] = [
    "logs",
    "EBWebView",
    "CacheStorage",
    "WebKitCache",
    "applications",
    "databases",
    "deviceidhashsalts",
    "hsts-storage.sqlite",
    "hsts-storage.sqlite-shm",
    "hsts-storage.sqlite-wal",
    "itp",
    "localstorage",
    "mediakeys",
    "serviceworkers",
    "storage",
];

/// In the cache folder, and as little in the way.
const CACHE: [&str; 7] = ["clipboard", "media", "notifications", "phone-app", "updates", ACCOUNT, SESSION];

/// How long what another program still holds open may take to go: on Windows the web view of the Orither
/// before this one ends a moment after it.
const PATIENCE: Duration = Duration::from_secs(20);
const TRY_AGAIN: Duration = Duration::from_millis(200);

/// Orither's own folders on this computer, some of which are one and the same, and the programs menu.
struct Folders {
    data: PathBuf,
    local: PathBuf,
    settings: PathBuf,
    cache: PathBuf,
    menu: Option<PathBuf>,
}

impl Folders {
    fn of(app: &AppHandle) -> tauri::Result<Self> {
        let path = app.path();
        Ok(Self {
            data: path.app_data_dir()?,
            local: path.app_local_data_dir()?,
            settings: path.app_config_dir()?,
            cache: path.app_cache_dir()?,
            menu: crate::features::screen::entries(),
        })
    }

    /// All that goes, but the menu's entries, and whether Orither may start with it still there.
    fn goes(&self) -> Vec<(PathBuf, bool)> {
        let mut goes: Vec<_> = DATA.iter().map(|name| (self.data.join(name), false)).collect();
        goes.push((self.local.join(SESSION), false));
        goes.extend(SETTINGS.iter().map(|name| (self.settings.join(format!("{name}.json")), false)));
        goes.extend(PAGES.iter().map(|name| (self.local.join(name), true)));
        goes.extend(CACHE.iter().map(|name| (self.cache.join(name), true)));
        goes
    }
}

/// What the clean start has to say, on the page that links a phone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// What became of the account of Orither's own WhatsApp client, once that is known.
    account: Option<Account>,
}

/// What a start found, for the log, which itself begins anew.
#[derive(Debug, Default, PartialEq)]
pub struct Began {
    /// Orither starts afresh just now. The window opens and says so, also at login.
    pub afresh: bool,
    account: Option<Account>,
    /// What could not be removed, and does no harm.
    left: Vec<String>,
}

impl Began {
    pub fn log(&self) {
        if self.afresh {
            tracing::info!("this is the first start of 0.7.0 or later here: all that Orither kept before is gone (its WhatsApp account: {:?})", self.account);
        }
        for left in &self.left {
            tracing::warn!("still there after the clean start: {left}");
        }
    }
}

/// Begins afresh if an older version was here, before anything else of Orither reads or writes a file.
/// Only the one Orither that runs may do this. If it fails, nothing may start on what is left.
pub fn begin(app: &AppHandle) -> Result<Began> {
    let sign_out = |account: &Path| async_runtime::block_on(whatsapp::sign_out(account, Way::here()));
    // The camera is off on a new computer. A copy that a program films with goes another time.
    #[cfg(windows)]
    let camera = || crate::features::take_camera_away(app);
    #[cfg(not(windows))]
    let camera = || Ok(());
    afresh(&Folders::of(app)?, sign_out, camera, PATIENCE)
}

fn afresh(folders: &Folders, sign_out: impl FnOnce(&Path) -> Account, camera: impl FnOnce() -> Result<()>, patience: Duration) -> Result<Began> {
    let mark = folders.data.join(MARK);
    if is_there(&mark)? {
        return Ok(Began::default());
    }
    let note = folders.data.join(NOTE);
    if !is_there(&note)? && !is_there(&folders.data.join(IDENTITY))? {
        // A new computer.
        fs::create_dir_all(&folders.data)?;
        write(&mark, b"1\n")?;
        return Ok(Began::default());
    }
    let mut noted: Note = fs::read(&note).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    write(&note, &serde_json::to_vec(&noted)?)?;
    if noted.account.is_none() {
        // While its keys are still here. Known from now on, also to a start after this one.
        noted.account = Some(sign_out(&folders.data.join(ACCOUNT)));
        write(&note, &serde_json::to_vec(&noted)?)?;
    }
    let mut began = Began { afresh: true, account: noted.account, left: Vec::new() };
    let until = Instant::now() + patience;
    let menu = folders.menu.iter().flat_map(|menu| menu::entries(menu)).map(|entry| (entry, true));
    for (path, may_stay) in folders.goes().into_iter().chain(menu) {
        match remove(&path, until) {
            Ok(()) => {}
            Err(err) if may_stay => began.left.push(format!("{}: {err}", path.display())),
            Err(err) => return Err(err).with_context(|| format!("{} cannot be removed", path.display())),
        }
    }
    if let Some(menu) = &folders.menu {
        menu::tidy(menu);
    }
    if let Err(err) = camera() {
        began.left.push(format!("the camera: {err:#}"));
    }
    // What was removed is gone for good before the mark says so.
    for folder in [&folders.data, &folders.local, &folders.settings, &folders.cache] {
        settle(folder)?;
    }
    write(&mark, b"1\n")?;
    Ok(began)
}

/// Whether something is at `path`, if only a link that leads nowhere. Not knowing is no no.
fn is_there(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err).with_context(|| format!("{} cannot be read", path.display())),
    }
}

/// Removes what is at `path`, again and again until `until` while something holds it.
fn remove(path: &Path, until: Instant) -> io::Result<()> {
    loop {
        match remove_now(path) {
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
            Err(_) if Instant::now() < until => thread::sleep(TRY_AGAIN),
            done => return done,
        }
    }
}

/// A folder goes with all that is in it, and a link by itself: `remove_dir_all` does not follow those in a
/// folder either.
fn remove_now(path: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(path)?.file_type();
    if kind.is_symlink() {
        // Windows has links that count as folders.
        fs::remove_file(path).or_else(|err| fs::remove_dir(path).map_err(|_| err))
    } else if kind.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Writes a file that is there whole or not at all, also after a power cut.
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let write = || {
        let part = path.with_extension("part");
        let mut file = File::create(&part)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&part, path)?;
        path.parent().map_or(Ok(()), settle)
    };
    write().with_context(|| format!("{} cannot be written", path.display()))
}

/// Has the disk keep which files are in `folder`. Windows has no such call, and keeps their order itself.
fn settle(folder: &Path) -> io::Result<()> {
    #[cfg(unix)]
    match File::open(folder) {
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        folder => folder?.sync_all()?,
    }
    let _ = folder;
    Ok(())
}

/// Says that Orither cannot start, and ends it.
pub fn give_up(app: &AppHandle, err: &anyhow::Error) {
    tracing::error!("no clean start: {err:#}");
    let app = app.clone();
    app.clone()
        .dialog()
        .message(format!("This version starts afresh, and something the last one left is in the way:\n\n{err:#}.\n\nRestart the computer, then open Orither again."))
        .title("Orither cannot start yet")
        .kind(MessageDialogKind::Error)
        .show(move |_| app.exit(1));
}

/// A phone is linked, so nobody wonders any more where they went.
pub fn done(app: &AppHandle) {
    if let Ok(data) = app.path().app_data_dir()
        && let Err(err) = fs::remove_file(data.join(NOTE))
        && err.kind() != ErrorKind::NotFound
    {
        tracing::warn!("the clean start's note stays: {err}");
    }
}

/// Why no phone is linked, if an older Orither was here and none is since.
#[tauri::command]
pub fn started_afresh(app: AppHandle) -> Option<Note> {
    serde_json::from_slice(&fs::read(app.path().app_data_dir().ok()?.join(NOTE)).ok()?).ok()
}

#[cfg(test)]
mod tests;
