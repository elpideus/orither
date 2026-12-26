//! Moves files between the phone and this computer, and shows the UI how far
//! along they are. Other features send their files through here too.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use orither_link::Session;
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, async_runtime};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult};
use tauri_plugin_opener::OpenerExt;
use tokio::{
    fs::{self, File},
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::watch,
    time::timeout,
};

use super::{Feature, Phone, kept};

const REPORT_EVERY: Duration = Duration::from_millis(100);
const CHUNK: usize = 64 * 1024;
/// How long the phone has to say what became of a file that was cut short.
const LAST_WORD: Duration = Duration::from_secs(2);
/// The longest name a file from the phone keeps, in bytes, which leaves room for a number and
/// for the name of the part that is still arriving.
const LONGEST_NAME: usize = 200;
/// Opening one of these runs it, or changes the computer: programs, scripts and installers.
const PROGRAMS: [&str; 45] = [
    "appimage", "appinstaller", "application", "appref-ms", "appx", "appxbundle", "bat", "bin", "chm", "cmd", "com", "cpl",
    "deb", "desktop", "exe", "flatpakref", "flatpakrepo", "gadget", "hta", "inf", "jar", "js", "jse", "lnk", "msc", "msi",
    "msix", "msixbundle", "msp", "pif", "ps1", "py", "pyw", "reg", "rpm", "run", "scf", "scr", "sh", "snap", "url", "vbe",
    "vbs", "wsf", "wsh",
];
/// Where in the cache the files are that other programs opened.
const OPENED: &str = "opened";
/// The buttons of the question about a program.
const SHOW: &str = "Show in folder";
const OPEN: &str = "Open it";

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A file on the phone, as any feature reads one.
#[derive(Deserialize)]
pub struct Source {
    pub feature: String,
    pub method: String,
    pub body: Value,
    pub name: String,
    pub size: Option<u64>,
}

/// Files from the phone, and where on this computer they go: in Downloads, if the person did not say.
#[derive(Deserialize)]
struct Save {
    files: Vec<Source>,
    folder: Option<PathBuf>,
}

/// Files and folders of this computer, and the folder on the phone they go to.
#[derive(Deserialize)]
struct Upload {
    files: Vec<PathBuf>,
    folder: String,
}

/// One of the things that are sent.
struct Going {
    local: PathBuf,
    is_folder: bool,
    /// The one of them that is the folder it lies in, unless the person picked it itself.
    within: Option<usize>,
}

/// More than somebody means to send at once: a whole disk was let go of over the window.
const MOST: usize = 10_000;

/// All that is to be sent when these are picked: folders with what is in them, each before that.
fn unfolded(picked: &[PathBuf]) -> Result<Vec<Going>> {
    let mut all: Vec<_> = picked.iter().map(|local| Going { is_folder: local.is_dir(), local: local.clone(), within: None }).collect();
    let mut at = 0;
    while let Some(Going { local, is_folder, .. }) = all.get(at) {
        if *is_folder {
            let mut inside = std::fs::read_dir(local)?.collect::<std::io::Result<Vec<_>>>()?;
            inside.sort_by_key(std::fs::DirEntry::file_name);
            for entry in inside {
                let (local, kind) = (entry.path(), entry.file_type()?);
                // A link to a folder may lead round in a circle.
                if !kind.is_symlink() || local.is_file() {
                    all.push(Going { local, is_folder: kind.is_dir(), within: Some(at) });
                }
            }
            ensure!(all.len() <= MOST, "there are more than {MOST} files in these folders");
        }
        at += 1;
    }
    Ok(all)
}

fn name_of(local: &Path) -> Result<&str> {
    local.file_name().and_then(|name| name.to_str()).context("a file needs a name")
}

/// The person cancelled it, here or on the phone, so nobody is told of a failure.
#[derive(Debug)]
pub struct Cancelled;

impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Cancelled")
    }
}

impl std::error::Error for Cancelled {}

type Tell = Box<dyn Fn(&str, Value) + Send + Sync>;

/// What can be cancelled now, by the id that the UI has of it.
static UNDER_WAY: Mutex<BTreeMap<u64, Weak<Files>>> = Mutex::new(BTreeMap::new());

struct Files {
    id: u64,
    count: u64,
    /// The one that is moving, or moved last.
    name: Mutex<String>,
    arrived: AtomicU64,
    here: watch::Sender<bool>,
    there: AtomicBool,
    tell: Tell,
}

/// One file on its way, or several that belong together. The UI shows them as one thing, which
/// the person can cancel, until the last clone of this is gone.
#[derive(Clone)]
pub struct UnderWay(Arc<Files>);

impl UnderWay {
    pub fn new(phone: &Phone, count: u64) -> Self {
        let phone = phone.clone();
        Self::told_to(count, Box::new(move |method, body| phone.tell_ui("transfer", method, body)))
    }

    /// Files that the UI shows nothing of.
    pub fn unseen(count: u64) -> Self {
        Self::told_to(count, Box::new(|_, _| ()))
    }

