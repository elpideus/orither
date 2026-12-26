//! Orither's own WhatsApp client: WhatsApp as a linked device, through the
//! helper program `orither-whatsapp` (see [`helper`]), with chats drawn by
//! Orither. It is what the WhatsApp page is, unless the person chooses WhatsApp
//! Web. WhatsApp names unofficial apps among the things that can get an account
//! banned, so no helper starts, and nothing reaches WhatsApp, until the person
//! has ticked that they understand. While the client is chosen, WhatsApp Web
//! never starts.
//!
//! Its folder (`whatsapp-client` under the app's data) holds WhatsApp's keys,
//! readable by the person's user only, and the chats kept (see [`store`]). The
//! files messages carry, and people's pictures, are fetched when shown and kept
//! in the same name under the cache.

mod announce;
mod files;
pub mod helper;
mod record;
mod send;
#[cfg(any(test, debug_assertions))]
mod stand_in;
mod store;
#[cfg(all(unix, any(test, debug_assertions)))]
mod tries;

use std::{
    collections::HashMap,
    fs,
    future::Future,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use async_trait::async_trait;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot, watch};

use announce::Announcer;
use files::Files;
pub use files::{Lost, OnPhones};
use helper::{Order, Way};
use record::Recorder;
use send::Queue;
use store::{Lines, Me, Store, Unseen};
pub use store::Want;

/// How long the list waits to hear of more changes before it is told, as the
/// history at linking comes as thousands of lines at once.
const TELL_AFTER: Duration = Duration::from_millis(120);
/// How long changes wait before they are written.
const KEEP_AFTER: Duration = Duration::from_secs(2);
const ASK_WITHIN: Duration = Duration::from_secs(45);
/// How long the helper waits after it stops by itself before it starts again,
/// at first and at most.
const RETRY_FIRST: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 2_000 });
const RETRY_MOST: Duration = Duration::from_secs(120);
/// A helper that ran this long had started well.
const RAN_WELL: Duration = Duration::from_secs(60);
/// How many times in a row the helper may end without a word before it is
/// clear that it cannot start here, and only the person has it tried again.
const STARTS: u32 = 3;
/// How long the first code to link by may take before the person is told that none comes.
const CODE_WITHIN: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 20_000 });
const STOPPED: &str = "Orither's WhatsApp stopped.";
const NO_START: &str = "Orither's WhatsApp could not start on this computer.";
const NO_ANSWER: &str = "WhatsApp does not answer. Check this computer's internet connection.";
/// How often messages whose time is over are looked for.
const DISAPPEAR_EVERY: Duration = Duration::from_secs(30);
/// How many messages a search finds at most, in all and in one chat.
const FOUND: usize = 200;
const FOUND_IN_ONE: usize = 50;

/// Which WhatsApp the WhatsApp page is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Web,
    /// Orither's own client, until the person chooses otherwise.
    #[default]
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
        Self { mode: Mode::Native, understood: false, receipts: true, notify: true }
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
    /// Linking stopped, or WhatsApp ended the session for good, and why is in
    /// `error`: the person starts it again. While it links, `error` says that no code comes.
    Failed,
}

/// A desktop notification for new messages: of one chat, or of several.
pub struct Note {
    pub chat: Option<String>,
    pub title: String,
    pub text: String,
    /// The person's or the group's picture, where one is kept.
    pub picture: Option<PathBuf>,
}

