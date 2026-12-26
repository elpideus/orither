//! One clipboard across both devices. A thread owns the computer's clipboard
//! and looks at it every moment while the phone in focus shares it, because few desktops can
//! announce a change. With sharing off or that phone away it leaves it alone. What any other
//! phone copies comes here too, but what is copied here goes to no other.

#[cfg(any(windows, test))]
mod picture;
mod private;

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, anyhow};
use orither_link::{PeerId, Session};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, async_runtime};
use tokio::{
    fs::File,
    sync::{
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
        oneshot,
    },
};

use super::{
    Feature, Phone, kept,
    transfer::{self, UnderWay},
};
use crate::preferences;

const LOOK_EVERY: Duration = Duration::from_millis(500);
/// How often a thread with no phone to share with checks whether one came.
const WAKE_EVERY: Duration = Duration::from_secs(1);
/// Pictures are slow to read, so they get every fourth look.
const LOOKS_PER_PICTURE: u32 = 4;
const HISTORY: usize = 50;
/// Android cannot hold much more than this on its clipboard.
const MAX_TEXT: usize = 512 * 1024;
/// Files go to the other device as they are copied, whether they are pasted there or not. More than
/// this only goes when somebody sends it.
const MAX_FILES: u64 = 256 * 1024 * 1024;
const ENABLED: &str = "clipboard-enabled";
/// What the phone calls a picture that was copied here.
const PICTURE: &str = "Copied picture.png";

#[derive(Clone, Debug, PartialEq, Eq)]
enum Content {
    Nothing,
    Text(String),
    Files(Vec<PathBuf>),
    /// Stands for a picture that was saved as the file in [`Content::Files`].
    Picture(blake3::Hash),
}

enum Write {
    Text(String),
    Files(Vec<PathBuf>),
}

#[derive(Clone, Serialize)]
struct Clip {
    id: u64,
    text: Option<String>,
    files: Vec<String>,
    from: &'static str,
    time: u64,
}

#[derive(Deserialize)]
struct Change {
    text: Option<String>,
    #[serde(default)]
    files: Vec<RemoteFile>,
    /// Android marks it as a password or the like. It can be pasted here, and shows nowhere.
    #[serde(default)]
    sensitive: bool,
}

impl Change {
    /// What the list of what was copied shows of this: its text and the files' names, or nothing.
    fn listed(&self) -> Option<(Option<String>, Vec<String>)> {
        (!self.sensitive).then(|| (self.text.clone(), self.files.iter().map(|file| file.name.clone()).collect()))
    }
}

#[derive(Deserialize)]
struct RemoteFile {
    uri: String,
    name: String,
    size: Option<u64>,
}

/// Where in the cache copied files are: each lot from the phone in a folder of its own, and beside them
/// the last picture for the phone.
fn cache(app: &AppHandle) -> Result<PathBuf> {
    Ok(app.path().app_cache_dir()?.join("clipboard"))
}

/// Saves a picture from the clipboard, since the phone takes files.
fn save_picture(picture: &arboard::ImageData<'_>, folder: &Path) -> Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let path = folder.join(PICTURE);
    let file = fs::File::create(&path)?;
    let mut encoder = png::Encoder::new(file, picture.width as u32, picture.height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&picture.bytes)?;
    Ok(path)
}

/// What the thread that owns the clipboard is asked for.
enum Wish {
    /// `private` for what no clipboard manager may keep.
    Write { what: Write, private: bool },
    /// The words on it, for Paste in a menu of Orither's own window.
    Text(oneshot::Sender<String>),
}

struct System {
    clipboard: arboard::Clipboard,
    pictures: PathBuf,
    looks: u32,
    /// The clipboard's number at the last look. Windows counts its changes.
    #[cfg(windows)]
    looked_at: Option<std::num::NonZeroU32>,
}