    pub fn told_to(count: u64, tell: Tell) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let (here, _) = watch::channel(false);
        let files = Files { id, count, name: Mutex::default(), arrived: AtomicU64::new(0), here, there: AtomicBool::new(false), tell };
        let files = Arc::new(files);
        let mut known = UNDER_WAY.lock().unwrap_or_else(PoisonError::into_inner);
        known.retain(|_, files| files.strong_count() > 0);
        known.insert(id, Arc::downgrade(&files));
        Self(files)
    }

    /// The next of the files, whose bytes are about to move.
    pub fn file(&self, name: &str, index: u64, total: Option<u64>) -> Progress<'_> {
        name.clone_into(&mut self.0.name.lock().unwrap_or_else(PoisonError::into_inner));
        Progress { files: &self.0, name: name.into(), index, total, done: 0, told: Instant::now() }
    }

    pub fn id(&self) -> u64 {
        self.0.id
    }

    /// One of the files is whole and in its place.
    pub fn arrived(&self) {
        self.0.arrived.fetch_add(1, Ordering::Relaxed);
    }

    /// The person cancelled the rest on the phone.
    pub fn cancelled_there(&self) {
        self.0.there.store(true, Ordering::Relaxed);
    }

    /// Whether the person cancelled the rest, on either side.
    pub fn is_cancelled(&self) -> bool {
        *self.0.here.borrow() || self.0.there.load(Ordering::Relaxed)
    }

    /// Turns true once the person cancels here, and closes once nothing is under way any more.
    pub fn cancelling(&self) -> watch::Receiver<bool> {
        self.0.here.subscribe()
    }

    /// Does `work`, or as much of it as was done when the person cancels here.
    pub async fn unless_cancelled<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
        let mut cancelling = self.cancelling();
        tokio::select! {
            biased;
            _ = cancelling.wait_for(|cancelled| *cancelled) => Err(Cancelled.into()),
            done = work => done,
        }
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let arrived = *self.arrived.get_mut();
        // Cancelled once all of them were there, it came too late.
        let cancelled = match (*self.here.borrow(), *self.there.get_mut()) {
            _ if arrived >= self.count => None,
            (true, _) => Some("here"),
            (_, true) => Some("there"),
            _ => None,
        };
        let name = self.name.get_mut().unwrap_or_else(PoisonError::into_inner);
        let body = json!({ "id": self.id, "cancelled": cancelled, "name": name, "arrived": arrived, "count": self.count });
        (self.tell)("ended", body);
    }
}

/// Ends what the UI knows as `id`, and says whether it was still under way.
pub fn cancel(id: u64) -> bool {
    let known = UNDER_WAY.lock().unwrap_or_else(PoisonError::into_inner).get(&id).and_then(Weak::upgrade);
    known.is_some_and(|files| {
        files.here.send_replace(true);
        true
    })
}

/// Tells the UI how far a file is, often enough to look alive.
pub struct Progress<'a> {
    files: &'a Files,
    name: String,
    index: u64,
    total: Option<u64>,
    done: u64,
    told: Instant,
}

impl Progress<'_> {
    pub fn advance(&mut self, by: usize) {
        self.done += by as u64;
        if self.told.elapsed() >= REPORT_EVERY {
            self.told = Instant::now();
            let body = json!({
                "id": self.files.id,
                "name": self.name,
                "index": self.index,
                "count": self.files.count,
                "done": self.done,
                "total": self.total,
            });
            (self.files.tell)("progress", body);
        }
    }
}

async fn pump(
    from: &mut (impl AsyncRead + Unpin),
    to: &mut (impl AsyncWrite + Unpin),
    progress: &mut Progress<'_>,
) -> Result<()> {
    let mut buffer = vec![0; CHUNK];
    loop {
        let read = from.read(&mut buffer).await?;
        if read == 0 {
            return Ok(to.flush().await?);
        }
        to.write_all(&buffer[..read]).await?;
        progress.advance(read);
    }
}

/// The name for a file from the phone: without any folders it may claim, or anything the system
/// reserves, and short enough to keep, with its extension.
pub fn file_name(name: &str) -> String {
    clean(name, cfg!(windows))
}

fn clean(name: &str, windows: bool) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    // Marks that turn the direction of text can make a program look like a picture.
    let hidden = |c: char| c.is_control() || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let spoiled = |c: char| hidden(c) || (windows && r#"<>:"|?*"#.contains(c));
    let mut name = shorten(name.chars().map(|c| if spoiled(c) { '_' } else { c }).collect());
    if windows {
        // Windows drops dots and spaces at the end of a name.
        name.truncate(name.trim_end_matches(['.', ' ']).len());
    }
    if matches!(name.as_str(), "" | "." | "..") {
        return "file".to_owned();
    }
    if windows && reserved(name.split('.').next().unwrap_or_default()) {
        name.insert(0, '_');
    }
    name
}

/// Cuts `name` down to [`LONGEST_NAME`], keeping its extension.
fn shorten(name: String) -> String {
    if name.len() <= LONGEST_NAME {
        return name;
    }
    let extension = Path::new(&name).extension().and_then(|extension| extension.to_str()).filter(|extension| extension.len() <= 20);
    let extension = extension.map_or_else(String::new, |extension| format!(".{extension}"));
    let mut end = LONGEST_NAME - extension.len();
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{extension}", &name[..end])
}

/// Whether Windows keeps the name for a device, as it does whatever comes after a dot.
pub fn reserved(stem: &str) -> bool {
    let stem = stem.trim_end().to_ascii_uppercase();
    let port = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"));
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || port.is_some_and(|number| number.chars().count() == 1 && "0123456789¹²³".contains(number))
}

/// Whether opening a file called `name` would run it, or change the computer.
fn is_program(name: &str) -> bool {
    let extension = Path::new(name.trim_end_matches(['.', ' '])).extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| PROGRAMS.contains(&extension.to_ascii_lowercase().as_str()))
}

/// The names transfers are writing to right now, so that no two take the same one.
static TAKEN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// How two paths are told apart, which on Windows is whatever the case of their letters.
fn key(path: &Path) -> String {
    let path = path.to_string_lossy();
    if cfg!(windows) { path.to_lowercase() } else { path.into_owned() }
}

/// A place for a file that is still arriving. Its name is held until the transfer ends, and
/// the file appears under it only once it is whole.
pub struct Place {
    folder: PathBuf,
    name: String,
    /// Whether a file that has the name already makes way.
    replace: bool,
    target: PathBuf,
    partial: PathBuf,
}

