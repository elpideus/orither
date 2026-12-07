//! Orither's own WhatsApp client, the opt-in one: WhatsApp as a linked device,
//! through the helper program `orither-whatsapp` (see [`helper`]), with chats
//! drawn by Orither instead of WhatsApp Web. WhatsApp names unofficial apps
//! among the things that can get an account banned, so it is off until the
//! person chooses it in Settings and ticks that they understand; WhatsApp Web
//! stays the default. While it is on, WhatsApp Web never starts.
//!
//! Its folder (`whatsapp-client` under the app's data) holds WhatsApp's keys,
//! readable by the person's user only, and the chats kept (see [`store`]). The
//! files messages carry, and people's pictures, are fetched when shown and kept
//! in the same name under the cache.

pub mod helper;
mod store;

use std::{
    collections::HashSet,
    fs,
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Semaphore, mpsc, oneshot};

use helper::{Order, Way};
use store::{Line, Me, Store};

/// How long the list waits to hear of more changes before it is told, as the
/// history at linking comes as thousands of lines at once.
const TELL_AFTER: Duration = Duration::from_millis(250);
/// How long changes wait before they are written.
const KEEP_AFTER: Duration = Duration::from_secs(2);
const ASK_WITHIN: Duration = Duration::from_secs(45);
/// Sending a file uploads it first.
const SEND_WITHIN: Duration = Duration::from_secs(300);
const FETCH_WITHIN: Duration = Duration::from_secs(300);
/// How long a person's picture is kept before it is asked for again.
const PICTURE_KEPT: Duration = Duration::from_secs(24 * 60 * 60);
/// The largest file WhatsApp takes.
const LARGEST: u64 = 100 * 1024 * 1024;
/// A file sent is kept to show it, up to this size, without fetching it back.
const KEPT_SENT: u64 = 16 * 1024 * 1024;
/// How many messages a conversation gets at a time.
const PAGE: usize = 60;
/// How long the helper waits after it stops by itself before it starts again,
/// at first and at most.
const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_MOST: Duration = Duration::from_secs(120);

/// Which WhatsApp the WhatsApp page is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Web,
    Native,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub mode: Mode,
    /// Whether the person ticked that they understand the account may be banned.
    #[serde(default)]
    pub understood: bool,
    /// Whether people see that their messages were read, as WhatsApp's apps say.
    #[serde(default = "yes")]
    pub receipts: bool,
    #[serde(default = "yes")]
    pub notify: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { mode: Mode::Web, understood: false, receipts: true, notify: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// The helper is not running.
    Off,
    /// Waiting for the phone: a QR code to scan, or a code to type.
    Linking,
    Connecting,
    Online,
    /// Linking stopped, and why is in `error`.
    Failed,
}

/// A desktop notification for a new message.
pub struct Note {
    pub chat: String,
    pub title: String,
    pub text: String,
    /// The person's or the group's picture, where one is kept.
    pub picture: Option<PathBuf>,
}

/// What the client reaches beyond itself: the window, and the desktop.
pub trait Outside: Send + Sync + 'static {
    /// Tells the UI, as the WhatsApp feature.
    fn tell(&self, method: &str, body: Value);
    fn notify(&self, note: Note);
    /// Takes a chat's notification away, as it was read.
    fn unnotify(&self, chat: &str);
    /// The client was chosen: WhatsApp Web stops.
    fn went_native(&self);
}

struct Inner {
    settings: Settings,
    state: State,
    /// What linking waits for: `{"kind":"qr"|"pair_code","code":…}`.
    step: Option<Value>,
    error: Option<String>,
    /// The running helper's way in.
    orders: Option<mpsc::Sender<Order>>,
    /// Which start of the helper is the current one.
    run: u64,
    /// Starts that ended by themselves in a row, for how long to wait.
    failures: u32,
    unlinking: bool,
    /// The chat the window shows, while it is in front.
    viewing: Option<String>,
    pending: HashSet<String>,
    telling: bool,
    keeping: bool,
}