/// What the client reaches beyond itself: the window, and the desktop.
#[async_trait]
pub trait Outside: Send + Sync + 'static {
    /// Tells the UI, as the WhatsApp feature.
    fn tell(&self, method: &str, body: Value);
    fn notify(&self, note: Note);
    /// Takes a chat's notification away, as it was read.
    fn unnotify(&self, chat: &str);
    /// The client was chosen: WhatsApp Web stops.
    fn went_native(&self);
    /// Looks for a file in the storage of the connected phones, and copies it to `to`.
    async fn search_phones(&self, lost: &Lost, to: &Path) -> OnPhones;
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
    /// Whether the person has the WhatsApp page in front of them.
    here: bool,
    /// How many accounts were forgotten since Orither started.
    account: u64,
    pending: HashMap<String, Lines>,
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
    files: Files,
    announcer: Mutex<Announcer>,
    /// Messages on their way: words, and files.
    out: [Mutex<Queue>; 2],
    recorder: Mutex<Option<Recorder>>,
    /// The newest search, which ends the ones before it.
    searching: Mutex<u64>,
    online: watch::Sender<bool>,
    /// Held while a helper runs, so that the next waits for it to end: two on
    /// one store at once could each find it locked.
    running: tokio::sync::Mutex<()>,
    /// How many unread chats the window was last told of. Held while it is told, so that an older
    /// count never comes after a newer one.
    told: Mutex<u32>,
    #[cfg(all(unix, any(test, debug_assertions)))]
    tries: Mutex<tries::Tries>,
}

fn now() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn spawn(work: impl Future<Output = ()> + Send + 'static) {
    tauri::async_runtime::spawn(work);
}