impl Place {
    /// `name` in `folder`, or the next name like it that no file or transfer has, in the way
    /// file managers pick one.
    pub fn new(folder: &Path, name: &str) -> Self {
        Self::claim(folder, name, false)
    }

    /// `name` in `folder`, replacing what is there, unless a transfer is writing it.
    pub fn replacing(folder: &Path, name: &str) -> Self {
        Self::claim(folder, name, true)
    }

    fn claim(folder: &Path, name: &str, replace: bool) -> Self {
        let mut taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
        let target = pick(folder, name, |candidate| !taken.contains(&key(candidate)) && (replace || candidate.symlink_metadata().is_err()));
        taken.insert(key(&target));
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let partial = target.with_file_name(format!("{}.{id}.part", target.file_name().unwrap_or_default().to_string_lossy()));
        Self { folder: folder.to_owned(), name: name.to_owned(), replace, target, partial }
    }

    /// Where the file is written while it arrives.
    pub fn partial(&self) -> &Path {
        &self.partial
    }

    /// Puts the whole file in its place, and says where that is.
    pub async fn keep(self) -> Result<PathBuf> {
        #[cfg(windows)]
        mark_from_outside(&self.partial);
        // Something else may have taken the name while the file arrived.
        let moved = (!self.replace && self.target.symlink_metadata().is_ok()).then(|| Self::new(&self.folder, &self.name));
        let target = moved.as_ref().map_or(&self.target, |place| &place.target).clone();
        fs::rename(&self.partial, &target).await.context("saving the file")?;
        Ok(target)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        // Gone already once the file is in its place.
        let _ = std::fs::remove_file(&self.partial);
        TAKEN.lock().unwrap_or_else(PoisonError::into_inner).remove(&key(&self.target));
    }
}

/// Whether a file is on its way into `folder`.
pub fn arrives_in(folder: &Path) -> bool {
    let (folder, taken) = (key(folder), TAKEN.lock().unwrap_or_else(PoisonError::into_inner));
    taken.iter().any(|target| Path::new(target).starts_with(&folder))
}

/// Whether this is what came of a file until it broke off.
pub fn is_part(file: &Path) -> bool {
    file.extension().is_some_and(|extension| extension == "part")
}

/// `name` in `folder`, or the next name like it that is `free`.
fn pick(folder: &Path, name: &str, free: impl Fn(&Path) -> bool) -> PathBuf {
    let plain = Path::new(name);
    let stem = plain.file_stem().and_then(|stem| stem.to_str()).unwrap_or(name);
    let extension = plain.extension().and_then(|extension| extension.to_str());
    let numbered = (1..).map(|number| match extension {
        Some(extension) => format!("{stem} ({number}).{extension}"),
        None => format!("{stem} ({number})"),
    });
    let mut names = std::iter::once(name.to_owned()).chain(numbered).map(|candidate| folder.join(candidate));
    names.find(|candidate| free(candidate)).unwrap_or_else(|| folder.join(name))
}

/// Where a web view saves a download it calls `suggested`: under a name as any file from outside
/// gets, which nothing in `folder` has yet.
#[cfg(any(target_os = "linux", windows))]
pub fn free_name(folder: &Path, suggested: &str) -> PathBuf {
    pick(folder, &file_name(suggested), |candidate| candidate.symlink_metadata().is_err())
}

/// Marks a file as one that came from outside, as a browser does, so that Windows takes the
/// same care with it: SmartScreen asks before a program runs, and Office opens a document
/// read-only. A file system without streams, such as a FAT stick, cannot keep the mark.
#[cfg(windows)]
fn mark_from_outside(file: &Path) {
    let mut stream = file.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    if let Err(err) = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n") {
        tracing::debug!("marking {} as from outside: {err}", file.display());
    }
}

/// Where files from the phone go.
pub fn downloads(app: &AppHandle) -> Result<PathBuf> {
    let paths = app.path();
    // Systems without a configured downloads folder still have this usual one.
    Ok(paths.download_dir().or_else(|_| Ok::<_, tauri::Error>(paths.home_dir()?.join("Downloads")))?)
}

/// Says that the disk is full in words, where the system has a number for it.
fn in_words(err: anyhow::Error) -> anyhow::Error {
    use std::io::{Error, ErrorKind};
    let full = err.chain().filter_map(|err| err.downcast_ref::<Error>()).any(|err| matches!(err.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded));
    if full { anyhow!("there is not enough room on this computer") } else { err }
}

/// Whether the phone broke a stream off, as it does when it cannot go on, while the connection stayed.
pub fn is_broken_off(err: &anyhow::Error) -> bool {
    let reset = |io: &std::io::Error| io.kind() == std::io::ErrorKind::ConnectionReset;
    err.chain().any(|cause| cause.downcast_ref().is_some_and(reset))
}

/// Saves a file from the phone in `place`, and says where that is. Cancelled or cut short, it leaves nothing.
pub async fn fetch(session: &Session, source: &Source, place: Place, way: &UnderWay, index: u64) -> Result<PathBuf> {
    let mut progress = way.file(&source.name, index, source.size);
    let came = way
        .unless_cancelled(async {
            let mut stream = session.open(&source.feature, &source.method, source.body.clone()).await?;
            let mut file = File::create(place.partial()).await.context("creating the file")?;
            pump(&mut stream.recv, &mut file, &mut progress).await
        })
        .await;
    let broken_off = came.as_ref().is_err_and(is_broken_off);
    if !broken_off {
        came.map_err(in_words)?;
    }
    // One that grew since the phone listed it is whole too, and one of unknown length is not empty.
    let whole = !broken_off && progress.done >= source.size.unwrap_or(1);
    ensure!(whole, "your phone could not read it to its end");
    let saved = place.keep().await?;
    way.arrived();
    Ok(saved)
}