pub struct Client {
    folder: PathBuf,
    cache: PathBuf,
    settings_file: PathBuf,
    way: Way,
    outside: Arc<dyn Outside>,
    inner: Mutex<Inner>,
    store: Mutex<Store>,
    /// A few pictures and files are fetched at a time.
    fetching: Semaphore,
    /// Held while a helper runs, so that the next waits for it to end: two on
    /// one store at once could each find it locked.
    running: tokio::sync::Mutex<()>,
}

fn now() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn spawn(work: impl Future<Output = ()> + Send + 'static) {
    tauri::async_runtime::spawn(work);
}

/// A name for a file that holds what an id names.
fn hashed(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex()[..24].to_owned()
}

/// What kind of message a file goes as, and its type, by its name.
fn kind_of(path: &Path) -> (&'static str, &'static str) {
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "jpg" | "jpeg" => ("image", "image/jpeg"),
        "png" => ("image", "image/png"),
        "webp" => ("image", "image/webp"),
        "mp4" | "m4v" => ("video", "video/mp4"),
        "3gp" => ("video", "video/3gpp"),
        "ogg" | "opus" => ("audio", "audio/ogg; codecs=opus"),
        "mp3" => ("audio", "audio/mpeg"),
        "m4a" => ("audio", "audio/mp4"),
        "aac" => ("audio", "audio/aac"),
        "pdf" => ("document", "application/pdf"),
        "txt" => ("document", "text/plain"),
        "zip" => ("document", "application/zip"),
        "doc" => ("document", "application/msword"),
        "docx" => ("document", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
        "xls" => ("document", "application/vnd.ms-excel"),
        "xlsx" => ("document", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        "ppt" => ("document", "application/vnd.ms-powerpoint"),
        "pptx" => ("document", "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
        _ => ("document", "application/octet-stream"),
    }
}

/// The end a file of this type takes.
fn extension_of(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or_default().trim() {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "video/mp4" => "mp4",
        "audio/ogg" => "ogg",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "application/pdf" => "pdf",
        _ => "bin",
    }
}

/// Deletes a folder, again for a little while if a program still holds a file
/// in it, as Windows refuses then.
async fn remove(folder: &Path) {
    for _ in 0..10 {
        match fs::remove_dir_all(folder) {
            Ok(()) => return,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => tokio::time::sleep(Duration::from_millis(500)).await,
        }
    }
    if let Err(err) = fs::remove_dir_all(folder) {
        tracing::warn!("removing {}: {err}", folder.display());
    }
}

impl Client {
    pub fn new(
        folder: PathBuf,
        cache: PathBuf,
        settings_file: PathBuf,
        way: Way,
        outside: Arc<dyn Outside>,
    ) -> Arc<Self> {
        let settings: Settings =
            fs::read(&settings_file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        let store = Store::open(folder.clone());
        let inner = Inner {
            settings,
            state: State::Off,
            step: None,
            error: None,
            orders: None,
            run: 0,
            failures: 0,
            unlinking: false,
            viewing: None,
            pending: HashSet::new(),
            telling: false,
            keeping: false,
        };
        Arc::new(Self {
            folder,
            cache,
            settings_file,
            way,
            outside,
            inner: Mutex::new(inner),
            store: Mutex::new(store),
            fetching: Semaphore::new(3),
            running: tokio::sync::Mutex::new(()),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Connects, as Orither starts, if the client is on and linked.
    pub fn start(self: &Arc<Self>) {
        if self.native() && self.linked() {
            self.run_helper(None);
        }
    }

    /// Whether the client is chosen over WhatsApp Web.
    pub fn native(&self) -> bool {
        self.lock().settings.mode == Mode::Native
    }

    pub fn linked(&self) -> bool {
        self.store().linked()
    }

    /// Whether it is on and linked, so that it tells of new messages.
    pub fn active(&self) -> bool {
        self.native() && self.linked()
    }

    pub fn status(&self) -> Value {
        let (linked, me, unread) = {
            let store = self.store();
            (store.linked(), store.me.clone(), store.total_unread())
        };
        let inner = self.lock();
        let s = &inner.settings;
        json!({
            "mode": s.mode, "understood": s.understood, "receipts": s.receipts, "notify": s.notify,
            "state": inner.state, "step": inner.step, "error": inner.error, "linked": linked, "me": me,
            "unread": unread, "missing": self.way.is_missing(),
        })
    }

    fn tell_status(&self) {
        self.outside.tell("client", self.status());
    }

    fn save_settings(&self, change: impl FnOnce(&mut Settings)) {
        let settings = {
            let mut inner = self.lock();
            change(&mut inner.settings);
            inner.settings.clone()
        };
        let saved = self.settings_file.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| {
            fs::write(&self.settings_file, serde_json::to_vec(&settings).map_err(std::io::Error::other)?)
        });
        if let Err(err) = saved {
            tracing::warn!("keeping WhatsApp's settings: {err}");
        }
    }

    /// Starts the helper: it links, or connects once linked.
    fn run_helper(self: &Arc<Self>, phone: Option<String>) {
        let (orders_tx, orders) = mpsc::channel(64);
        let linked = self.linked();
        let run = {
            let mut inner = self.lock();
            inner.run += 1;
            inner.orders = Some(orders_tx);
            inner.state = if linked { State::Connecting } else { State::Linking };
            inner.step = None;
            inner.error = None;
            inner.run
        };
        if let Err(err) = fs::create_dir_all(&self.folder) {
            tracing::warn!("making WhatsApp's folder: {err}");
        }
        // WhatsApp's keys are for the person's user only.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.folder, fs::Permissions::from_mode(0o700));
        }
        self.tell_status();
        let client = self.clone();
        spawn(async move { client.helper_run(run, phone, orders).await });
    }

    async fn helper_run(self: Arc<Self>, run: u64, phone: Option<String>, orders: mpsc::Receiver<Order>) {
        let running = self.running.lock().await;
        if self.lock().run != run {
            return;
        }
        let started = Instant::now();
        let (heard_tx, mut heard) = mpsc::channel(512);
        let talking = tokio::spawn(self.way.clone().run(self.folder.clone(), phone, heard_tx, orders));
        while let Some(event) = heard.recv().await {
            // What a helper being stopped still says belongs to no one.
            if self.lock().run == run {
                self.heard(event);
            }
        }
        let ended = talking.await.unwrap_or_else(|err| Err(anyhow!("{err}")));
        drop(running);
        let linked = self.linked();
        let wait = {
            let mut inner = self.lock();
            if inner.run != run || inner.unlinking {
                return;
            }
            let why = ended.err().map_or_else(|| "WhatsApp's helper stopped".to_owned(), |err| format!("{err:#}"));
            tracing::warn!("WhatsApp: {why}");
            inner.orders = None;
            inner.error = Some(why);
            inner.step = None;
            if !linked {
                inner.state = State::Failed;
                None
            } else {
                inner.state = State::Connecting;
                if started.elapsed() > Duration::from_secs(60) {
                    inner.failures = 0;
                }
                inner.failures += 1;
                Some((RETRY_FIRST * 2u32.saturating_pow(inner.failures - 1)).min(RETRY_MOST))
            }
        };
        self.tell_status();
        if let Some(wait) = wait {
            tokio::time::sleep(wait).await;
            let again = self.lock().run == run;
            if again && self.native() {
                self.run_helper(None);
            }
        }
    }

    /// Stops the helper, which keeps the link.
    fn stop_helper(&self) {
        let mut inner = self.lock();
        inner.run += 1;
        // Its input closes as the last way in goes, and it ends.
        inner.orders = None;
        inner.state = State::Off;
        inner.step = None;
    }

    fn heard(self: &Arc<Self>, v: Value) {
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        match v["event"].as_str().unwrap_or_default() {
            "qr" | "pair_code" => {
                {
                    let mut inner = self.lock();
                    inner.state = State::Linking;
                    inner.step = Some(json!({ "kind": v["event"], "code": v["code"] }));
                }
                self.tell_status();
            }
            "linked" => {
                {
                    let mut store = self.store();
                    store.set_me(Me { id: text("id"), name: text("name"), phone: text("phone") });
                    // At once, so that Orither knows it is linked if it stops now.
                    store.flush();
                }
                {
                    let mut inner = self.lock();
                    inner.state = State::Online;
                    inner.step = None;
                    inner.error = None;
                }
                self.tell_status();
            }
            "gone" => {
                let why = v["why"].as_str().unwrap_or("WhatsApp unlinked Orither.").to_owned();
                self.forget();
                let unlinking = {
                    let mut inner = self.lock();
                    inner.run += 1;
                    inner.orders = None;
                    inner.state = State::Off;
                    inner.step = None;
                    inner.error = (!inner.unlinking).then_some(why);
                    inner.unlinking
                };
                if !unlinking {
                    let client = self.clone();
                    spawn(async move { client.remove_files().await });
                }
                self.tell_status();
            }
            "typing" => {
                let chat = self.store().resolve(&text("chat"));
                self.outside.tell("typing", json!({ "chat": chat, "from_id": v["from_id"], "state": v["state"] }));
            }
            "picture" => {
                let id = text("id");
                let _ = fs::remove_file(self.picture_path(&id));
                self.outside.tell("picture", json!({ "id": self.store().resolve(&id) }));
            }
            _ => {
                let applied = self.store().apply(&v);
                if let Some(chat) = &applied.read {
                    self.outside.unnotify(chat);
                }
                if let Some((chat, id)) = &applied.new {
                    self.tell_of(chat, id);
                }
                self.changed(applied.changed);
            }
        }
    }

    /// Tells the window which chats changed, a moment later, and keeps them.
    fn changed(self: &Arc<Self>, chats: Vec<String>) {
        if chats.is_empty() {
            return;
        }
        let tell = {
            let mut inner = self.lock();
            inner.pending.extend(chats);
            !std::mem::replace(&mut inner.telling, true)
        };
        if tell {
            let client = self.clone();
            spawn(async move {
                tokio::time::sleep(TELL_AFTER).await;
                let chats: Vec<String> = {
                    let mut inner = client.lock();
                    inner.telling = false;
                    inner.pending.drain().collect()
                };
                let unread = client.store().total_unread();
                client.outside.tell("updated", json!({ "chats": chats, "unread": unread }));
            });
        }
        let keep = !std::mem::replace(&mut self.lock().keeping, true);
        if keep {
            let client = self.clone();
            spawn(async move {
                tokio::time::sleep(KEEP_AFTER).await;
                client.lock().keeping = false;
                client.store().flush();
            });
        }
    }

    /// A desktop notification for a new message, unless its chat is muted or
    /// in front of the person.
    fn tell_of(&self, chat: &str, id: &str) {
        let (notify, viewing) = {
            let inner = self.lock();
            (inner.settings.notify && inner.settings.mode == Mode::Native, inner.viewing.clone())
        };
        if !notify || viewing.as_deref() == Some(chat) {
            return;
        }
        let note = {
            let mut store = self.store();
            let Some(kept) = store.chat(chat).cloned() else { return };
            if kept.muted(now()) {
                return;
            }
            let Some(line) = store.line(chat, id) else { return };
            let title = store.title(&kept);
            let text =
                if kept.kind == "group" { format!("{}: {}", store.sender(&line), line.said()) } else { line.said() };
            Note { chat: chat.to_owned(), title, text, picture: None }
        };
        let picture = self.picture_path(chat);
        let kept = fs::metadata(&picture).is_ok_and(|meta| meta.len() > 0);
        self.outside.notify(Note { picture: kept.then_some(picture), ..note });
    }

    /// Forgets the account here: what was kept goes from memory at once.
    fn forget(&self) {
        self.store().clear();
        self.outside.tell("updated", json!({ "chats": [], "all": true, "unread": 0 }));
    }

    async fn remove_files(&self) {
        remove(&self.folder).await;
        remove(&self.cache).await;
    }

    async fn ask_within(&self, what: Value, within: Duration) -> Result<Value> {
        let orders = self.lock().orders.clone().context("WhatsApp is not connected")?;
        let (done, answer) = oneshot::channel();
        orders.send(Order::Ask { what, done }).await.map_err(|_| anyhow!("WhatsApp's helper stopped"))?;
        tokio::time::timeout(within, answer)
            .await
            .context("WhatsApp took too long to answer")?
            .context("WhatsApp's helper stopped")?
    }

    async fn ask(&self, what: Value) -> Result<Value> {
        self.ask_within(what, ASK_WITHIN).await
    }

    /// The person chose which WhatsApp the page is. The client needs the tick
    /// that they understand the risk; chosen, it links, or connects.
    pub fn choose(self: &Arc<Self>, native: bool, understood: bool) -> Result<()> {
        if native {
            if !understood && !self.lock().settings.understood {
                bail!("Tick that you understand the risk first");
            }
            if self.way.is_missing() {
                bail!("This copy of Orither has no WhatsApp client ({} is missing)", helper::NAME);
            }
            self.save_settings(|s| {
                s.mode = Mode::Native;
                s.understood = true;
            });
            self.outside.went_native();
            if self.lock().orders.is_none() {
                self.run_helper(None);
            }
        } else {
            self.save_settings(|s| s.mode = Mode::Web);
            self.stop_helper();
            self.lock().error = None;
            // Linking that was under way leaves nothing behind.
            if !self.linked() {
                let client = self.clone();
                spawn(async move { client.remove_files().await });
            }
        }
        self.tell_status();
        Ok(())
    }

    /// Links anew: by a QR code, or by a code typed on the phone when `phone`
    /// gives its number.
    pub fn link(self: &Arc<Self>, phone: Option<&str>) -> Result<()> {
        ensure!(self.native(), "Choose Orither's own client in Settings first");
        ensure!(!self.linked(), "Orither is linked already");
        let phone: Option<String> = phone.map(|phone| phone.chars().filter(char::is_ascii_digit).collect());
        if let Some(phone) = &phone {
            ensure!((7..=15).contains(&phone.len()), "Type the number with its country code, as +39 333 123 4567");
        }
        self.stop_helper();
        self.run_helper(phone);
        Ok(())
    }

    /// Stops linking.
    pub async fn cancel(self: &Arc<Self>) {
        if self.linked() {
            return;
        }
        self.stop_helper();
        self.lock().error = None;
        self.tell_status();
        self.remove_files().await;
    }

    /// Removes Orither from the phone's linked devices, then forgets the account
    /// here, and WhatsApp Web is the page again. Says whether the helper said it
    /// was unlinked.
    pub async fn unlink(self: &Arc<Self>) -> Result<Value> {
        let mut confirmed = false;
        if self.linked() {
            self.lock().unlinking = true;
            if self.lock().orders.is_none() {
                self.run_helper(None);
            }
            let orders = self.lock().orders.clone();
            if let Some(orders) = orders {
                let (done, signed) = oneshot::channel();
                if orders.send(Order::SignOut { done }).await.is_ok() {
                    confirmed = tokio::time::timeout(Duration::from_secs(20), signed)
                        .await
                        .is_ok_and(|said| said.unwrap_or(false));
                }
            }
        }
        self.stop_helper();
        self.forget();
        self.remove_files().await;
        self.save_settings(|s| s.mode = Mode::Web);
        {
            let mut inner = self.lock();
            inner.unlinking = false;
            inner.error = None;
        }
        self.tell_status();
        Ok(json!({ "confirmed": confirmed }))
    }

    pub fn options(&self, receipts: Option<bool>, notify: Option<bool>) {
        self.save_settings(|s| {
            if let Some(receipts) = receipts {
                s.receipts = receipts;
            }
            if let Some(notify) = notify {
                s.notify = notify;
            }
        });
        self.tell_status();
    }

    pub fn list(&self) -> Value {
        json!({ "chats": self.store().list(now()) })
    }

    pub fn messages(&self, chat: &str, before: Option<&str>) -> Value {
        json!(self.store().view(chat, before, PAGE))
    }

    /// Sends words, a file with a caption, or either in answer to a message.
    pub async fn send(
        self: &Arc<Self>,
        chat: &str,
        text: &str,
        quote: Option<&str>,
        file: Option<&Path>,
    ) -> Result<Value> {
        let chat = self.store().resolve(chat);
        ensure!(self.store().chat(&chat).is_some(), "That chat is not here");
        let text = text.trim_end();
        ensure!(!text.trim().is_empty() || file.is_some(), "Nothing to send");
        let mut order = json!({ "do": "send", "chat": chat, "text": text });
        if let Some(quote) = quote {
            let line = self.store().line(&chat, quote).context("The message you answer is gone")?;
            order["quote"] = json!({ "id": line.id, "from_id": line.from_id, "mine": line.mine, "raw": line.raw });
        }
        let mut size = 0;
        if let Some(path) = file {
            size = fs::metadata(path).with_context(|| format!("{} cannot be read", path.display()))?.len();
            ensure!(size <= LARGEST, "WhatsApp takes files up to 100 MB");
            let (kind, mime) = kind_of(path);
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
            order["file"] = json!({ "path": path, "kind": kind, "mime": mime, "name": name });
        }
        let answer = self.ask_within(order, SEND_WITHIN).await?;
        let mut line = Line::from_event(&answer["line"]);
        ensure!(!line.id.is_empty(), "WhatsApp did not say it was sent");
        line.mine = true;
        if line.at == 0 {
            line.at = now();
        }
        // What was sent shows from here, without fetching it back.
        if let (Some(path), Some(media)) = (file, &line.media)
            && size <= KEPT_SENT
        {
            let kept = self.file_path(&chat, &line.id, media);
            if let Err(err) =
                fs::create_dir_all(kept.parent().unwrap_or(&self.cache)).and_then(|()| fs::copy(path, &kept))
            {
                tracing::debug!("keeping a file sent: {err}");
            }
        }
        let id = line.id.clone();
        self.store().add_mine(&chat, line);
        self.changed(vec![chat]);
        Ok(json!({ "id": id }))
    }

    /// The chat was read here: its count goes, and, as WhatsApp's apps do, the
    /// people who wrote are told, unless read receipts are off; either way it
    /// is read on the person's other devices too.
    pub async fn read(self: &Arc<Self>, chat: &str) -> Result<()> {
        let chat = self.store().resolve(chat);
        let Some(waiting) = self.store().mark_read(&chat) else { return Ok(()) };
        self.outside.unnotify(&chat);
        self.changed(vec![chat.clone()]);
        let (connected, receipts) = {
            let inner = self.lock();
            (inner.orders.is_some(), inner.settings.receipts)
        };
        if !connected {
            return Ok(());
        }
        let order = if receipts && !waiting.is_empty() {
            let messages: Vec<Value> = waiting.iter().map(|(id, from)| json!({ "id": id, "from_id": from })).collect();
            json!({ "do": "read", "chat": chat, "messages": messages })
        } else {
            json!({ "do": "chat_set", "chat": chat, "marked": false })
        };
        if let Err(err) = self.ask(order).await {
            tracing::warn!("reading a WhatsApp chat: {err:#}");
        }
        Ok(())
    }

    /// The chat the window shows while it is in front, or none.
    pub fn viewing(&self, chat: Option<String>) {
        let chat = chat.map(|chat| self.store().resolve(&chat));
        if let Some(chat) = &chat {
            self.outside.unnotify(chat);
        }
        self.lock().viewing = chat;
    }

    /// The chat a notification from the phone is about, kept here.
    pub fn find(&self, id: Option<&str>, title: &str, same: impl Fn(&str, &str) -> bool) -> Option<String> {
        self.store().find(id, title, same)
    }

    fn picture_path(&self, id: &str) -> PathBuf {
        self.cache.join("pictures").join(hashed(id))
    }

    /// Someone's picture, or a group's, kept for a day; none when they have none
    /// or show it to nobody.
    pub async fn picture(&self, id: &str) -> Result<Option<PathBuf>> {
        let id = self.store().resolve(id);
        let path = self.picture_path(&id);
        let fresh = |path: &Path| {
            let meta = fs::metadata(path).ok()?;
            let age = meta.modified().ok()?.elapsed().unwrap_or_default();
            (age < PICTURE_KEPT).then_some(meta.len() > 0)
        };
        if let Some(some) = fresh(&path) {
            return Ok(some.then_some(path));
        }
        let _turn = self.fetching.acquire().await?;
        if let Some(some) = fresh(&path) {
            return Ok(some.then_some(path));
        }
        let answer = self.ask(json!({ "do": "picture", "id": id })).await?;
        fs::create_dir_all(path.parent().unwrap_or(&self.cache))?;
        let Some(url) = answer["url"].as_str() else {
            // None to show: asked for again tomorrow.
            fs::write(&path, b"")?;
            return Ok(None);
        };
        crate::features::setup::install_crypto();
        let http = reqwest::Client::builder().timeout(Duration::from_secs(30)).build()?;
        let bytes = http.get(url).send().await?.error_for_status()?.bytes().await?;
        fs::write(&path, &bytes)?;
        Ok(Some(path))
    }

    fn file_path(&self, chat: &str, id: &str, media: &Value) -> PathBuf {
        let extension = media["mime"].as_str().map_or("bin", extension_of);
        self.cache.join("files").join(format!("{}.{extension}", hashed(&format!("{chat}/{id}"))))
    }

    /// The name a message's file is saved under.
    pub fn file_name(&self, chat: &str, id: &str) -> Option<String> {
        let line = self.store().line(chat, id)?;
        let media = line.media?;
        if let Some(name) = media["name"].as_str().filter(|name| !name.is_empty()) {
            return Some(name.to_owned());
        }
        let kind = media["kind"].as_str().unwrap_or("file");
        let extension = media["mime"].as_str().map_or("bin", extension_of);
        Some(format!("WhatsApp {kind} {}.{extension}", line.id))
    }

    /// The file a message carries, fetched through the helper the first time,
    /// with its type.
    pub async fn file(&self, chat: &str, id: &str) -> Result<(PathBuf, Option<String>)> {
        let chat = self.store().resolve(chat);
        let line = self.store().line(&chat, id).context("That message is gone")?;
        let media = line.media.clone().context("That message carries no file")?;
        let mime = media["mime"].as_str().map(|mime| mime.split(';').next().unwrap_or(mime).trim().to_owned());
        let path = self.file_path(&chat, id, &media);
        let here = |path: &Path| fs::metadata(path).is_ok_and(|meta| meta.len() > 0);
        if here(&path) {
            return Ok((path, mime));
        }
        let raw = line.raw.context("Open this one on your phone: Orither did not keep what fetching it needs")?;
        let _turn = self.fetching.acquire().await?;
        if here(&path) {
            return Ok((path, mime));
        }
        fs::create_dir_all(path.parent().unwrap_or(&self.cache))?;
        let part = path.with_extension("part");
        let order = json!({ "do": "download", "raw": raw, "path": part, "chat": chat, "id": id, "from_id": line.from_id, "mine": line.mine });
        self.ask_within(order, FETCH_WITHIN).await?;
        fs::rename(&part, &path)?;
        Ok((path, mime))
    }

    /// Orither quits: what changed is kept, and the helper ends.
    pub fn stopping(&self) {
        self.store().flush();
        self.stop_helper();
    }
}

#[cfg(test)]
mod tests;