fn base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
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
            here: false,
            account: 0,
            pending: HashMap::new(),
            telling: false,
            keeping: false,
        };
        Arc::new(Self {
            folder,
            files: Files::new(cache.clone()),
            cache,
            settings_file,
            way,
            outside,
            inner: Mutex::new(inner),
            store: Mutex::new(store),
            announcer: Mutex::default(),
            out: Default::default(),
            recorder: Mutex::default(),
            searching: Mutex::new(0),
            online: watch::Sender::new(false),
            running: tokio::sync::Mutex::new(()),
            told: Mutex::new(0),
            #[cfg(all(unix, any(test, debug_assertions)))]
            tries: Mutex::default(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn announcer(&self) -> MutexGuard<'_, Announcer> {
        self.announcer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn queue(&self, heavy: bool) -> MutexGuard<'_, Queue> {
        self.out[usize::from(heavy)].lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Which account this is, as one unlinked and another linked are not the same.
    fn account(&self) -> u64 {
        self.lock().account
    }

    fn is_online(&self) -> bool {
        *self.online.borrow()
    }

    /// Waits for a connection.
    async fn online(&self) {
        let _ = self.online.subscribe().wait_for(|online| *online).await;
    }

    /// Where the client is, told to whoever waits for a connection.
    fn go_to(&self, inner: &mut Inner, state: State) {
        inner.state = state;
        self.online.send_replace(state == State::Online);
    }

    /// Connects, as Orither starts, if the client is on and linked, and from then
    /// on takes away the messages that disappear.
    pub fn start(self: &Arc<Self>) {
        let client = self.clone();
        spawn(async move {
            let mut tick = tokio::time::interval(DISAPPEAR_EVERY);
            loop {
                tick.tick().await;
                client.disappear();
                // A chat that was muted for a while counts again, though nothing happened in it.
                client.tell_count();
            }
        });
        #[cfg(all(unix, any(test, debug_assertions)))]
        if helper::guarded() {
            self.listen_to_tries();
        }
        // The keys may have an account in them though what was kept of its chats is lost: the helper says.
        if self.native() && self.confirmed() && (self.linked() || self.folder.join("whatsapp.db").is_file()) {
            self.run_helper(None);
        }
    }

    /// Whether the WhatsApp page is the client, and not WhatsApp Web.
    pub fn native(&self) -> bool {
        self.lock().settings.mode == Mode::Native
    }

    /// Whether the person said they understand the risk, without which no helper starts. An account
    /// that is linked was linked after they did.
    fn confirmed(&self) -> bool {
        let understood = self.lock().settings.understood;
        understood || self.linked()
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
            (store.linked(), store.me.clone(), store.total_unread(now()))
        };
        let inner = self.lock();
        let s = &inner.settings;
        json!({
            "mode": s.mode, "understood": s.understood, "receipts": s.receipts, "notify": s.notify,
            "state": inner.state, "step": inner.step, "error": inner.error, "linked": linked, "me": me,
            "unread": unread, "missing": self.way.is_missing(),
        })
    }

    /// Tells the window how the client is, and with it how many chats are unread, which the window
    /// has from nowhere else.
    fn tell_status(&self) {
        self.tell_status_now(&mut self.told());
    }

    fn tell_status_now(&self, told: &mut u32) {
        let status = self.status();
        *told = status["unread"].as_u64().and_then(|unread| u32::try_from(unread).ok()).unwrap_or_default();
        self.outside.tell("client", status);
    }

    /// Tells the window how many chats are unread, if that is not what it was told last.
    fn tell_count(&self) {
        let mut told = self.told();
        let unread = self.store().total_unread(now());
        if unread != *told {
            self.tell_status_now(&mut told);
        }
    }

    fn told(&self) -> MutexGuard<'_, u32> {
        self.told.lock().unwrap_or_else(PoisonError::into_inner)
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
            self.go_to(&mut inner, if linked { State::Connecting } else { State::Linking });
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
        if !linked {
            let client = self.clone();
            spawn(async move {
                tokio::time::sleep(CODE_WITHIN).await;
                client.no_code_yet(run);
            });
        }
    }

    /// Says so if this start of the helper still has no code to link by. The helper goes on trying.
    fn no_code_yet(&self, run: u64) {
        {
            let mut inner = self.lock();
            if inner.run != run || inner.state != State::Linking || inner.step.is_some() {
                return;
            }
            inner.error = Some(NO_ANSWER.to_owned());
        }
        self.tell_status();
    }

    async fn helper_run(self: Arc<Self>, run: u64, phone: Option<String>, orders: mpsc::Receiver<Order>) {
        let running = self.running.lock().await;
        if self.lock().run != run {
            return;
        }
        let started = Instant::now();
        let mut connected = false;
        let (heard_tx, mut heard) = mpsc::channel(512);
        let talking = tokio::spawn(self.way.clone().run(self.folder.clone(), phone, heard_tx, orders));
        while let Some(event) = heard.recv().await {
            // The account in its keys is said before it has done anything.
            connected |= event["event"] == "linked";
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
            let ran = started.elapsed();
            let why = ended.err().map_or_else(|| "its output closed".to_owned(), |err| format!("{err:#}"));
            tracing::warn!("WhatsApp's helper ended by itself after {:.1} s: {why}", ran.as_secs_f32());
            inner.orders = None;
            inner.step = None;
            if ran > RAN_WELL {
                inner.failures = 0;
            }
            inner.failures += 1;
            let started = connected || ran > RAN_WELL;
            inner.error = Some(if started { STOPPED } else { NO_START }.to_owned());
            if !linked || (!started && inner.failures >= STARTS) {
                self.go_to(&mut inner, State::Failed);
                None
            } else {
                self.go_to(&mut inner, State::Connecting);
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
        self.go_to(&mut inner, State::Off);
        inner.step = None;
    }

    /// Starts the helper again now, after it failed for good or while it waits
    /// to start by itself.
    pub fn connect(self: &Arc<Self>) {
        let waits = {
            let inner = self.lock();
            inner.state == State::Failed || (inner.state == State::Connecting && inner.orders.is_none())
        };
        if self.native() && waits {
            self.stop_helper();
            self.run_helper(None);
        }
    }

    fn heard(self: &Arc<Self>, v: Value) {
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        match v["event"].as_str().unwrap_or_default() {
            "qr" | "pair_code" => {
                {
                    let mut inner = self.lock();
                    self.go_to(&mut inner, State::Linking);
                    inner.step = Some(json!({ "kind": v["event"], "code": v["code"] }));
                    inner.error = None;
                }
                self.tell_status();
            }
            // The account in the keys, said before there is a connection.
            "account" => {
                self.keep_me(&v);
                self.go_to(&mut self.lock(), State::Connecting);
                self.tell_status();
            }
            "linked" => {
                self.keep_me(&v);
                {
                    let mut inner = self.lock();
                    self.go_to(&mut inner, State::Online);
                    inner.step = None;
                    inner.error = None;
                }
                self.tell_status();
                let client = self.clone();
                spawn(async move { client.back_online().await });
            }
            "connecting" => {
                {
                    let mut inner = self.lock();
                    if inner.state != State::Online {
                        return;
                    }
                    self.go_to(&mut inner, State::Connecting);
                }
                self.tell_status();
            }
            // WhatsApp ended the session, and trying again by itself would only end it again.
            "stopped" => {
                {
                    let mut inner = self.lock();
                    if inner.unlinking {
                        return;
                    }
                    inner.run += 1;
                    inner.orders = None;
                    inner.step = None;
                    inner.error = Some(text("why"));
                    self.go_to(&mut inner, State::Failed);
                }
                tracing::warn!("WhatsApp ended the session: {}", text("why"));
                self.tell_status();
            }
            "gone" => {
                let why = v["why"].as_str().unwrap_or("WhatsApp unlinked Orither.").to_owned();
                self.forget();
                let unlinking = {
                    let mut inner = self.lock();
                    inner.run += 1;
                    inner.orders = None;
                    self.go_to(&mut inner, State::Off);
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
                let (chat, from) = {
                    let store = self.store();
                    (store.resolve(&text("chat")), store.called(&text("from_id")))
                };
                self.outside.tell("typing", json!({ "chat": chat, "from": from, "from_id": v["from_id"], "state": v["state"] }));
            }
            "presence" => {
                let chat = self.store().resolve(&text("id"));
                self.outside.tell("presence", json!({ "chat": chat, "online": v["online"], "last_seen": v["last_seen"] }));
            }
            "picture" => {
                let id = self.store().resolve(&text("id"));
                let _ = fs::remove_file(self.picture_path(&id));
                self.outside.tell("picture", json!({ "id": id }));
            }
            "older" => {
                let chat = self.store().resolve(&text("chat"));
                self.outside.tell("older", json!({ "chat": chat, "came": v["came"] }));
            }
            "caught_up" => self.caught_up(),
            "guard" => {
                tracing::info!("WhatsApp's helper has its guard on: messages go only to the chats on its list");
                #[cfg(all(unix, any(test, debug_assertions)))]
                self.guard_allows(&v);
            }
            "vote" => {
                let client = self.clone();
                spawn(async move {
                    if let Err(err) = client.read_vote(&v).await {
                        tracing::debug!("reading a vote: {err:#}");
                    }
                });
            }
            _ => {
                let applied = self.store().apply(&v);
                if let Some(chat) = &applied.read {
                    self.outside.unnotify(chat);
                }
                if let Some((chat, id)) = &applied.new {
                    self.new_message(chat, id, v["offline"] == true);
                }
                self.changed(applied.changed);
            }
        }
    }

    /// Whose account it is, kept at once, so that Orither knows it is linked if it stops now.
    fn keep_me(&self, v: &Value) {
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        let mut store = self.store();
        store.set_me(Me { id: text("id"), name: text("name"), phone: text("phone") });
        store.flush();
    }

    /// Tells the window which chats changed, a moment later, and keeps them.
    fn changed(self: &Arc<Self>, chats: Vec<(String, Lines)>) {
        if chats.is_empty() {
            return;
        }
        let (tell, keep) = {
            let mut inner = self.lock();
            for (chat, lines) in chats {
                let before = inner.pending.remove(&chat).unwrap_or(Lines::None);
                inner.pending.insert(chat, before.and(lines));
            }
            (!std::mem::replace(&mut inner.telling, true), !std::mem::replace(&mut inner.keeping, true))
        };
        if tell {
            let client = self.clone();
            spawn(async move {
                tokio::time::sleep(TELL_AFTER).await;
                client.tell_changes();
            });
        }
        if keep {
            let client = self.clone();
            spawn(async move {
                tokio::time::sleep(KEEP_AFTER).await;
                client.lock().keeping = false;
                let _ = tokio::task::spawn_blocking(move || client.store().flush()).await;
            });
        }
    }

    fn tell_changes(&self) {
        let pending = {
            let mut inner = self.lock();
            inner.telling = false;
            std::mem::take(&mut inner.pending)
        };
        let chats: Vec<Value> = pending
            .iter()
            .map(|(chat, lines)| match lines {
                Lines::None => json!({ "id": chat, "lines": [] }),
                Lines::These(ids) => json!({ "id": chat, "lines": ids }),
                Lines::All => json!({ "id": chat, "lines": null }),
            })
            .collect();
        self.outside.tell("updated", json!({ "chats": chats }));
        self.tell_count();
    }

    /// Connected again: WhatsApp is told what it could not be meanwhile.
    async fn back_online(self: Arc<Self>) {
        let (here, viewing) = {
            let inner = self.lock();
            (inner.here, inner.viewing.clone())
        };
        if here {
            self.say_here(viewing.as_deref()).await;
        }
        let untold = self.store().untold();
        for (chat, unseen) in untold {
            self.tell_read(&chat, unseen).await;
        }
    }

    /// Forgets the account here: what was kept goes from memory at once.
    fn forget(&self) {
        self.lock().account += 1;
        self.store().clear();
        self.outside.tell("updated", json!({ "chats": [], "all": true }));
    }

    async fn remove_files(&self) {
        remove(&self.folder).await;
        remove(&self.cache).await;
    }

    async fn ask_within(&self, what: Value, within: Duration) -> Result<Value> {
        let orders = self.lock().orders.clone().context("WhatsApp is not connected right now.")?;
        let (done, answer) = oneshot::channel();
        orders.send(Order::Ask { what, done }).await.map_err(|_| anyhow!("WhatsApp's helper stopped"))?;
        // A helper that is stopped ends once the last way in goes, so none is kept while it answers.
        drop(orders);
        tokio::time::timeout(within, answer)
            .await
            .context("WhatsApp took too long to answer. Try again.")?
            .context("WhatsApp's helper stopped")?
    }

    async fn ask(&self, what: Value) -> Result<Value> {
        self.ask_within(what, ASK_WITHIN).await
    }

    /// The person chose which WhatsApp the page is, and with the client whether they ticked that they
    /// understand the risk. Ticked, now or before, the client links, or connects.
    pub fn choose(self: &Arc<Self>, native: bool, understood: bool) -> Result<()> {
        if native {
            if understood && self.way.is_missing() {
                bail!("This copy of Orither has no WhatsApp client ({} is missing)", helper::NAME);
            }
            self.save_settings(|s| {
                s.mode = Mode::Native;
                s.understood |= understood;
            });
            self.outside.went_native();
            if self.confirmed() && !self.way.is_missing() && self.lock().orders.is_none() {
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
        ensure!(self.confirmed(), "Tick that you understand the risk first");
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
    /// here, and the tick with it, so that linking again asks first. Says whether
    /// the helper said it was unlinked.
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
        self.save_settings(|s| s.understood = false);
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

    pub fn messages(&self, chat: &str, want: &Want) -> Value {
        self.store().view(chat, want)
    }

    pub fn about(&self, chat: &str) -> Value {
        self.store().about(chat, now())
    }

    /// What someone says about themselves, or a group's details as they are now.
    pub async fn info(&self, chat: &str) -> Result<Value> {
        let chat = self.store().resolve(chat);
        let answer = self.ask(json!({ "do": "info", "id": chat })).await?;
        Ok(json!({ "about": answer["about"] }))
    }

    pub fn people(&self) -> Value {
        json!({ "people": self.store().people() })
    }

    /// The messages with these words, in one chat or in all, newest first. A new
    /// search ends the one before it.
    pub fn search(&self, words: &str, chat: Option<&str>) -> Value {
        let turn = {
            let mut searching = self.searching.lock().unwrap_or_else(PoisonError::into_inner);
            *searching += 1;
            *searching
        };
        let words = words.trim().to_lowercase();
        let chats = match chat {
            Some(chat) => vec![self.store().resolve(chat)],
            None => self.store().to_search(),
        };
        let most = if chat.is_some() { FOUND } else { FOUND_IN_ONE };
        let mut found = Vec::new();
        for chat in chats.iter().take_while(|_| !words.is_empty()) {
            if *self.searching.lock().unwrap_or_else(PoisonError::into_inner) != turn {
                break;
            }
            found.extend(self.store().search(chat, &words, most));
        }
        found.sort_by_key(|line| std::cmp::Reverse(line["at"].as_i64()));
        found.truncate(FOUND);
        json!({ "found": found })
    }

    /// The chat was read here: its count goes, and, as WhatsApp's apps do, the
    /// people who wrote are told, unless read receipts are off; either way it
    /// is read on the person's other devices too.
    pub async fn read(self: &Arc<Self>, chat: &str) {
        let chat = self.store().resolve(chat);
        let Some(unseen) = self.store().mark_read(&chat) else { return };
        self.outside.unnotify(&chat);
        self.changed(vec![(chat.clone(), Lines::None)]);
        self.tell_read(&chat, unseen).await;
    }

    async fn tell_read(&self, chat: &str, unseen: Vec<Unseen>) {
        let tell = self.lock().settings.receipts;
        let messages: Vec<Value> =
            unseen.iter().map(|unseen| json!({ "id": unseen.id, "from_id": unseen.from })).collect();
        let told = if self.is_online() {
            self.ask(json!({ "do": "read", "chat": chat, "messages": messages, "tell": tell })).await.map(drop)
        } else {
            Err(anyhow!("not connected"))
        };
        if let Err(err) = told {
            tracing::debug!("reading a WhatsApp chat: {err:#}");
            // Told once there is a connection again.
            self.store().keep_untold(chat, unseen);
        }
    }

    /// What the person looks at: the WhatsApp page or not, and which chat.
    pub fn viewing(self: &Arc<Self>, here: bool, chat: Option<String>) {
        let chat = chat.map(|chat| self.store().resolve(&chat));
        if let Some(chat) = &chat {
            self.outside.unnotify(chat);
        }
        let changed = {
            let mut inner = self.lock();
            let changed = inner.here != here || (chat.is_some() && inner.viewing != chat);
            (inner.here, inner.viewing) = (here, chat.clone());
            changed
        };
        if changed && self.is_online() {
            let client = self.clone();
            spawn(async move { client.say_here(chat.as_deref()).await });
        }
    }

    /// Whether the person is here, which their contacts see as online, and which
    /// WhatsApp wants before it says who types or is online.
    async fn say_here(&self, chat: Option<&str>) {
        let here = self.lock().here;
        let said = self.ask(json!({ "do": "present", "here": here })).await;
        if let (Ok(_), Some(chat)) = (said, chat.filter(|chat| here && !chat.ends_with("@g.us"))) {
            let _ = self.ask(json!({ "do": "watch", "id": chat })).await;
        }
    }

    pub async fn typing(&self, chat: &str, state: &str) {
        if self.is_online() {
            let chat = self.store().resolve(chat);
            let _ = self.ask(json!({ "do": "typing", "chat": chat, "state": state })).await;
        }
    }

    /// Pins, archives, mutes or marks a chat unread, here and on the phone.
    pub async fn set_chat(self: &Arc<Self>, chat: &str, v: &Value) -> Result<()> {
        ensure!(self.is_online(), "WhatsApp is not connected right now.");
        let chat = self.store().resolve(chat);
        let mut order = json!({ "do": "chat_set", "chat": chat });
        for key in ["pinned", "archived", "muted_until", "marked"] {
            if !v[key].is_null() {
                order[key] = v[key].clone();
            }
        }
        self.ask(order.clone()).await?;
        (order["event"], order["id"]) = (json!("chat_state"), json!(chat));
        let applied = self.store().apply(&order);
        self.changed(applied.changed);
        Ok(())
    }

    /// What names a message to WhatsApp.
    fn order(&self, what: &str, chat: &str, id: &str) -> Result<(Value, store::Line)> {
        let mut store = self.store();
        let chat = store.resolve(chat);
        let line = store.line(&chat, id).context("That message is gone")?;
        let order = json!({ "do": what, "chat": chat, "id": id, "from_id": line.from_id, "mine": line.mine });
        Ok((order, line))
    }

    /// The person's reaction to a message, or none with no emoji. It shows at
    /// once, and goes back to what it was if WhatsApp does not take it.
    pub async fn react(self: &Arc<Self>, chat: &str, id: &str, emoji: &str) -> Result<()> {
        let (mut order, line) = self.order("react", chat, id)?;
        order["emoji"] = json!(emoji);
        let before = line.reactions.iter().find(|r| r.mine).map(|r| r.emoji.clone()).unwrap_or_default();
        let me = self.store().me.clone().unwrap_or_default().id;
        let applied = self.store().react(chat, id, &me, true, emoji);
        self.changed(applied.changed);
        if let Err(err) = self.ask(order).await {
            let applied = self.store().react(chat, id, &me, true, &before);
            self.changed(applied.changed);
            return Err(err);
        }
        Ok(())
    }

    /// The person's vote in a poll, by the answers' words.
    pub async fn vote(self: &Arc<Self>, chat: &str, id: &str, answers: Vec<String>) -> Result<()> {
        let (mut order, line) = self.order("vote", chat, id)?;
        (order["answers"], order["raw"]) = (json!(answers), json!(line.raw));
        let before = line.votes.iter().find(|vote| vote.mine).map(|vote| vote.answers.clone()).unwrap_or_default();
        let me = self.store().me.clone().unwrap_or_default().id;
        let applied = self.store().vote(chat, id, &me, true, answers);
        self.changed(applied.changed);
        if let Err(err) = self.ask(order).await {
            let applied = self.store().vote(chat, id, &me, true, before);
            self.changed(applied.changed);
            return Err(err);
        }
        Ok(())
    }

    /// Someone voted: the poll kept here says for which answers.
    async fn read_vote(self: &Arc<Self>, v: &Value) -> Result<()> {
        let text = |key: &str| v[key].as_str().unwrap_or_default();
        let (mut order, line) = self.order("read_vote", text("chat"), text("id"))?;
        for key in ["payload", "iv", "voter"] {
            order[key] = v[key].clone();
        }
        order["raw"] = json!(line.raw);
        let answer = self.ask(order).await?;
        let answers = answer["answers"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let answers = answers.map(str::to_owned).collect();
        let applied = self.store().vote(text("chat"), text("id"), text("voter"), v["mine"] == true, answers);
        self.changed(applied.changed);
        Ok(())
    }

    /// Changes the words of one of the person's own messages.
    pub async fn edit(self: &Arc<Self>, chat: &str, id: &str, text: &str) -> Result<()> {
        let (mut order, line) = self.order("edit", chat, id)?;
        ensure!(line.mine, "Only your own messages can be changed");
        ensure!(!text.trim().is_empty() || line.media.is_some(), "A message needs some words");
        (order["text"], order["raw"]) = (json!(text.trim_end()), json!(line.raw));
        self.ask(order).await?;
        let applied = self.store().change(chat, id, |line| {
            line.text = text.trim_end().to_owned();
            line.edited = true;
        });
        self.changed(applied.changed);
        Ok(())
    }

    /// Deletes a message for everyone, or only here and on the person's other
    /// devices. One that never went is only here.
    pub async fn delete(self: &Arc<Self>, chat: &str, id: &str, everyone: bool) -> Result<()> {
        self.take_back(id);
        let (mut order, line) = self.order("delete", chat, id)?;
        let sent = !matches!(line.state.as_deref(), Some("sending" | "failed"));
        if sent {
            (order["for_me"], order["at"]) = (json!(!everyone), json!(line.at));
            self.ask(order).await?;
        } else {
            // The helper may have it still: a file that uploads, or one that took too long.
            let (client, order) = (self.clone(), json!({ "do": "take_back", "id": id }));
            spawn(async move { drop(client.ask(order).await) });
        }
        let kept = self.kept_file(chat, id);
        let applied = if everyone && sent {
            self.store().change(chat, id, store::Line::delete)
        } else {
            self.store().remove(chat, id)
        };
        self.changed(applied.changed);
        if let Some(kept) = kept {
            let _ = fs::remove_file(kept);
        }
        Ok(())
    }

    /// The person listened to a voice message, or watched a round video.
    pub async fn played(self: &Arc<Self>, chat: &str, id: &str) -> Result<()> {
        let (mut order, line) = self.order("played", chat, id)?;
        if line.mine || line.state.as_deref() == Some("played") {
            return Ok(());
        }
        let applied = self.store().change(chat, id, |line| line.state = Some("played".into()));
        self.changed(applied.changed);
        order["tell"] = json!(self.lock().settings.receipts);
        self.ask(order).await.map(drop)
    }

    /// Asks the phone for messages from before the oldest kept. They come as
    /// history does, and "older" is told once they have.
    pub async fn older(&self, chat: &str) -> Result<()> {
        ensure!(self.is_online(), "WhatsApp is not connected right now.");
        let oldest = {
            let mut store = self.store();
            let first = store.first(chat).context("Nothing in this chat to go back from")?;
            json!({ "do": "older", "chat": store.resolve(chat), "id": first.id, "mine": first.mine, "at": first.at })
        };
        self.ask(oldest).await.map(drop)
    }

    /// Records a voice message: `start`, `pause`, `resume`, `cancel`, or `stop`,
    /// which hands it back as a file to send.
    pub async fn record(self: &Arc<Self>, what: &str) -> Result<Value> {
        let recorder = || self.recorder.lock().unwrap_or_else(PoisonError::into_inner);
        match what {
            "start" => {
                let outside = self.outside.clone();
                let level = move |length: u64, loud: u8| {
                    outside.tell("recording", json!({ "length": length, "loud": loud }));
                };
                *recorder() = Some(Recorder::start(level)?);
            }
            "pause" | "resume" => {
                if let Some(recorder) = recorder().as_ref() {
                    recorder.pause(what == "pause");
                }
            }
            "stop" => {
                let recorder = recorder().take().context("Nothing is being recorded")?;
                return self.files.attach_voice(recorder.finish().await?);
            }
            _ => *recorder() = None,
        }
        Ok(Value::Null)
    }

    fn disappear(self: &Arc<Self>) {
        let gone = self.store().disappear(now());
        for (chat, lines) in &gone {
            for line in lines {
                if let Some(media) = &line.media {
                    let _ = fs::remove_file(self.files.path(chat, &line.id, media));
                }
            }
        }
        self.changed(gone.into_iter().map(|(chat, _)| (chat, Lines::All)).collect());
    }

    pub fn files(&self) -> &Files {
        &self.files
    }

    /// The chat a notification from the phone is about, kept here.
    pub fn find(&self, id: Option<&str>, title: &str, same: impl Fn(&str, &str) -> bool) -> Option<String> {
        self.store().find(id, title, same)
    }

    /// Orither quits: what changed is kept, and the helper ends.
    pub fn stopping(&self) {
        self.store().flush();
        self.stop_helper();
    }
}

#[cfg(test)]
mod tests;