/// Saves a copy of the file `from`, which came from outside as `name`, in `folder`, and says where that is.
/// It is there whole or not at all.
pub async fn save_copy(from: &Path, folder: &Path, name: &str) -> Result<PathBuf> {
    let place = Place::new(folder, &file_name(name));
    let copied = async {
        fs::create_dir_all(folder).await?;
        fs::copy(from, place.partial()).await
    };
    copied.await.map_err(|err| in_words(err.into()))?;
    place.keep().await
}

/// Files saved here lately, by the number the window has for them: its "Show" opens these and no others.
static SAVED: Mutex<VecDeque<(u64, Vec<PathBuf>)>> = Mutex::new(VecDeque::new());
/// More than are ever offered at once.
const SAVED_KEPT: usize = 32;

fn remember(files: Vec<PathBuf>) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let mut saved = SAVED.lock().unwrap_or_else(PoisonError::into_inner);
    saved.push_back((id, files));
    if saved.len() > SAVED_KEPT {
        saved.pop_front();
    }
    id
}

fn remembered(id: &Value) -> Result<Vec<PathBuf>> {
    let saved = SAVED.lock().unwrap_or_else(PoisonError::into_inner);
    let files = saved.iter().find(|(known, _)| id.as_u64() == Some(*known)).map(|(_, files)| files.clone());
    files.context("Orither does not know that file any more")
}

/// Tells the window that these are saved, in the folder that the person knows as `folder`.
pub fn tell_saved(phone: &Phone, folder: &str, files: Vec<PathBuf>) {
    let Some(first) = files.first() else { return };
    let (name, count) = (first.file_name().unwrap_or_default().to_string_lossy().into_owned(), files.len());
    phone.tell_ui("transfer", "saved", json!({ "id": remember(files), "name": name, "count": count, "folder": folder }));
}

/// Opens the folder that files saved here are in, with them selected where the system's file manager can.
pub async fn show(app: &AppHandle, files: Vec<PathBuf>) -> Result<()> {
    let app = app.clone();
    // It waits for the file manager.
    async_runtime::spawn_blocking(move || {
        // One that was moved or deleted since would keep the rest from showing.
        let files: Vec<PathBuf> = files.into_iter().filter(|file| file.exists()).collect();
        ensure!(!files.is_empty(), "it is not there any more");
        Ok(app.opener().reveal_items_in_dir(files)?)
    })
    .await?
}

/// What the phone says of a file it was sent.
#[derive(Default, Deserialize)]
struct Answer {
    /// The name it has there, which may be another than the one it was sent with.
    saved: Option<String>,
    /// Why there is none, to stand after the file's name.
    error: Option<String>,
    /// The person wants no more of the files that go together.
    #[serde(default)]
    cancelled: bool,
}

async fn answer(from: &mut (impl AsyncRead + Unpin)) -> Result<Answer> {
    let mut said = Vec::new();
    from.take(CHUNK as u64).read_to_end(&mut said).await?;
    Ok(serde_json::from_slice(&said).unwrap_or_default())
}

/// Whether this phone says of each file what became of it. Up to 0.6.5 none does.
pub async fn answers(session: &Session) -> Result<bool> {
    Ok(session.call("system", "about", json!({})).await?["files"]["answers"] == true)
}

/// Sends what `from` holds to the phone, and gives back the name it has there. `body` says how
/// long it is, and `answers` whether this phone says what became of it.
pub async fn send(
    session: &Session,
    (feature, method): (&str, &str),
    body: Value,
    from: &mut (impl AsyncRead + Unpin),
    answers: bool,
    way: &UnderWay,
    progress: &mut Progress<'_>,
) -> Result<Option<String>> {
    let mut stream = session.open(feature, method, body).await?;
    let outcome = way
        .unless_cancelled(async {
            pump(from, &mut stream.send, progress).await?;
            stream.send.finish()?;
            answer(&mut stream.recv).await
        })
        .await;
    let said = match outcome {
        Ok(said) => said,
        Err(err) => {
            // Left alone the stream would end as a whole file does.
            let _ = stream.send.reset(0u32.into());
            // The phone may have said why it stopped reading, or had everything already.
            let last = timeout(LAST_WORD, answer(&mut stream.recv)).await.ok().and_then(Result::ok).unwrap_or_default();
            if last.saved.is_none() && (last.error.is_none() || err.is::<Cancelled>()) {
                return Err(err);
            }
            last
        }
    };
    became(said, answers, way)
}

/// What the phone's answer comes to: the name the file has there, or why there is none.
fn became(said: Answer, answers: bool, way: &UnderWay) -> Result<Option<String>> {
    if said.cancelled {
        way.cancelled_there();
        return Err(Cancelled.into());
    }
    if let Some(error) = said.error {
        bail!(error);
    }
    ensure!(said.saved.is_some() || !answers, "the phone did not save it");
    way.arrived();
    Ok(said.saved)
}

const BROKE_OFF: &str = "the connection to the phone broke off";

/// What the person reads when not all of the files arrived, which they sent or asked for.
fn shortfall(name: &str, reason: &str, sent: usize, count: usize) -> String {
    match (sent, count) {
        (_, 1) => format!("{name}: {reason}"),
        (0, _) => format!("{name}: {reason}. None of the {count} files arrived."),
        _ => format!("{name}: {reason}. {sent} of {count} files arrived."),
    }
}

pub struct Transfer {
    phone: Phone,
}