impl System {
    fn apply(&mut self, what: Write, private: bool) -> Result<(), arboard::Error> {
        match what {
            Write::Text(text) => self.set(private).text(text),
            Write::Files(files) => {
                // Only the file itself can be marked, not its picture.
                #[cfg(windows)]
                if !private
                    && let [file] = files.as_slice()
                    && picture::is_picture(file)
                {
                    match picture::put(file) {
                        Ok(()) => return Ok(()),
                        Err(err) => tracing::debug!("pasting {} as a picture: {err:#}", file.display()),
                    }
                }
                self.set(private).file_list(&files)
            }
        }
    }

    fn set(&mut self, private: bool) -> arboard::Set<'_> {
        let set = self.clipboard.set();
        if private { private::mark(set) } else { set }
    }

    /// What is on the clipboard, or `None` while another program holds it.
    fn read(&mut self) -> Option<Content> {
        let held = |err: &arboard::Error| matches!(err, arboard::Error::ClipboardOccupied);
        match self.clipboard.get().file_list() {
            Ok(files) if !files.is_empty() => return Some(Content::Files(files)),
            Err(err) if held(&err) => return None,
            _ => {}
        }
        match self.clipboard.get_text() {
            Ok(text) if !text.is_empty() => return Some(Content::Text(text)),
            Err(err) if held(&err) => return None,
            _ => {}
        }
        // Where changes are not counted, a picture, slow to read, gets only every fourth look.
        if !cfg!(windows) {
            self.looks = (self.looks + 1) % LOOKS_PER_PICTURE;
            if self.looks != 0 {
                return Some(Content::Nothing);
            }
        }
        match self.clipboard.get_image() {
            Ok(picture) => Some(Content::Picture(blake3::hash(&picture.bytes))),
            Err(err) if held(&err) => None,
            Err(_) => Some(Content::Nothing),
        }
    }

    /// Reads the clipboard if it may have changed since the last look. Windows numbers every
    /// change, which saves opening it, and making its owner render what it holds, for nothing.
    fn look(&mut self) -> Option<Content> {
        #[cfg(windows)]
        let number = clipboard_win::raw::seq_num();
        #[cfg(windows)]
        if number.is_some() && number == self.looked_at {
            return None;
        }
        let content = self.read()?;
        #[cfg(windows)]
        {
            self.looked_at = number;
        }
        Some(content)
    }

    /// Makes the next look read the clipboard, changed or not.
    fn forget(&mut self) {
        #[cfg(windows)]
        {
            self.looked_at = None;
        }
    }

    /// Follows the clipboard while `sharing`, reporting what the user copies but not
    /// what the phone puts there, and not what was already there when sharing began.
    fn watch(mut self, wishes: Receiver<Wish>, changes: UnboundedSender<Content>, sharing: Arc<AtomicBool>) {
        let mut seen = None;
        loop {
            let shares = sharing.load(Ordering::Relaxed);
            if shares && seen.is_none() {
                self.forget();
                seen = self.look();
            } else if !shares {
                seen = None;
            }
            match wishes.recv_timeout(if shares { LOOK_EVERY } else { WAKE_EVERY }) {
                Ok(Wish::Text(answer)) => {
                    let _ = answer.send(self.clipboard.get_text().unwrap_or_default());
                }
                Ok(Wish::Write { what, private }) => {
                    if let Err(err) = self.apply(what, private) {
                        tracing::warn!("writing the clipboard: {err}");
                    }
                    seen = None;
                }
                Err(RecvTimeoutError::Timeout) if !shares => {}
                Err(RecvTimeoutError::Timeout) => {
                    // Without what was there before, nothing can be told apart yet.
                    let Some(seen) = seen.as_mut() else { continue };
                    let Some(now) = self.look() else { continue };
                    if now == Content::Nothing || now == *seen {
                        continue;
                    }
                    *seen = now.clone();
                    if private::marked() {
                        continue;
                    }
                    let change = match now {
                        Content::Picture(_) => self.picture_file(),
                        change => Some(change),
                    };
                    if let Some(change) = change {
                        let _ = changes.send(change);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn picture_file(&mut self) -> Option<Content> {
        let picture = self.clipboard.get_image().ok()?;
        match save_picture(&picture, &self.pictures) {
            Ok(path) => Some(Content::Files(vec![path])),
            Err(err) => {
                tracing::warn!("saving a copied picture: {err:#}");
                None
            }
        }
    }
}

struct Shared {
    phone: Phone,
    system: Option<Sender<Wish>>,
    enabled: AtomicBool,
    /// Whether the clipboard thread follows the clipboard: sharing is on and the phone in focus is connected.
    sharing: Arc<AtomicBool>,
    history: Mutex<VecDeque<Clip>>,
    next: AtomicU64,
}

impl Shared {
    fn follow(&self) {
        let on = self.enabled.load(Ordering::Relaxed) && self.phone.session().is_ok();
        self.sharing.store(on, Ordering::Relaxed);
    }

    /// Has the phone say what is copied there, or no longer.
    fn ask_to_follow(&self, session: &Session) {
        let _ = session.notify("clipboard", "follow", json!({ "on": self.enabled.load(Ordering::Relaxed) }));
    }

    fn ask(&self, wish: Wish) -> Result<()> {
        let system = self.system.as_ref().ok_or_else(|| anyhow!("this computer's clipboard is out of reach"))?;
        system.send(wish).map_err(|_| anyhow!("this computer's clipboard stopped"))
    }

    fn write(&self, what: Write, private: bool) -> Result<()> {
        self.ask(Wish::Write { what, private })
    }

    async fn text(&self) -> Result<String> {
        let (answer, text) = oneshot::channel();
        self.ask(Wish::Text(answer))?;
        Ok(text.await?)
    }

    fn remember(&self, text: Option<String>, files: Vec<String>, from: &'static str) {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut history = self.history.lock().unwrap();
        history.push_front(Clip { id, text, files, from, time });
        history.truncate(HISTORY);
        drop(history);
        self.phone.tell_ui("clipboard", "changed", Value::Null);
    }

    /// Takes one thing out of the list of what was copied, or all of them. The clipboards keep what they hold.
    fn forget(&self, id: Option<u64>) {
        self.history.lock().unwrap().retain(|clip| id.is_some_and(|id| clip.id != id));
        self.phone.tell_ui("clipboard", "changed", Value::Null);
    }

    /// Says that the files somebody copied stay where they are.
    fn too_large(&self, from: &str) {
        self.phone.tell_ui("clipboard", "too-large", json!({ "from": from }));
    }

    /// Passes on what the user copied here.
    async fn copied(&self, content: Content) -> Result<()> {
        if !self.enabled.load(Ordering::Relaxed) {
            return Ok(());
        }
        match content {
            Content::Text(text) if text.len() <= MAX_TEXT => {
                self.phone.session()?.notify("clipboard", "set", json!({ "text": text }))?;
                self.remember(Some(text), Vec::new(), "computer");
            }
            Content::Files(files) => self.send_files(&files).await?,
            _ => {}
        }
        Ok(())
    }

    async fn send_files(&self, files: &[PathBuf]) -> Result<()> {
        let sizes = files.iter().map(|file| fs::metadata(file).map(|file| (file.is_file(), file.len())));
        let sizes = sizes.collect::<std::io::Result<Vec<_>>>()?;
        let regular: Vec<_> = files.iter().zip(&sizes).filter(|(_, (is_file, _))| *is_file).map(|(file, _)| file).collect();
        let total: u64 = sizes.iter().filter(|(is_file, _)| *is_file).map(|(_, size)| size).sum();
        if regular.is_empty() {
            return Ok(());
        }

        let session = self.phone.session()?;
        if total > MAX_FILES {
            self.too_large("computer");
            return Ok(());
        }
        let answers = transfer::answers(&session).await?;
        let way = UnderWay::new(&self.phone, regular.len() as u64);
        let batch = self.next.fetch_add(1, Ordering::Relaxed).to_string();
        let mut names = Vec::new();
        for (index, file) in regular.iter().enumerate() {
            let name = file.file_name().and_then(|name| name.to_str()).context("a file needs a name")?;
            let mut open = File::open(file).await?;
            let size = open.metadata().await?.len();
            let body = json!({ "name": name, "batch": batch, "count": regular.len(), "last": index + 1 == regular.len(), "size": size });
            let mut progress = way.file(name, index as u64, Some(size));
            // The phone forgets the others when one fails, so none goes after it.
            transfer::send(&session, ("clipboard", "put"), body, &mut open, answers, &way, &mut progress).await?;
            names.push(name.to_owned());
        }
        self.remember(None, names, "computer");
        Ok(())
    }

    /// Takes in what the user copied on this phone.
    async fn arrived(&self, peer: &PeerId, change: Change) -> Result<()> {
        let listed = change.listed();
        if let Some(text) = change.text {
            self.write(Write::Text(text), change.sensitive)?;
            if let Some((text, _)) = listed {
                self.remember(text, Vec::new(), "phone");
            }
            return Ok(());
        }
        let total: u64 = change.files.iter().filter_map(|file| file.size).sum();
        if change.files.is_empty() {
            return Ok(());
        }
        if total > MAX_FILES {
            self.too_large("phone");
            return Ok(());
        }

        let folder = kept::folder(cache(&self.phone.app)?).await?;
        // Another phone may have another file of the same name and address.
        let session = self.phone.session_of(peer)?;
        let count = change.files.len() as u64;
        let way = if change.sensitive { UnderWay::unseen(count) } else { UnderWay::new(&self.phone, count) };
        let mut paths = Vec::new();
        for (index, file) in change.files.iter().enumerate() {
            let name = transfer::file_name(&file.name);
            let source = transfer::Source {
                feature: "clipboard".into(),
                method: "read".into(),
                body: json!({ "uri": file.uri }),
                name: name.clone(),
                size: file.size,
            };
            let copied = transfer::fetch(&session, &source, transfer::Place::new(&folder, &name), &way, index as u64).await?;
            kept::came(&copied);
            paths.push(copied);
        }
        self.write(Write::Files(paths), change.sensitive)?;
        if let Some((_, names)) = listed {
            self.remember(None, names, "phone");
        }
        Ok(())
    }
}

async fn forward(shared: Arc<Shared>, mut changes: UnboundedReceiver<Content>) {
    while let Some(content) = changes.recv().await {
        if let Err(err) = shared.copied(content).await {
            tracing::debug!("sharing the clipboard: {err:#}");
        }
    }
}

pub struct Clipboard {
    shared: Arc<Shared>,
}

impl Clipboard {
    pub fn start(phone: Phone) -> Arc<dyn Feature> {
        let (wishes, wished) = mpsc::channel();
        let (changed, changes) = unbounded_channel();
        let pictures = cache(&phone.app).unwrap_or_default();
        // It went to the phone long ago.
        let _ = fs::remove_file(pictures.join(PICTURE));
        let copied = pictures.clone();
        std::thread::spawn(move || kept::clear(&copied));
        let sharing = Arc::new(AtomicBool::new(false));
        let system = match arboard::Clipboard::new() {
            Ok(clipboard) => {
                let system = System {
                    clipboard,
                    pictures,
                    looks: 0,
                    #[cfg(windows)]
                    looked_at: None,
                };
                let sharing = sharing.clone();
                std::thread::spawn(move || system.watch(wished, changed, sharing));
                Some(wishes)
            }
            Err(err) => {
                tracing::warn!("no clipboard: {err}");
                None
            }
        };
        let enabled = preferences::read(&phone.app, ENABLED).unwrap_or(true);
        let shared = Arc::new(Shared {
            phone,
            system,
            enabled: AtomicBool::new(enabled),
            sharing,
            history: Mutex::default(),
            next: AtomicU64::new(1),
        });
        async_runtime::spawn(forward(shared.clone(), changes));
        Arc::new(Self { shared })
    }

    fn enable(&self, on: bool) -> Result<Value> {
        self.shared.enabled.store(on, Ordering::Relaxed);
        self.shared.follow();
        preferences::write(&self.shared.phone.app, ENABLED, &on);
        let phone = &self.shared.phone;
        for session in phone.node.peers().iter().filter_map(|status| phone.session_of(&status.peer.id).ok()) {
            self.shared.ask_to_follow(&session);
        }
        Ok(Value::Null)
    }
}

fn text_in(body: &Value) -> Result<String> {
    body["text"].as_str().map(str::to_owned).context("no text")
}

#[async_trait::async_trait]
impl Feature for Clipboard {
    fn id(&self) -> &'static str {
        "clipboard"
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        Some(match method {
            "state" => Ok(json!({
                "enabled": self.shared.enabled.load(Ordering::Relaxed),
                "history": *self.shared.history.lock().unwrap(),
            })),
            "enable" => self.enable(body["on"].as_bool().unwrap_or(true)),
            "forget" => {
                self.shared.forget(body["id"].as_u64());
                Ok(Value::Null)
            }
            "text" => self.shared.text().await.map(Value::String),
            "copy" => text_in(body).and_then(|text| self.shared.write(Write::Text(text), false)).map(|()| Value::Null),
            _ => return None,
        })
    }

    fn connected(&self, session: &Session) {
        self.shared.ask_to_follow(session);
        self.shared.follow();
    }

    /// The phone refused, and forgot, what was asked of it while the person had the clipboard off there.
    fn access_changed(&self, peer: &PeerId) {
        if let Ok(session) = self.shared.phone.session_of(peer) {
            self.shared.ask_to_follow(&session);
        }
    }

    fn disconnected(&self, _peer: &PeerId) {
        self.shared.follow();
    }

    fn switched(&self, _session: Option<&Session>) {
        self.shared.follow();
    }

    fn notice(&self, peer: &PeerId, method: &str, body: &Value) -> bool {
        if method != "changed" {
            return false;
        }
        match serde_json::from_value::<Change>(body.clone()) {
            Ok(change) if self.shared.enabled.load(Ordering::Relaxed) => {
                let (shared, peer) = (self.shared.clone(), *peer);
                async_runtime::spawn(async move {
                    let sensitive = change.sensitive;
                    match shared.arrived(&peer, change).await {
                        Ok(()) => {}
                        // Why could name a file.
                        Err(_) if sensitive => tracing::warn!("taking in a sensitive copy from the phone did not work"),
                        Err(err) => tracing::warn!("taking in the phone's clipboard: {err:#}"),
                    }
                });
            }
            Ok(_) => {}
            Err(err) => tracing::warn!("odd clipboard change: {err}"),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(body: Value) -> Change {
        serde_json::from_value(body).unwrap()
    }

    #[test]
    fn what_the_phone_marks_as_sensitive_is_not_listed() {
        let file = json!({ "uri": "content://a/1", "mime": "image/png", "name": "a.png", "size": 3 });
        let text = change(json!({ "text": "a word", "files": [] }));
        assert_eq!(text.listed(), Some((Some("a word".to_owned()), Vec::new())));
        let files = change(json!({ "files": [file], "sensitive": false }));
        assert_eq!(files.listed(), Some((None, vec!["a.png".to_owned()])));

        for secret in [json!({ "text": "a word", "files": [], "sensitive": true }), json!({ "files": [file], "sensitive": true })] {
            assert_eq!(change(secret).listed(), None);
        }
    }
}