impl Transfer {
    pub fn new(phone: Phone) -> Arc<dyn Feature> {
        if let Ok(cache) = phone.app.path().app_cache_dir() {
            std::thread::spawn(move || kept::clear(&cache.join(OPENED)));
        }
        Arc::new(Self { phone })
    }

    async fn fetch(&self, session: &Session, source: &Source, place: Place) -> Result<PathBuf> {
        fetch(session, source, place, &UnderWay::new(&self.phone, 1), 0).await
    }

    async fn download(&self, session: &Session, source: &Source) -> Result<PathBuf> {
        let folder = downloads(&self.phone.app)?;
        fs::create_dir_all(&folder).await?;
        self.fetch(session, source, Place::new(&folder, &file_name(&source.name))).await
    }

    /// Saves files from the phone, one after the other. One that fails does not keep the others back.
    async fn save(&self, session: &Session, Save { files, folder }: Save) -> Result<Vec<PathBuf>> {
        let chosen = folder.as_deref().and_then(|folder| folder.file_name()).map_or_else(|| "Downloads".into(), |name| name.to_string_lossy().into_owned());
        let folder = folder.map_or_else(|| downloads(&self.phone.app), Ok)?;
        fs::create_dir_all(&folder).await.map_err(|err| in_words(err.into()))?;
        let way = UnderWay::new(&self.phone, files.len() as u64);
        let (mut saved, mut failed) = (Vec::new(), None);
        for (index, source) in files.iter().enumerate() {
            match fetch(session, source, Place::new(&folder, &file_name(&source.name)), &way, index as u64).await {
                Ok(path) => saved.push(path),
                Err(err) if err.is::<Cancelled>() => return Err(err),
                Err(_) if !session.is_alive() => {
                    failed = Some((&source.name, BROKE_OFF.to_owned()));
                    break;
                }
                Err(err) => failed = failed.or_else(|| Some((&source.name, format!("{err:#}")))),
            }
        }
        // Said when it is done: a short file is over before anything shows of it.
        tell_saved(&self.phone, &chosen, saved.clone());
        match failed {
            Some((name, reason)) => bail!(shortfall(name, &reason, saved.len(), files.len())),
            None => Ok(saved),
        }
    }

    /// Fetches a file into the cache and opens it, leaving nothing in Downloads. A program is
    /// saved in Downloads instead, and runs only once the person says so.
    async fn open(&self, session: &Session, source: &Source) -> Result<Value> {
        let name = file_name(&source.name);
        if is_program(&name) {
            return self.open_program(session, source).await;
        }
        let folder = kept::folder(self.phone.app.path().app_cache_dir()?.join(OPENED)).await?;
        let saved = self.fetch(session, source, Place::new(&folder, &name)).await?;
        kept::came(&saved);
        self.phone.app.opener().open_path(saved.to_string_lossy(), None::<&str>)?;
        Ok(Value::Null)
    }

    async fn open_program(&self, session: &Session, source: &Source) -> Result<Value> {
        let saved = self.download(session, source).await?;
        let name = saved.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let app = self.phone.app.clone();
        let answer = async_runtime::spawn_blocking(move || {
            let mut question = app
                .dialog()
                .message("It is saved in Downloads. Programs can change your computer, so open it only if you know what it is.")
                .title(format!("\u{201c}{name}\u{201d} is a program"))
                .kind(MessageDialogKind::Warning)
                // The safe one comes first, and closing the question answers with the last.
                .buttons(MessageDialogButtons::YesNoCancelCustom(SHOW.into(), OPEN.into(), "Close".into()));
            if let Some(window) = app.get_webview_window("main") {
                question = question.parent(&window);
            }
            question.blocking_show_with_result()
        })
        .await?;
        match answer {
            MessageDialogResult::Custom(button) if button == OPEN => {
                self.phone.app.opener().open_path(saved.to_string_lossy(), None::<&str>)?;
            }
            MessageDialogResult::Custom(button) if button == SHOW => self.phone.app.opener().reveal_item_in_dir(&saved)?,
            _ => {}
        }
        Ok(Value::Null)
    }

    /// Sends files and folders into a folder on the phone, one after the other, and says what each
    /// file is called there. One that fails does not keep the others back.
    async fn upload(&self, session: &Session, Upload { files, folder }: Upload) -> Result<Vec<String>> {
        let answers = answers(session).await?;
        let all = async_runtime::spawn_blocking(move || unfolded(&files)).await??;
        let count = all.iter().filter(|going| !going.is_folder).count();
        let way = UnderWay::new(&self.phone, count as u64);
        // The phone shows them as one thing too, and "Cancel" there is for all of them.
        let batch = format!("files-{}", way.id());
        let (mut sent, mut failed) = (Vec::new(), None);
        // Where each folder is on the phone. What is in one that could not be made stays here.
        let mut made: Vec<Option<String>> = Vec::with_capacity(all.len());
        for Going { local, is_folder, within } in &all {
            let name = name_of(local)?;
            let into = within.map_or_else(|| Some(folder.clone()), |at| made[at].clone());
            made.push(None);
            let Some(into) = into else { continue };
            if *is_folder {
                match session.call("files", "make", json!({ "folder": into, "name": name })).await {
                    Ok(path) => *made.last_mut().expect("just pushed") = path.as_str().map(ToOwned::to_owned),
                    Err(err) if err.to_string().contains("has no method") => bail!("Orither on this phone is too old to be sent folders"),
                    Err(err) => failed = failed.or_else(|| Some((name, format!("{err:#}")))),
                }
                continue;
            }
            let index = sent.len() as u64 + u64::from(failed.is_some());
            let outcome = async {
                let mut file = File::open(local).await?;
                let size = file.metadata().await?.len();
                let body = json!({ "folder": into, "name": name, "size": size, "batch": batch, "count": count });
                let mut progress = way.file(name, index, Some(size));
                send(session, ("files", "write"), body, &mut file, answers, &way, &mut progress).await
            };
            match outcome.await {
                Ok(saved) => sent.push(saved.unwrap_or_else(|| name.to_owned())),
                Err(err) if err.is::<Cancelled>() => return Err(err),
                Err(_) if !session.is_alive() => {
                    failed = Some((name, BROKE_OFF.to_owned()));
                    break;
                }
                Err(err) => failed = failed.or_else(|| Some((name, format!("{err:#}")))),
            }
        }
        match failed {
            Some((name, reason)) => bail!(shortfall(name, &reason, sent.len(), count)),
            None => Ok(sent),
        }
    }
}

#[async_trait::async_trait]
impl Feature for Transfer {
    fn id(&self) -> &'static str {
        "transfer"
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        if method == "cancel" {
            return Some(Ok(json!(cancel(body["id"].as_u64()?))));
        }
        // The same phone for all of it, whichever is put in focus meanwhile.
        let outcome = match (method, self.phone.session_for(body["peer"].as_str())) {
            ("show", _) => async { show(&self.phone.app, remembered(&body["id"])?).await }.await.map(|()| Value::Null),
            ("save" | "open" | "upload", Err(away)) => Err(away),
            ("save", Ok(phone)) => self.save(&phone, serde_json::from_value(body.clone()).ok()?).await.map(|saved| json!(saved)),
            ("open", Ok(phone)) => self.open(&phone, &serde_json::from_value(body.clone()).ok()?).await,
            ("upload", Ok(phone)) => self.upload(&phone, serde_json::from_value(body.clone()).ok()?).await.map(|sent| json!(sent)),
            _ => return None,
        };
        if let Err(err) = &outcome
            && !err.is::<Cancelled>()
        {
            self.phone.tell_ui("transfer", "failed", json!({ "error": format!("{err:#}") }));
        }
        Some(outcome)
    }
}

#[cfg(test)]
mod tests {
    use orither_link::{Event, IncomingStream};

    use super::*;
    use crate::features::linked::connected;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("orither-transfer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn target(place: &Place) -> String {
        place.target.file_name().unwrap().to_string_lossy().into_owned()
    }

    #[test]
    fn a_name_loses_its_folders_and_hidden_marks() {
        for windows in [false, true] {
            assert_eq!(clean("../../etc/passwd", windows), "passwd");
            assert_eq!(clean(r"C:\Windows\evil.exe", windows), "evil.exe");
            assert_eq!(clean("line\nbreak\u{202e}gpj.exe", windows), "line_break_gpj.exe");
            assert_eq!(clean("photos/..", windows), "file");
            assert_eq!(clean("", windows), "file");
            assert_eq!(clean("Café 日本.jpg", windows), "Café 日本.jpg");
        }
    }

    #[test]
    fn a_name_windows_cannot_keep_is_changed_only_there() {
        assert_eq!(clean("12:30 <final>?.jpg", true), "12_30 _final__.jpg");
        assert_eq!(clean("12:30 <final>?.jpg", false), "12:30 <final>?.jpg");
        assert_eq!(clean("trailing. . ", true), "trailing");
        assert_eq!(clean("trailing. . ", false), "trailing. . ");
        for name in ["nul", "CON.txt", "com7.jpg", "LPT²", "aux .png"] {
            assert_eq!(clean(name, true), format!("_{name}"));
            assert_eq!(clean(name, false), name);
        }
        assert_eq!(clean("COM10.txt", true), "COM10.txt");
        assert_eq!(clean("Console.log", true), "Console.log");
    }

    #[test]
    fn a_long_name_is_cut_and_keeps_its_extension() {
        let name = clean(&format!("{}.jpeg", "é".repeat(300)), true);
        assert!(name.len() <= LONGEST_NAME && name.ends_with("é.jpeg"), "{name}");
        assert_eq!(clean(&"a".repeat(300), false).len(), LONGEST_NAME);
        assert!(clean(&format!("{} .", "a ".repeat(150)), true).ends_with('a'));
    }

    type Heard = Arc<Mutex<Vec<(String, Value)>>>;

    /// Files whose words to the UI are kept, without the id, which differs each time.
    fn heard(count: u64) -> (UnderWay, Heard) {
        let heard = Heard::default();
        let kept = heard.clone();
        let tell = move |method: &str, mut body: Value| {
            body.as_object_mut().unwrap().remove("id");
            kept.lock().unwrap().push((method.to_owned(), body));
        };
        (UnderWay::told_to(count, Box::new(tell)), heard)
    }

    #[test]
    fn the_window_hears_how_files_ended() {
        let ended = |count: u64, arrived: u64, end: fn(&UnderWay)| {
            let (way, heard) = heard(count);
            way.file("a.zip", 0, Some(9));
            (0..arrived).for_each(|_| way.arrived());
            end(&way);
            assert!(heard.lock().unwrap().is_empty(), "told before the end");
            drop(way);
            let (method, body) = heard.lock().unwrap().remove(0);
            assert_eq!((method.as_str(), &body["name"], &body["arrived"], &body["count"]), ("ended", &json!("a.zip"), &json!(arrived), &json!(count)));
            body["cancelled"].clone()
        };
        let here: fn(&UnderWay) = |way| assert!(cancel(way.id()));
        assert_eq!(ended(1, 1, |_| ()), Value::Null);
        assert_eq!(ended(3, 1, |_| ()), Value::Null, "one that failed is not one that was cancelled");
        assert_eq!(ended(3, 1, here), "here");
        assert_eq!(ended(3, 1, UnderWay::cancelled_there), "there");
        assert_eq!(ended(1, 1, here), Value::Null, "the file had arrived");
    }

    #[tokio::test]
    async fn what_is_cancelled_stops_at_once_and_what_is_over_cannot_be() {
        let way = UnderWay::unseen(2);
        let id = way.id();
        assert_eq!(way.unless_cancelled(async { Ok(1) }).await.unwrap(), 1);
        let stopped = way.unless_cancelled(async {
            assert!(cancel(id));
            std::future::pending::<Result<()>>().await
        });
        assert!(stopped.await.unwrap_err().is::<Cancelled>());
        // Nor does the next of them begin.
        let next = way.unless_cancelled(async { panic!("it began") }).await as Result<()>;
        assert!(next.unwrap_err().is::<Cancelled>());
        drop(way);
        assert!(!cancel(id));
    }

    #[tokio::test]
    async fn a_phone_says_what_became_of_a_file_or_nothing_at_all() {
        let said = async |mut words: &[u8]| answer(&mut words).await.map(|said| (said.saved, said.error)).unwrap();
        assert_eq!(said(br#"{"saved":"a (1).txt"}"#).await, (Some("a (1).txt".into()), None));
        assert_eq!(said(br#"{"error":"There is no room"}"#).await, (None, Some("There is no room".into())));
        assert_eq!(said(b"").await, (None, None));
    }

    #[tokio::test]
    async fn a_cancel_on_the_phone_is_for_all_the_files_and_no_failure() {
        let said = async |mut words: &[u8], way: &UnderWay| became(answer(&mut words).await.unwrap(), true, way);
        let way = UnderWay::unseen(3);
        assert_eq!(said(br#"{"saved":"a.txt"}"#, &way).await.unwrap(), Some("a.txt".into()));
        let full = said(br#"{"error":"There is not enough room on your phone","why":"no_room"}"#, &way).await.unwrap_err();
        assert_eq!((full.to_string().as_str(), full.is::<Cancelled>(), way.is_cancelled()), ("There is not enough room on your phone", false, false));
        let stopped = said(br#"{"error":"Cancelled on your phone","why":"cancelled","cancelled":true}"#, &way).await.unwrap_err();
        assert!(stopped.is::<Cancelled>() && way.is_cancelled());
        assert!(said(b"", &way).await.is_err(), "a phone that answers said nothing");
    }

    /// The phone sends five bytes and ends as `end` says, or nothing.
    #[tokio::test]
    async fn only_a_whole_file_is_saved() {
        let folder = folder("whole");
        let [(computer, _events), (phone, mut asked)] = connected(&folder.join("nodes")).await;
        tokio::spawn(async move {
            while let Some(event) = asked.recv().await {
                let Event::Stream(IncomingStream { body, mut stream, .. }) = event else { continue };
                if body["end"] != "empty" {
                    stream.send.write_all(b"12345").await.unwrap();
                }
                if body["end"] == "broken" {
                    // It has to be on its way, as a stream that breaks off takes back what is not.
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    stream.send.reset(0u32.into()).unwrap();
                }
            }
        });
        let session = computer.session(&phone.id()).unwrap();
        let saves = async |end: &str, size: Option<u64>| {
            let source = Source { feature: "files".into(), method: "read".into(), body: json!({ "end": end }), name: "a.zip".into(), size };
            let kept = folder.join("kept");
            std::fs::create_dir_all(&kept).unwrap();
            let way = UnderWay::unseen(1);
            let saved = fetch(&session, &source, Place::new(&kept, "a.zip"), &way, 0).await.is_ok();
            assert_eq!(std::fs::read_dir(&kept).unwrap().count(), usize::from(saved), "{end} {size:?}");
            std::fs::remove_dir_all(kept).unwrap();
            saved
        };
        assert!(saves("whole", Some(5)).await);
        assert!(saves("whole", None).await);
        assert!(saves("empty", Some(0)).await);
        // It grew since the phone listed it.
        assert!(saves("whole", Some(3)).await);
        assert!(!saves("whole", Some(9)).await, "a part was saved as the file");
        assert!(!saves("broken", None).await);
        assert!(!saves("broken", Some(5)).await, "the phone took it back");
        assert!(!saves("empty", None).await);
        for node in [computer, phone] {
            node.shutdown().await;
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_person_reads_which_file_did_not_go_and_how_many_did() {
        assert_eq!(shortfall("a.zip", "no room", 0, 1), "a.zip: no room");
        assert_eq!(shortfall("a.zip", "no room", 0, 3), "a.zip: no room. None of the 3 files arrived.");
        assert_eq!(shortfall("a.zip", "no room", 2, 3), "a.zip: no room. 2 of 3 files arrived.");
    }

    #[test]
    fn a_folder_is_sent_with_what_is_in_it() {
        let folder = folder("unfolded");
        let trip = folder.join("Trip");
        std::fs::create_dir_all(trip.join("Day 1")).unwrap();
        std::fs::create_dir_all(trip.join("Empty")).unwrap();
        for file in ["Trip/b.jpg", "Trip/Day 1/a.jpg", "list.txt"] {
            std::fs::write(folder.join(file), "x").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&folder, trip.join("Round and round")).unwrap();
        let all = unfolded(&[folder.join("list.txt"), trip.clone()]).unwrap();
        let told: Vec<_> = all.iter().map(|going| (name_of(&going.local).unwrap(), going.is_folder, going.within)).collect();
        let wanted = [("list.txt", false, None), ("Trip", true, None), ("Day 1", true, Some(1)), ("Empty", true, Some(1)), ("b.jpg", false, Some(1)), ("a.jpg", false, Some(2))];
        assert_eq!(told, wanted);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_full_disk_is_said_in_words() {
        let way = UnderWay::unseen(1);
        let mut progress = way.file("a.zip", 0, Some(9));
        let mut full = File::options().write(true).open("/dev/full").await.unwrap();
        let err = pump(&mut [7u8; 9].as_slice(), &mut full, &mut progress).await.unwrap_err();
        assert_eq!(in_words(err.context("saving")).to_string(), "there is not enough room on this computer");
        assert_eq!(in_words(anyhow!("it was cancelled")).to_string(), "it was cancelled");
    }

    #[test]
    fn programs_are_told_apart_from_files() {
        for name in ["setup.EXE", "install.msi", "run.sh", "thing.desktop", "Orither.AppImage", "a.lnk", "x.exe. "] {
            assert!(is_program(name), "{name}");
        }
        for name in ["photo.jpg", "exe", "notes.txt", "report.pdf", "app.apk"] {
            assert!(!is_program(name), "{name}");
        }
    }

    #[test]
    fn two_transfers_of_one_name_never_share_a_file() {
        let folder = folder("two");
        let (first, second) = (Place::new(&folder, "photo.jpg"), Place::new(&folder, "photo.jpg"));
        assert_eq!((target(&first), target(&second)), ("photo.jpg".into(), "photo (1).jpg".into()));
        assert_ne!(first.partial(), second.partial());
        assert!(is_part(first.partial()) && arrives_in(&folder) && !arrives_in(&folder.join("other")));
        async_runtime::block_on(async {
            std::fs::write(first.partial(), "one").unwrap();
            std::fs::write(second.partial(), "two").unwrap();
            let (second, first) = (second.keep().await.unwrap(), first.keep().await.unwrap());
            assert_eq!(std::fs::read_to_string(first).unwrap(), "one");
            assert_eq!(std::fs::read_to_string(second).unwrap(), "two");
        });
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_cut_transfer_leaves_nothing_and_frees_the_name() {
        let folder = folder("cut");
        let place = Place::new(&folder, "a.zip");
        std::fs::write(place.partial(), "half").unwrap();
        drop(place);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        assert_eq!(target(&Place::new(&folder, "a.zip")), "a.zip");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_that_appears_meanwhile_is_not_written_over() {
        let folder = folder("meanwhile");
        let place = Place::new(&folder, "notes");
        std::fs::write(place.partial(), "from the phone").unwrap();
        std::fs::write(folder.join("notes"), "the person's own").unwrap();
        let saved = async_runtime::block_on(place.keep()).unwrap();
        assert_eq!(saved, folder.join("notes (1)"));
        assert_eq!(std::fs::read_to_string(folder.join("notes")).unwrap(), "the person's own");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn a_copy_is_saved_whole_under_a_name_that_hides_nothing() {
        let (folder, cache) = (folder("copy"), folder("copy-from"));
        let names = || {
            let mut names: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        };
        let from = cache.join("kept.bin");
        std::fs::write(&from, "whole").unwrap();
        for _ in 0..2 {
            let saved = save_copy(&from, &folder, "../photo\u{202e}gpj.exe").await.unwrap();
            assert_eq!(std::fs::read(saved).unwrap(), b"whole");
        }
        assert_eq!(names(), ["photo_gpj (1).exe", "photo_gpj.exe"]);
        assert!(save_copy(&cache.join("gone"), &folder, "b.pdf").await.is_err());
        assert_eq!(names().len(), 2);
        std::fs::remove_dir_all(folder).unwrap();
        std::fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn the_window_shows_only_what_was_saved_here() {
        let files = vec![PathBuf::from("/home/ada/Downloads/a.jpg"), PathBuf::from("/home/ada/Downloads/b.jpg")];
        let id = remember(files.clone());
        assert_eq!(remembered(&json!(id)).unwrap(), files);
        for forged in [json!(id + 1_000_000), json!("/etc/passwd"), json!([r"\\host\share\a.jpg"]), Value::Null] {
            assert!(remembered(&forged).is_err(), "{forged}");
        }
        for _ in 0..=SAVED_KEPT {
            remember(Vec::new());
        }
        assert!(remembered(&json!(id)).is_err());
    }

    #[test]
    #[cfg(any(target_os = "linux", windows))]
    fn a_download_gets_a_name_nothing_has() {
        let folder = folder("free");
        assert_eq!(free_name(&folder, "../photo.jpg"), folder.join("photo.jpg"));
        std::fs::write(folder.join("photo.jpg"), "").unwrap();
        std::fs::write(folder.join("photo (1).jpg"), "").unwrap();
        assert_eq!(free_name(&folder, "photo.jpg"), folder.join("photo (2).jpg"));
        assert_eq!(free_name(&folder, "a\u{202e}gpj.exe"), folder.join("a_gpj.exe"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_dragged_file_replaces_the_copy_before_it_unless_that_is_still_arriving() {
        let folder = folder("replacing");
        std::fs::write(folder.join("doc.pdf"), "old").unwrap();
        let place = Place::replacing(&folder, "doc.pdf");
        assert_eq!(target(&place), "doc.pdf");
        assert_eq!(target(&Place::replacing(&folder, "doc.pdf")), "doc (1).pdf");
        std::fs::write(place.partial(), "new").unwrap();
        let saved = async_runtime::block_on(place.keep()).unwrap();
        assert_eq!(std::fs::read_to_string(saved).unwrap(), "new");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_file_from_the_phone_carries_the_download_mark() {
        let folder = folder("mark");
        let place = Place::new(&folder, "setup.exe");
        std::fs::write(place.partial(), "MZ").unwrap();
        let saved = async_runtime::block_on(place.keep()).unwrap();
        let mark = std::fs::read_to_string(format!("{}:Zone.Identifier", saved.display())).unwrap();
        assert!(mark.contains("ZoneId=3"), "{mark}");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
