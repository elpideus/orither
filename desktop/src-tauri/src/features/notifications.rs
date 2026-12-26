//! The phone's notifications, shown as this computer's own. A click opens the
//! app in a window, where the notification leads on the phone, see
//! [`Screen::notification`], except WhatsApp's, which open in the WhatsApp page.
//! Closing one here takes it off the phone too. Orither's own WhatsApp client
//! shows its notifications here as well ([`Own`]), and while it does, the
//! phone's WhatsApp notifications are listed but do not pop up, so that none
//! shows twice.
// On macOS there are no clicks to hear and no pictures to show.
#![cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Cursor,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow};
use orither_link::{PeerId, Session};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::async_runtime;
use tokio::{
    io::AsyncReadExt,
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    time::timeout,
};

use super::{
    Feature, Phone, calls,
    screen::{self, Lead, Screen},
    transfer,
    whatsapp::{self, Chat},
};
use crate::preferences;

const ENABLED: &str = "notifications-enabled";
/// More than a notification's picture needs, which the phone sends small.
const MAX_PICTURE: u64 = 1024 * 1024;
/// How long Orither waits, as it quits, for its notifications to go.
const CLOSED_WITHIN: Duration = Duration::from_secs(1);
/// How many notifications may pop up within [`BURST`]. Those past it, as when the phone
/// comes back with many at once, are listed without popping up, as quiet ones are.
const POPUPS: usize = 3;
const BURST: Duration = Duration::from_secs(10);
/// How long an app's icon or a notification's picture may take before the notification
/// shows without it. The phone's later changes wait behind it, removals too.
const FETCH_WITHIN: Duration = Duration::from_secs(5);
/// How long a phone that connects has to list its notifications.
const LIST_WITHIN: Duration = Duration::from_secs(15);

/// A notification's key on this computer: the phone's own key after the phone's id,
/// as two phones give the same key to the same app's notification.
fn scoped(peer: &PeerId, key: &str) -> String {
    format!("{peer}/{key}")
}

/// The phone, and its own key for the notification, from a key on this computer.
fn unscoped(key: &str) -> Option<(PeerId, &str)> {
    let (peer, key) = key.split_once('/')?;
    Some((peer.parse().ok()?, key))
}

/// A notification as the phone describes it.
#[derive(Deserialize)]
struct Shown {
    key: String,
    app: String,
    label: String,
    title: String,
    text: String,
    /// Whether to call attention to it, which an update may not.
    alert: bool,
    quiet: bool,
    picture: bool,
    /// The app's own id for the conversation it is from, if it is from one.
    #[serde(default)]
    conversation: Option<String>,
}

/// A notification with all this computer shows of it.
struct Note {
    shown: Shown,
    /// The phone it came from.
    origin: String,
    icon: Option<PathBuf>,
    picture: Option<Pixels>,
    /// What to press on it while a phone rings. It then stays on the screen until it is closed.
    ringing: Option<Vec<Button>>,
}

/// A button of a notification, by its id, as "answer".
#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub id: &'static str,
    pub label: &'static str,
}

/// A picture as a notification service takes it, in rows of red, green, blue and alpha.
struct Pixels {
    width: i32,
    height: i32,
    row: i32,
    data: Vec<u8>,
}

/// Reads a picture the phone sent, which it sends as PNG.
fn pixels(png: &[u8]) -> Option<Pixels> {
    let mut decoder = png::Decoder::new(Cursor::new(png));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut data = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut data).ok()?;
    if frame.color_type != png::ColorType::Rgba {
        return None;
    }
    data.truncate(frame.buffer_size());
    Some(Pixels {
        width: frame.width.try_into().ok()?,
        height: frame.height.try_into().ok()?,
        row: frame.line_size.try_into().ok()?,
        data,
    })
}

/// A picture as a PNG file holds it, for a desktop that shows pictures from files only.
fn png(picture: &Pixels) -> Option<Vec<u8>> {
    if picture.row != picture.width.checked_mul(4)? {
        return None;
    }
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, picture.width.try_into().ok()?, picture.height.try_into().ok()?);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&picture.data).ok()?;
    writer.finish().ok()?;
    Some(png)
}

/// A file's address, with the marks an address reads otherwise written as codes: a folder such
/// as "Photos #2" would end it there, and "100%" would be read as a code itself.
#[cfg(any(windows, test))]
fn address(path: &std::path::Path) -> String {
    format!("file:///{}", path.display().to_string().replace('%', "%25").replace('#', "%23"))
}

/// What a toast is launched with, which Windows hands back when it is clicked: all that the click
/// needs, also in an Orither that the click started.
#[cfg(any(windows, test))]
#[derive(serde::Serialize, Deserialize)]
struct Launch {
    key: String,
    app: String,
    label: String,
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    conversation: Option<String>,
    /// Which showing of the notification it is: two of one person's texts say the same in all else.
    #[serde(default)]
    showing: u64,
    /// The button pressed, if it was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    button: Option<String>,
}

#[cfg(any(windows, test))]
impl Launch {
    /// The words of it, kept short: Windows takes no toast of more than 5 KB. Of many files
    /// only the first are named, which is enough to show their folder.
    fn write(mut self) -> String {
        let cut = |text: &mut String| *text = text.chars().take(LAUNCH_WORDS).collect();
        cut(&mut self.label);
        cut(&mut self.title);
        if self.app == FILES {
            let files: Vec<String> = self.conversation.as_deref().and_then(|files| serde_json::from_str(files).ok()).unwrap_or_default();
            let mut length = 0;
            let first: Vec<&String> = files
                .iter()
                .enumerate()
                .take_while(|(at, file)| {
                    length += file.len();
                    *at == 0 || length <= LAUNCH_FILES
                })
                .map(|(_, file)| file)
                .collect();
            self.conversation = serde_json::to_string(&first).ok();
        }
        serde_json::to_string(&self).unwrap_or_default()
    }
}

#[cfg(any(windows, test))]
const LAUNCH_WORDS: usize = 120;
#[cfg(any(windows, test))]
const LAUNCH_FILES: usize = 1500;

/// What a Windows toast shows of a notification. Its title and text are bound to the
/// toast's data, so that an update changes them where they show without popping up again.
/// The logo is the notification's own picture, round as the phone shows a person's, or
/// else the app's icon. A `ringing` one stays on the screen, with its buttons, each given with
/// what Windows hands back when it is pressed. The phone rings by itself, so it sounds once.
#[cfg(any(windows, test))]
fn toast(launched: &str, logo: Option<(&std::path::Path, bool)>, attribution: &str, silent: bool, ringing: Option<&[(Button, String)]>) -> String {
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let logo = logo.map_or_else(String::new, |(path, round)| {
        let crop = if round { r#" hint-crop="circle""# } else { "" };
        let source = escape(&address(path));
        format!(r#"<image placement="appLogoOverride"{crop} src="{source}"/>"#)
    });
    let attribution = escape(attribution);
    let launched = escape(launched);
    let audio = match (silent, ringing) {
        (true, _) => r#"<audio silent="true"/>"#,
        (false, Some(_)) => r#"<audio src="ms-winsoundevent:Notification.Default" loop="false"/>"#,
        (false, None) => "",
    };
    let (scenario, actions) = ringing.map_or_else(Default::default, |buttons| {
        let action = |(button, launched): &(Button, String)| {
            let style = if button.id == "decline" { "Critical" } else { "Success" };
            format!(r#"<action content="{}" arguments="{}" hint-buttonStyle="{style}"/>"#, escape(button.label), escape(launched))
        };
        let mut actions: String = buttons.iter().map(action).collect();
        // Windows wants a button on what stays on the screen, and has one that only closes it.
        if actions.is_empty() {
            actions = r#"<action activationType="system" arguments="dismiss" content=""/>"#.into();
        }
        (r#" scenario="incomingCall" useButtonStyle="true""#, format!("<actions>{actions}</actions>"))
    });
    format!(
        r#"<toast launch="{launched}"{scenario}><visual><binding template="ToastGeneric">{logo}<text>{{title}}</text><text>{{text}}</text><text placement="attribution">{attribution}</text></binding></visual>{actions}{audio}</toast>"#
    )
}

/// What the desktop's notifications are asked to do.
enum Order {
    Show(Note),
    Close(String),
    /// Closes all of one phone's but these. `phone` starts each of its keys.
    Keep { phone: String, keys: HashSet<String> },
    CloseAll,
    /// Closes all and says when that is done, as Orither quits.
    Stop(mpsc::Sender<()>),
}

/// What the user did with a notification here.
enum Answer {
    /// With the title it showed, and the conversation it is from.
    Clicked { lead: Lead, title: String, conversation: Option<String> },
    /// One of its buttons, by the notification's key and the button's id.
    Pressed { key: String, button: String },
    Dismissed(String),
}

/// What the phone said, kept in order, and Orither's own notifications.
enum Change {
    Posted(PeerId, Shown),
    Removed(PeerId, String),
    Connected(PeerId),
    /// One of this computer's own, and whether it comes quietly.
    Own(OwnNote, bool),
    /// A phone that rings, shown for the first time or with other words than before.
    Ringing(Box<Rings>),
    OwnGone(String),
}

/// The start of the keys of Orither's own notifications, which no phone's have.
const OWN: &str = "own/";

/// A notification of Orither's own, such as one its WhatsApp client shows for a
/// new message. It shows as the phone's do, and a click goes where a click on
/// the phone's notification from that app would, or to a page of Orither's
/// window ([`opens`]).
pub struct OwnNote {
    /// The same key replaces the notification that showed before.
    pub key: String,
    /// The phone app it is as if from, as "com.whatsapp", or [`opens`]'s page.
    pub app: String,
    pub label: String,
    pub title: String,
    pub text: String,
    /// A picture's file, shown as the notification's icon.
    pub icon: Option<PathBuf>,
    pub conversation: Option<String>,
}

/// A phone that rings, as a notification.
pub struct Rings {
    pub note: OwnNote,
    /// The phone's name.
    pub origin: String,
    /// The caller's picture, as PNG.
    pub picture: Option<Vec<u8>>,
    pub buttons: Vec<Button>,
    /// Whether it showed before, which brings nothing back that was closed since.
    pub again: bool,
}

/// The start of an [`OwnNote`]'s app that opens a page of Orither's window, which no
/// phone app's name has.
const PAGE: &str = "orither:";

/// The app of an [`OwnNote`] whose click shows files in their folder, which its
/// conversation lists as a JSON array of paths.
pub const FILES: &str = "orither-files";

/// The app of an [`OwnNote`] whose click shows Orither's window on `page`, as the UI
/// names its pages ("settings").
pub fn opens(page: &str) -> String {
    format!("{PAGE}{page}")
}

/// Orither's own icon as a file, for its own notifications that come from no phone app:
/// written once into the cache.
pub fn orither_icon(app: &tauri::AppHandle) -> Option<PathBuf> {
    use tauri::Manager;
    let file = app.path().app_cache_dir().ok()?.join("notifications").join("orither.png");
    if file.is_file() {
        return Some(file);
    }
    let icon = app.default_window_icon()?;
    let width = i32::try_from(icon.width()).ok()?;
    let picture = Pixels { width, height: i32::try_from(icon.height()).ok()?, row: width.checked_mul(4)?, data: icon.rgba().to_vec() };
    std::fs::create_dir_all(file.parent()?).ok()?;
    std::fs::write(&file, png(&picture)?).ok()?;
    Some(file)
}

/// Where Orither's own notifications go.
#[derive(Clone)]
pub struct Own(UnboundedSender<Change>);

impl Own {
    pub fn show(&self, note: OwnNote) {
        self.send(note, false);
    }

    /// Leaves it with the others, without a sound and without popping up.
    pub fn show_quietly(&self, note: OwnNote) {
        self.send(note, true);
    }

    fn send(&self, mut note: OwnNote, quiet: bool) {
        note.key = format!("{OWN}{}", note.key);
        let _ = self.0.send(Change::Own(note, quiet));
    }

    /// Shows a phone that rings until [`Self::close`]. A press on one of its buttons goes to
    /// [`calls::pressed`] with the note's key.
    pub fn ring(&self, mut rings: Rings) {
        rings.note.key = format!("{OWN}{}", rings.note.key);
        let _ = self.0.send(Change::Ringing(Box::new(rings)));
    }

    pub fn close(&self, key: String) {
        let _ = self.0.send(Change::OwnGone(format!("{OWN}{key}")));
    }
}

/// Kept once the person was told that closing the window leaves Orither running.
const TOLD_IT_STAYS: &str = "told-it-stays";

/// Says so the first time the window is closed, and never again.
pub fn say_it_stays(app: &tauri::AppHandle) {
    use tauri::Manager;
    let Some(notes) = app.try_state::<Own>() else { return };
    if preferences::read(app, TOLD_IT_STAYS).unwrap_or(false) {
        return;
    }
    preferences::write(app, TOLD_IT_STAYS, &true);
    notes.show(OwnNote {
        key: TOLD_IT_STAYS.into(),
        app: opens("home"),
        label: "Orither".into(),
        title: "Orither keeps running beside the clock".into(),
        text: "So your phone stays connected. To end it, right-click it there and choose Quit.".into(),
        icon: orither_icon(app),
        conversation: None,
    });
}

/// The queue the notifications follow, made before them, so that features made
/// earlier can show their own.
pub struct Queue {
    changed: UnboundedSender<Change>,
    changes: UnboundedReceiver<Change>,
}

pub fn queue() -> Queue {
    let (changed, changes) = unbounded_channel();
    Queue { changed, changes }
}

impl Queue {
    pub fn own(&self) -> Own {
        Own(self.changed.clone())
    }
}

/// What a notification says, as this computer shows it.
#[derive(PartialEq)]
struct Words {
    label: String,
    title: String,
    text: String,
    picture: bool,
}

impl Words {
    fn of(shown: &Shown) -> Self {
        Self { label: shown.label.clone(), title: shown.title.clone(), text: shown.text.clone(), picture: shown.picture }
    }
}

/// How a notification the phone posted shows here.
#[derive(Debug, PartialEq)]
enum Heed {
    /// As the phone asks.
    Show,
    /// Without popping up, as too many popped up just now.
    Hush,
    /// Not at all, as it says what it said already.
    Skip,
}

/// What the phone's notifications said here, so that each pops up once. Apps post theirs
/// again unchanged, many at once as the phone comes back online, and the phone passes each
/// on as it comes, calling for attention unless the app asked to alert only once.
#[derive(Default)]
struct Memory {
    said: HashMap<String, Words>,
    /// The notifications that popped up lately, and when.
    popped: VecDeque<(Instant, String)>,
}

impl Memory {
    /// How to show a notification the phone posted, which it remembers.
    fn heed(&mut self, shown: &Shown, now: Instant) -> Heed {
        let words = Words::of(shown);
        if self.said.get(&shown.key) == Some(&words) {
            return Heed::Skip;
        }
        self.said.insert(shown.key.clone(), words);
        if !shown.alert || shown.quiet {
            return Heed::Show;
        }
        self.popped.retain(|(at, _)| now.saturating_duration_since(*at) < BURST);
        // One that changes as it shows, as a chat does with each new line, takes no more room.
        if self.popped.iter().any(|(_, key)| *key == shown.key) {
            return Heed::Show;
        }
        if self.popped.len() >= POPUPS {
            return Heed::Hush;
        }
        self.popped.push_back((now, shown.key.clone()));
        Heed::Show
    }

    /// Takes in what a phone has as it connects: what shows here already, and what came
    /// meanwhile, which it is late to call attention to. Other phones' stay as they are.
    fn connected(&mut self, phone: &str, keys: &HashSet<String>, listed: &[Shown]) {
        self.said.retain(|key, _| !key.starts_with(phone) || keys.contains(key));
        self.said.extend(listed.iter().map(|shown| (shown.key.clone(), Words::of(shown))));
    }

    fn removed(&mut self, key: &str) {
        self.said.remove(key);
    }
}

struct Shared {
    phone: Phone,
    enabled: AtomicBool,
    shade: shade::Shade,
    memory: Mutex<Memory>,
}

impl Shared {
    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn posted(&self, peer: PeerId, mut shown: Shown) -> Result<()> {
        if !self.enabled.load(Ordering::Relaxed) {
            return Ok(());
        }
        // Orither's own WhatsApp client tells of the same messages.
        if whatsapp::owns(&shown.app) && whatsapp::tells_of_messages(&self.phone.app) {
            return Ok(());
        }
        let session = self.phone.session_of(&peer)?;
        let own = std::mem::take(&mut shown.key);
        shown.key = scoped(&peer, &own);
        // Before fetching anything, as the same one can come many times a second.
        let heed = self.memory().heed(&shown, Instant::now());
        match heed {
            Heed::Skip => return Ok(()),
            Heed::Hush => shown.quiet = true,
            Heed::Show => {}
        }
        let origin = self.phone.name(&peer);
        let icon = timeout(FETCH_WITHIN, screen::app_icon(&self.phone, &session, &shown.app)).await;
        let icon = icon.unwrap_or_else(|_| Err(anyhow!("the phone took too long")));
        if let Err(err) = &icon {
            tracing::debug!("fetching {}'s icon: {err:#}", shown.app);
        }
        let picture = if shown.picture {
            timeout(FETCH_WITHIN, self.picture(&session, &own)).await.unwrap_or_else(|_| {
                tracing::debug!("fetching a notification's picture: the phone took too long");
                None
            })
        } else {
            None
        };
        self.shade.order(Order::Show(Note { shown, origin, icon: icon.ok(), picture, ringing: None }));
        Ok(())
    }

    fn own(&self, note: OwnNote, quiet: bool) {
        let OwnNote { key, app, label, title, text, icon, conversation } = note;
        let mut shown = Shown { key, app, label, title, text, alert: true, quiet, picture: false, conversation };
        // Each is a new message, even in the same words as the one before: only too many at once hold back.
        let mut memory = self.memory();
        memory.removed(&shown.key);
        let heed = memory.heed(&shown, Instant::now());
        drop(memory);
        match heed {
            Heed::Skip => return,
            Heed::Hush => shown.quiet = true,
            Heed::Show => {}
        }
        self.shade.order(Order::Show(Note { shown, origin: "Orither".into(), icon, picture: None, ringing: None }));
    }

    /// However many notifications came just now, a phone that rings shows.
    fn ringing(&self, rings: Rings) {
        let Rings { note: OwnNote { key, app, label, title, text, icon, conversation }, origin, picture, buttons, again } = rings;
        let picture = picture.as_deref().and_then(pixels);
        let shown = Shown { key, app, label, title, text, alert: !again, quiet: false, picture: picture.is_some(), conversation };
        self.shade.order(Order::Show(Note { shown, origin, icon, picture, ringing: Some(buttons) }));
    }

    async fn picture(&self, session: &Session, key: &str) -> Option<Pixels> {
        let fetched = async {
            let stream = session.open("notifications", "picture", json!({ "key": key })).await?;
            let mut png = Vec::new();
            stream.recv.take(MAX_PICTURE).read_to_end(&mut png).await?;
            anyhow::Ok(png)
        };
        match fetched.await {
            Ok(png) => pixels(&png),
            Err(err) => {
                tracing::debug!("fetching a notification's picture: {err:#}");
                None
            }
        }
    }

    /// Closes those that went from the phone while it was away. Any that came
    /// meanwhile stay on the phone, as it is late to call attention to them, and
    /// so do they when their apps post them again as the phone comes back online.
    /// Only this phone's are touched.
    async fn connected(&self, peer: PeerId) -> Result<()> {
        let session = self.phone.session_of(&peer)?;
        let listed = timeout(LIST_WITHIN, session.call("notifications", "list", Value::Null))
            .await
            .context("the phone took too long to list its notifications")??;
        let listed = listed.as_array().map(Vec::as_slice).unwrap_or_default();
        let keys: HashSet<String> =
            listed.iter().filter_map(|shown| shown["key"].as_str()).map(|key| scoped(&peer, key)).collect();
        let mut known: Vec<Shown> = listed.iter().filter_map(|shown| Shown::deserialize(shown).ok()).collect();
        known.iter_mut().for_each(|shown| shown.key = scoped(&peer, &shown.key));
        let phone = scoped(&peer, "");
        self.memory().connected(&phone, &keys, &known);
        self.shade.order(Order::Keep { phone, keys });
        Ok(())
    }

    /// Takes a notification off the phone it came from.
    async fn dismiss(&self, key: &str) -> Result<()> {
        let (peer, own) = unscoped(key).context("a notification from no phone")?;
        self.phone.session_of(&peer)?.call("notifications", "dismiss", json!({ "key": own })).await?;
        Ok(())
    }
}

/// Takes the phone's changes one after another, so that none overtakes another.
async fn follow(shared: Arc<Shared>, mut changes: UnboundedReceiver<Change>) {
    while let Some(change) = changes.recv().await {
        let done = match change {
            Change::Posted(peer, shown) => shared.posted(peer, shown).await,
            Change::Removed(peer, key) => {
                let key = scoped(&peer, &key);
                shared.memory().removed(&key);
                shared.shade.order(Order::Close(key));
                Ok(())
            }
            Change::Connected(peer) => shared.connected(peer).await,
            Change::Own(note, quiet) => {
                shared.own(note, quiet);
                Ok(())
            }
            Change::Ringing(rings) => {
                shared.ringing(*rings);
                Ok(())
            }
            Change::OwnGone(key) => {
                shared.memory().removed(&key);
                shared.shade.order(Order::Close(key));
                Ok(())
            }
        };
        if let Err(err) = done {
            tracing::warn!("following the phone's notifications: {err:#}");
        }
    }
}

/// Opens the folder of the files a notification of Orither's own told of.
fn show_files(phone: &Phone, files: Option<String>) {
    let files: Vec<PathBuf> = files.and_then(|files| serde_json::from_str(&files).ok()).unwrap_or_default();
    let app = phone.app.clone();
    async_runtime::spawn(async move {
        if let Err(err) = transfer::show(&app, files).await {
            tracing::warn!("showing files from the phone: {err:#}");
        }
    });
}

/// What a click on a notification opens.
#[derive(Debug, PartialEq)]
enum Opens<'a> {
    /// A page of the window.
    Page(&'a str),
    /// The folder of the files it told of.
    Files,
    /// Its chat, on the WhatsApp page.
    WhatsApp,
    /// Its app, on the phone that has it under this key.
    App(PeerId, &'a str),
}

/// By its key and app. Only Orither's own open a page or files, as a phone may give its app any name.
fn opened_by<'a>(key: &'a str, app: &'a str) -> Option<Opens<'a>> {
    let own = key.starts_with(OWN);
    match app.strip_prefix(PAGE) {
        Some(page) if own => Some(Opens::Page(page)),
        None if own && app == FILES => Some(Opens::Files),
        _ if whatsapp::owns(app) => Some(Opens::WhatsApp),
        _ => unscoped(key).map(|(peer, key)| Opens::App(peer, key)),
    }
}

async fn answer(shared: Arc<Shared>, screen: Screen, mut answers: UnboundedReceiver<Answer>) {
    let started = Instant::now();
    while let Some(answer) = answers.recv().await {
        match answer {
            Answer::Clicked { mut lead, title, conversation } => {
                // On Windows a click may be what started Orither, before its window listens.
                #[cfg(windows)]
                crate::window_listens().await;
                let (peer, own) = match opened_by(&lead.key, &lead.app) {
                    Some(Opens::Page(page)) => {
                        crate::show_window(&shared.phone.app);
                        shared.phone.tell_ui("nav", "open", json!({ "page": page }));
                        continue;
                    }
                    Some(Opens::Files) => {
                        show_files(&shared.phone, conversation);
                        continue;
                    }
                    Some(Opens::WhatsApp) => {
                        whatsapp::open(&shared.phone, Chat { title, id: conversation });
                        continue;
                    }
                    Some(Opens::App(peer, own)) => (peer, own.to_owned()),
                    None => continue,
                };
                lead.key = own;
                let (screen, phone) = (screen.clone(), shared.phone.clone());
                async_runtime::spawn(async move {
                    // A click that started Orither comes before the phone is back.
                    while phone.session_of(&peer).is_err() && started.elapsed() < crate::PHONE_APPEARS_IN {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                    let opened = async { screen.notification(phone.session_of(&peer)?, lead).await };
                    if let Err(err) = opened.await {
                        tracing::warn!("opening a notification: {err:#}");
                        phone.tell_ui("screen", "failed", json!({ "error": format!("{err:#}") }));
                        crate::show_window(&phone.app);
                    }
                });
            }
            Answer::Pressed { key, button } => {
                #[cfg(windows)]
                crate::window_listens().await;
                calls::pressed(&shared.phone, key.strip_prefix(OWN).unwrap_or(&key), &button);
            }
            // Orither's own are on no phone.
            Answer::Dismissed(key) if key.starts_with(OWN) => {}
            Answer::Dismissed(key) => {
                if let Err(err) = shared.dismiss(&key).await {
                    tracing::debug!("dismissing a notification on the phone: {err:#}");
                }
            }
        }
    }
}

/// Whether the phone's notifications show here now.
// WhatsApp Web asks, which is built in on Linux only so far.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn mirrored(phone: &Phone) -> bool {
    phone.node.any_session().is_some() && preferences::read(&phone.app, ENABLED).unwrap_or(true)
}

pub struct Notifications {
    shared: Arc<Shared>,
    changes: UnboundedSender<Change>,
    screen: Screen,
}

impl Notifications {
    pub fn start(phone: Phone, screen: Screen, queue: Queue) -> Arc<dyn Feature> {
        let (answered, answers) = unbounded_channel();
        let Queue { changed, changes } = queue;
        let enabled = preferences::read(&phone.app, ENABLED).unwrap_or(true);
        let shade = shade::Shade::start(&phone, answered);
        let shared = Arc::new(Shared { phone, enabled: AtomicBool::new(enabled), shade, memory: Mutex::default() });
        async_runtime::spawn(follow(shared.clone(), changes));
        async_runtime::spawn(answer(shared.clone(), screen.clone(), answers));
        Arc::new(Self { shared, changes: changed, screen })
    }

    /// Opens a notification the UI lists, where a click on the desktop's own copy would.
    fn open(&self, body: &Value) -> Result<Value> {
        let text = |name: &str| body[name].as_str().map(str::to_owned);
        let lead = Lead {
            key: text("key").context("no notification")?,
            app: text("app").context("no app")?,
            label: text("label").unwrap_or_default(),
        };
        if whatsapp::owns(&lead.app) {
            whatsapp::open(&self.shared.phone, Chat { title: text("title").unwrap_or_default(), id: text("conversation") });
            return Ok(Value::Null);
        }
        let session = self.shared.phone.session_for(body["peer"].as_str())?;
        let (screen, phone) = (self.screen.clone(), self.shared.phone.clone());
        async_runtime::spawn(async move {
            if let Err(err) = screen.notification(session, lead).await {
                phone.tell_ui("screen", "failed", json!({ "error": format!("{err:#}") }));
            }
        });
        Ok(Value::Null)
    }

    fn enable(&self, on: bool) -> Value {
        self.shared.enabled.store(on, Ordering::Relaxed);
        preferences::write(&self.shared.phone.app, ENABLED, &on);
        if !on {
            self.shared.shade.order(Order::CloseAll);
        }
        Value::Null
    }
}

#[async_trait::async_trait]
impl Feature for Notifications {
    fn id(&self) -> &'static str {
        "notifications"
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        Some(match method {
            "state" => Ok(json!({
                "enabled": self.shared.enabled.load(Ordering::Relaxed),
                "held": shade::held_back(&self.shared.phone),
            })),
            "enable" => Ok(self.enable(body["on"].as_bool().unwrap_or(true))),
            "open" => self.open(body),
            _ => return None,
        })
    }

    fn connected(&self, session: &Session) {
        let _ = self.changes.send(Change::Connected(session.peer()));
    }

    /// Nothing that a notification here leads to works without Orither.
    fn stopping(&self) {
        let (done, closed) = mpsc::channel();
        self.shared.shade.order(Order::Stop(done));
        let _ = closed.recv_timeout(CLOSED_WITHIN);
    }

    fn notice(&self, peer: &PeerId, method: &str, body: &Value) -> bool {
        let change = match method {
            "posted" => match serde_json::from_value(body.clone()) {
                Ok(shown) => Change::Posted(*peer, shown),
                Err(err) => {
                    tracing::warn!("odd notification: {err}");
                    return true;
                }
            },
            "removed" => match body["key"].as_str() {
                Some(key) => Change::Removed(*peer, key.into()),
                None => return true,
            },
            _ => return false,
        };
        // The UI lists them too, on the home page.
        self.shared.phone.tell_ui_about(peer, "notifications", method, body.clone());
        let _ = self.changes.send(change);
        true
    }
}

/// The desktop's own notifications, through the freedesktop.org service that
/// Linux desktops run. It says when one is clicked or closed. The service may come after Orither,
/// as at login, and end before it: what comes meanwhile shows nowhere here, except that a phone
/// that still rings shows once there is a service again.
#[cfg(target_os = "linux")]
mod shade {
    use std::{
        collections::HashMap,
        ops::ControlFlow,
        rc::Rc,
        sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
        time::{Duration, Instant},
    };

    use anyhow::Result;
    use dbus::{
        arg::{PropMap, RefArg, Variant},
        blocking::{Connection, Proxy, stdintf::org_freedesktop_dbus::Properties},
        channel::MatchingReceiver,
        message::MatchRule,
    };
    use tokio::sync::mpsc::UnboundedSender;

    use super::{Answer, FILES, Lead, Note, Order, Phone};
    use crate::features::on_show;

    const SERVICE: &str = "org.freedesktop.Notifications";
    const PATH: &str = "/org/freedesktop/Notifications";
    const CALL_TIMEOUT: Duration = Duration::from_secs(2);
    /// How long the thread listens to the service before it looks for orders.
    const LISTEN_FOR: Duration = Duration::from_millis(200);
    /// How long after a failure the service is tried again.
    const AGAIN_AFTER: Duration = Duration::from_secs(3);
    /// Why the service closed a notification.
    const EXPIRED: u32 = 1;
    const DISMISSED: u32 = 2;
    const LOW: u8 = 0;
    const NORMAL: u8 = 1;
    /// Desktops keep these on the screen, and show them while they hold others back.
    const CRITICAL: u8 = 2;
    /// When a notification goes by itself: after as long as the desktop thinks right, or never.
    const AS_USUAL: i32 = -1;
    const NEVER: i32 = 0;
    const SHORTLY: i32 = 8_000;
    /// The action a click on the notification itself invokes.
    const CLICK: &str = "default";

    /// Linux has no setting an app can read that keeps its notifications back.
    pub fn held_back(_phone: &Phone) -> Option<&'static str> {
        None
    }

    pub struct Shade {
        orders: Sender<Order>,
    }

    impl Shade {
        pub fn start(_phone: &Phone, answers: UnboundedSender<Answer>) -> Self {
            Self::start_on(Connection::new_session, answers)
        }

        fn start_on(bus: impl Fn() -> Result<Connection, dbus::Error> + Send + 'static, answers: UnboundedSender<Answer>) -> Self {
            let (orders, taken) = mpsc::channel();
            std::thread::spawn(move || {
                let mut ringing = Ringing::default();
                let mut said = false;
                while let Err(err) = bus().map_err(Into::into).and_then(|bus| Desktop::run(bus, &taken, &answers, &mut ringing)) {
                    // A desktop without any service would fill the log.
                    if !std::mem::replace(&mut said, true) {
                        tracing::warn!("no notifications on this desktop for now: {err:#}");
                    }
                    if ringing.wait(&taken).is_break() {
                        return;
                    }
                }
            });
            Self { orders }
        }

        pub fn order(&self, order: Order) {
            let _ = self.orders.send(order);
        }
    }

    enum Signal {
        /// Which notification, and the action: [`CLICK`], or a button's id.
        Clicked(u32, String),
        Closed(u32, u32),
        /// The service ended, and with it all that it showed. Another one numbers its own anew.
        Ended,
    }

    /// The phones that ring, by the keys of their notifications, for as long as nobody closed these.
    #[derive(Default)]
    struct Ringing(HashMap<String, Rc<Note>>);

    impl Ringing {
        /// Takes in what a phone that rings shows now, unless it is news of one that was closed.
        fn told(&mut self, note: Note) -> Option<Rc<Note>> {
            let key = note.shown.key.clone();
            if !note.shown.alert && !self.0.contains_key(&key) {
                return None;
            }
            let note = Rc::new(note);
            self.0.insert(key, note.clone());
            Some(note)
        }

        /// Waits before the service is tried again. Meanwhile nothing shows.
        fn wait(&mut self, orders: &Receiver<Order>) -> ControlFlow<()> {
            let until = Instant::now() + AGAIN_AFTER;
            loop {
                match orders.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    Ok(Order::Show(note)) if note.ringing.is_some() => drop(self.told(note)),
                    Ok(Order::Close(key)) => drop(self.0.remove(&key)),
                    Ok(Order::CloseAll) => self.0.clear(),
                    Ok(Order::Show(_) | Order::Keep { .. }) => {}
                    Ok(Order::Stop(done)) => {
                        let _ = done.send(());
                        return ControlFlow::Break(());
                    }
                    Err(RecvTimeoutError::Timeout) => return ControlFlow::Continue(()),
                    Err(RecvTimeoutError::Disconnected) => return ControlFlow::Break(()),
                }
            }
        }
    }

    /// One of the phone's notifications, as the service knows it.
    struct Entry {
        id: u32,
        app: String,
        label: String,
        title: String,
        conversation: Option<String>,
        /// Gone from the screen, though it may still be in the desktop's history.
        expired: bool,
    }

    struct Desktop<'a> {
        bus: Connection,
        /// Whether the service reads a little HTML in a notification's text.
        markup: bool,
        shown: HashMap<String, Entry>,
        ringing: &'a mut Ringing,
        /// When one that rings could not be shown.
        failed: Option<Instant>,
        answers: &'a UnboundedSender<Answer>,
    }

    fn hint(value: impl RefArg + 'static) -> Variant<Box<dyn RefArg>> {
        Variant(Box::new(value))
    }

    fn escape(text: &str) -> String {
        text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }

    impl<'a> Desktop<'a> {
        /// Ends with an error when the service cannot be reached, and otherwise as Orither quits.
        fn run(bus: Connection, orders: &Receiver<Order>, answers: &'a UnboundedSender<Answer>, ringing: &'a mut Ringing) -> Result<()> {
            let (heard, signals) = mpsc::channel();
            let ended = heard.clone();
            let changed = MatchRule::new_signal("org.freedesktop.DBus", "NameOwnerChanged");
            // Not each program that comes and goes.
            bus.add_match_no_cb(&format!("{},arg0='{SERVICE}'", changed.match_str()))?;
            let on_change = move |change: dbus::Message, _: &Connection| {
                let ends = change.read2::<&str, &str>().is_ok_and(|(name, before)| name == SERVICE && !before.is_empty());
                !ends || ended.send(Signal::Ended).is_ok()
            };
            bus.start_receive(changed, Box::new(on_change));
            let clicked = heard.clone();
            let on_click = move |(id, action): (u32, String), _: &Connection, _: &_| clicked.send(Signal::Clicked(id, action)).is_ok();
            bus.add_match(MatchRule::new_signal(SERVICE, "ActionInvoked"), on_click)?;
            let on_close = move |(id, reason): (u32, u32), _: &Connection, _: &_| heard.send(Signal::Closed(id, reason)).is_ok();
            bus.add_match(MatchRule::new_signal(SERVICE, "NotificationClosed"), on_close)?;
            let mut desktop = Self { bus, markup: false, shown: HashMap::new(), ringing, failed: None, answers };
            desktop.meet()?;
            loop {
                desktop.ring();
                desktop.bus.process(LISTEN_FOR)?;
                while let Ok(signal) = signals.try_recv() {
                    desktop.heard(signal);
                }
                loop {
                    match orders.try_recv() {
                        Ok(Order::Stop(done)) => {
                            desktop.close_all();
                            let _ = done.send(());
                            return Ok(());
                        }
                        Ok(order) => desktop.follow(order),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => return Ok(()),
                    }
                }
            }
        }

        fn service(&self) -> Proxy<'_, &Connection> {
            self.bus.with_proxy(SERVICE, PATH, CALL_TIMEOUT)
        }

        /// Asks the service what it can do, and so whether it is there and answers.
        fn meet(&mut self) -> Result<()> {
            let (capabilities,): (Vec<String>,) = self.service().method_call(SERVICE, "GetCapabilities", ())?;
            self.markup = capabilities.iter().any(|capability| capability == "body-markup");
            Ok(())
        }

        fn follow(&mut self, order: Order) {
            let done = match order {
                Order::Show(note) if note.ringing.is_some() => match self.ringing.told(note) {
                    Some(note) if self.shown.contains_key(&note.shown.key) => self.show(&note),
                    // It is up next, see [`Self::ring`].
                    _ => Ok(()),
                },
                // An update that asks for no attention brings nothing back.
                Order::Show(note) if !note.shown.alert && self.shown.get(&note.shown.key).is_none_or(|entry| entry.expired) => Ok(()),
                Order::Show(note) => self.show(&note),
                Order::Close(key) => self.close(&key),
                Order::Keep { phone, keys } => {
                    let gone: Vec<String> =
                        self.shown.keys().filter(|key| key.starts_with(&phone) && !keys.contains(*key)).cloned().collect();
                    gone.iter().try_for_each(|key| self.close(key))
                }
                Order::CloseAll | Order::Stop(_) => {
                    self.close_all();
                    Ok(())
                }
            };
            if let Err(err) = done {
                tracing::warn!("showing a notification: {err:#}");
            }
        }

        /// Shows those that ring and do not show yet, or not any more as the service ended.
        fn ring(&mut self) {
            if self.failed.is_some_and(|at| at.elapsed() < AGAIN_AFTER) {
                return;
            }
            let due: Vec<_> = self.ringing.0.iter().filter(|(key, _)| !self.shown.contains_key(*key)).map(|(_, note)| note.clone()).collect();
            if due.is_empty() {
                return;
            }
            // Sent to a service that is on its way, it would show there after all, once Orither has given up on it.
            let shown = self.meet().and_then(|()| due.iter().try_for_each(|note| self.show(note)));
            if let Err(err) = &shown {
                tracing::warn!("showing that a phone rings: {err:#}");
            }
            self.failed = shown.is_err().then(Instant::now);
        }

        fn show(&mut self, note: &Note) -> Result<()> {
            let Note { shown, origin, icon, picture, ringing } = note;
            let before = self.shown.get(&shown.key).map(|entry| (entry.id, entry.expired));
            let replaces = match before {
                Some((id, false)) => id,
                // A new one takes the place of the one left in the history.
                Some((id, true)) => {
                    let _: Result<(), _> = self.service().method_call(SERVICE, "CloseNotification", (id,));
                    0
                }
                None => 0,
            };
            let mut hints = PropMap::new();
            // Sent from a phone that shows this computer's screens, or is one. The desktop holds
            // notifications back for that, but the person waits for this one.
            let through = shown.app == FILES && !shown.quiet && on_show::any() && self.holds_back();
            let urgency = match (ringing, shown.quiet) {
                _ if through => CRITICAL,
                (Some(_), _) => CRITICAL,
                (None, true) => LOW,
                (None, false) => NORMAL,
            };
            hints.insert("urgency".into(), hint(urgency));
            if ringing.is_some() {
                hints.insert("category".into(), hint("call.incoming".to_owned()));
            }
            hints.insert("x-kde-origin-name".into(), hint(origin.clone()));
            if !shown.alert && before.is_some() {
                hints.insert("suppress-sound".into(), hint(true));
            }
            if let Some(picture) = picture {
                let data = (picture.width, picture.height, picture.row, true, 8, 4, picture.data.clone());
                hints.insert("image-data".into(), hint(data));
            }
            let icon = icon.as_ref().map(|icon| icon.to_string_lossy().into_owned()).unwrap_or_default();
            let summary = if shown.title.is_empty() { &shown.label } else { &shown.title };
            let body = if self.markup { escape(&shown.text) } else { shown.text.clone() };
            let mut actions = vec![CLICK, "Open"];
            actions.extend(ringing.iter().flatten().flat_map(|button| [button.id, button.label]));
            let expires = if ringing.is_some() { NEVER } else if through { SHORTLY } else { AS_USUAL };
            let arguments = (shown.label.as_str(), replaces, icon, summary.as_str(), body, actions, hints, expires);
            let (id,): (u32,) = self.service().method_call(SERVICE, "Notify", arguments)?;
            let (app, label, title, conversation) = (shown.app.clone(), shown.label.clone(), summary.clone(), shown.conversation.clone());
            let entry = Entry { id, app, label, title, conversation, expired: false };
            self.shown.insert(shown.key.clone(), entry);
            Ok(())
        }

        /// Whether the desktop shows no notifications for now, as KDE says.
        fn holds_back(&self) -> bool {
            self.service().get(SERVICE, "Inhibited").unwrap_or(false)
        }

        fn close(&mut self, key: &str) -> Result<()> {
            self.ringing.0.remove(key);
            if let Some(entry) = self.shown.remove(key) {
                self.service().method_call::<(), _, _, _>(SERVICE, "CloseNotification", (entry.id,))?;
            }
            Ok(())
        }

        fn close_all(&mut self) {
            self.ringing.0.clear();
            let keys: Vec<String> = self.shown.keys().cloned().collect();
            for key in keys {
                let _ = self.close(&key);
            }
        }

        fn heard(&mut self, signal: Signal) {
            let (Signal::Clicked(id, _) | Signal::Closed(id, _)) = signal else {
                self.shown.clear();
                return;
            };
            // The service tells every app about every notification.
            let Some(key) = self.shown.iter().find(|(_, entry)| entry.id == id).map(|(key, _)| key.clone()) else {
                return;
            };
            match signal {
                // It may still be in the desktop's history, where a click opens it all the same.
                Signal::Closed(_, EXPIRED) => self.shown.get_mut(&key).expect("just found").expired = true,
                Signal::Closed(_, reason) => {
                    self.shown.remove(&key);
                    self.ringing.0.remove(&key);
                    if reason == DISMISSED {
                        let _ = self.answers.send(Answer::Dismissed(key));
                    }
                }
                Signal::Clicked(_, action) => {
                    let entry = self.shown.remove(&key).expect("just found");
                    self.ringing.0.remove(&key);
                    let answer = if action == CLICK {
                        let lead = Lead { key, app: entry.app, label: entry.label };
                        Answer::Clicked { lead, title: entry.title, conversation: entry.conversation }
                    } else {
                        Answer::Pressed { key, button: action }
                    };
                    let _ = self.answers.send(answer);
                    // It goes from here as a tap closes the phone's shade, which is not
                    // a dismissal: whether a click reads it is for the app to say.
                    let _: Result<(), _> = self.service().method_call(SERVICE, "CloseNotification", (entry.id,));
                }
                Signal::Ended => unreachable!("it is about no notification"),
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use std::{
            path::{Path, PathBuf},
            process::{Child, Command, Stdio},
            sync::{
                Arc,
                atomic::{AtomicBool, Ordering},
            },
            thread::JoinHandle,
        };

        use dbus::channel::Sender as _;
        use tokio::sync::mpsc::unbounded_channel;

        use super::*;
        use crate::features::notifications::{Button, Shown};

        const SOON: Duration = Duration::from_secs(10);

        /// A bus of the test's own in this folder, at an address that is the same each time it starts. As with
        /// KDE's, whatever is asked of a service that is not there waits until it is.
        struct Bus(Child);

        impl Bus {
            fn start(folder: &Path) -> Self {
                let _ = std::fs::remove_dir_all(folder);
                std::fs::create_dir(folder).unwrap();
                std::fs::write(folder.join("waits.service"), format!("[D-BUS Service]\nName={SERVICE}\nExec=/bin/true\n")).unwrap();
                let settings = format!(
                    r#"<busconfig><listen>{}</listen><servicedir>{}</servicedir><policy context="default">
                    <allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy></busconfig>"#,
                    address(folder),
                    folder.display(),
                );
                std::fs::write(folder.join("settings"), settings).unwrap();
                let mut bus = Command::new("dbus-daemon");
                bus.args(["--nofork", "--nopidfile", "--config-file"]).arg(folder.join("settings")).stderr(Stdio::null());
                let bus = Self(bus.spawn().expect("dbus-daemon is there"));
                while Connection::new_address(&address(folder)).is_err() {
                    std::thread::sleep(Duration::from_millis(20));
                }
                bus
            }
        }

        impl Drop for Bus {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        fn address(folder: &Path) -> String {
            format!("unix:path={}", folder.join("bus").display())
        }

        /// A notification service that says what it is asked, until it is let go of.
        struct Service(Arc<AtomicBool>, Option<JoinHandle<()>>);

        impl Service {
            fn start(folder: &Path, says: Sender<String>) -> Self {
                let ends = Arc::new(AtomicBool::new(false));
                let (bus, ended) = (Connection::new_address(&address(folder)).unwrap(), ends.clone());
                let mut last = 0;
                let answer = move |message: dbus::Message, bus: &Connection| {
                    let answer = message.method_return();
                    let answer = match message.member().as_deref() {
                        Some("GetCapabilities") => answer.append1(vec!["actions", "body"]),
                        Some("Notify") => {
                            type Asked = (String, u32, String, String, String, Vec<String>, PropMap, i32);
                            let (_, replaces, _, title, _, _, hints, expires): Asked = message.read_all().unwrap();
                            last = if replaces == 0 { last + 1 } else { replaces };
                            let urgent = dbus::arg::prop_cast::<u8>(&hints, "urgency") == Some(&CRITICAL);
                            let through = if urgent && expires == SHORTLY { " comes through" } else { "" };
                            says.send(format!("{last} {title}{through}")).unwrap();
                            answer.append1(last)
                        }
                        Some("Get") => answer.append1(Variant(true)),
                        _ => {
                            says.send(format!("{} closed", message.read1::<u32>().unwrap())).unwrap();
                            answer
                        }
                    };
                    bus.send(answer).is_ok()
                };
                bus.start_receive(MatchRule::new_method_call(), Box::new(answer));
                bus.request_name(SERVICE, false, true, false).unwrap();
                let runs = std::thread::spawn(move || {
                    while !ended.load(Ordering::Relaxed) && bus.process(Duration::from_millis(20)).is_ok() {}
                });
                Self(ends, Some(runs))
            }
        }

        impl Drop for Service {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
                let _ = self.1.take().unwrap().join();
            }
        }

        fn note(key: &str, title: &str, alert: bool, rings: bool) -> Order {
            let shown = Shown {
                key: key.into(),
                app: "com.example".into(),
                label: "Example".into(),
                title: title.into(),
                text: String::new(),
                alert,
                quiet: false,
                picture: false,
                conversation: None,
            };
            let ringing = rings.then(|| vec![Button { id: "answer", label: "Answer" }]);
            Order::Show(Note { shown, origin: "Phone".into(), icon: None, picture: None, ringing })
        }

        #[test]
        fn files_from_a_phone_that_shows_the_screens_come_through_where_the_desktop_holds_the_rest_back() {
            let folder: PathBuf = std::env::temp_dir().join(format!("orither-held-back-{}", std::process::id()));
            let (at, _bus) = (address(&folder), Bus::start(&folder));
            let (says, said) = mpsc::channel();
            let _service = Service::start(&folder, says);
            let (answers, _answered) = unbounded_channel();
            let shade = Shade::start_on(move || Connection::new_address(&at), answers);
            let show = |key: &str, app: &str| {
                let Order::Show(mut note) = note(key, key, true, false) else { unreachable!() };
                note.shown.app = app.into();
                shade.order(Order::Show(note));
                said.recv_timeout(SOON).expect("the service is asked")
            };
            assert_eq!(show("file", FILES), "1 file");
            let on_show = on_show::OnShow::begin();
            assert_eq!(show("another", FILES), "2 another comes through");
            assert_eq!(show("message", "com.example"), "3 message");
            drop(on_show);
            assert_eq!(show("last", FILES), "4 last");
            let _ = std::fs::remove_dir_all(&folder);
        }

        #[test]
        fn a_service_that_comes_late_or_anew_shows_what_still_rings() {
            let folder: PathBuf = std::env::temp_dir().join(format!("orither-notifications-{}", std::process::id()));
            let at = address(&folder);
            let (answers, _answered) = unbounded_channel();
            // There is no bus yet, as little as a service.
            let shade = Shade::start_on(move || Connection::new_address(&at), answers);
            shade.order(note("chat", "A message", true, false));
            shade.order(note("over", "Somebody", true, true));
            shade.order(note("ada", "A number", true, true));
            shade.order(note("ada", "Ada", false, true));
            shade.order(Order::Close("over".into()));
            let bus = Bus::start(&folder);
            let (says, said) = mpsc::channel();
            let service = Service::start(&folder, says.clone());
            let next = || said.recv_timeout(SOON).expect("the service is asked");
            assert_eq!(next(), "1 Ada");
            shade.order(note("chat", "A message", true, false));
            assert_eq!(next(), "2 A message");
            shade.order(note("ada", "Ada Lovelace", false, true));
            assert_eq!(next(), "1 Ada Lovelace");

            // The desktop's shell starts anew, which takes it a while, and counts from 1 again.
            drop(service);
            std::thread::sleep(CALL_TIMEOUT + Duration::from_millis(500));
            let service = Service::start(&folder, says.clone());
            assert_eq!(next(), "1 Ada Lovelace");
            shade.order(note("chat", "Another one", true, false));
            assert_eq!(next(), "2 Another one");
            shade.order(Order::Close("ada".into()));
            assert_eq!(next(), "1 closed");
            // What was closed stays so, whatever is still said of it.
            shade.order(note("ada", "Ada", false, true));

            drop((service, bus));
            let bus = Bus::start(&folder);
            let _service = Service::start(&folder, says);
            shade.order(note("grace", "Grace", true, true));
            assert_eq!(next(), "1 Grace");
            let (done, stopped) = mpsc::channel();
            shade.order(Order::Stop(done));
            stopped.recv_timeout(SOON).unwrap();
            assert_eq!(next(), "1 closed");
            drop(bus);
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// The desktop's own notifications on Windows: toasts under Orither's name, which say when
/// one is clicked or closed, or one of its buttons pressed. An installed Orither leaves them as
/// it quits, and a click then starts it (`activation.rs`), except those for a phone that rings,
/// which only a running Orither can end. Any other takes its toasts away as it quits, and those a
/// crash left behind as it starts again.
#[cfg(windows)]
mod shade {
    use std::{
        collections::HashMap,
        fs,
        path::{Path, PathBuf},
        sync::mpsc::{self, Receiver, Sender},
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };

    use anyhow::Result;
    use tauri::Manager;
    use tokio::sync::mpsc::UnboundedSender;
    use windows::{
        Data::Xml::Dom::XmlDocument,
        Foundation::{DateTime, IReference, PropertyValue, TypedEventHandler},
        UI::Notifications::{
            NotificationData, NotificationSetting, NotificationUpdateResult, ToastActivatedEventArgs, ToastDismissalReason, ToastDismissedEventArgs,
            ToastFailedEventArgs, ToastNotification, ToastNotificationHistory, ToastNotificationManager, ToastNotifier,
        },
        core::{HSTRING, IInspectable, Interface, h},
    };

    use super::{Answer, Button, Launch, Lead, Note, Order, Phone, Pixels};

    /// How long Windows keeps a notification in the Action Center unless told otherwise.
    const KEPT_FOR: Duration = Duration::from_secs(3 * 24 * 60 * 60);
    /// A second word of one click, as both Windows' ways of telling may bring it.
    const SAME_CLICK: Duration = Duration::from_secs(3);
    /// How long a phone rings at most. One left by an Orither that crashed goes by itself.
    const RINGS_FOR: Duration = Duration::from_secs(3 * 60);
    /// The group of the toasts for the phone's notifications, apart from Orither's others.
    const GROUP: &str = "phone";
    /// The app id a build that is not installed borrows, as it has no Start menu shortcut
    /// to carry its own, the way Tauri's notification plugin does. Its toasts show as PowerShell's.
    const BORROWED: &str = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe";

    pub struct Shade {
        heard: Sender<Heard>,
    }

    impl Shade {
        pub fn start(phone: &Phone, answers: UnboundedSender<Answer>) -> Self {
            let (heard, hearing) = mpsc::channel();
            let pictures = phone.app.path().app_cache_dir().ok().map(|folder| folder.join("notifications"));
            let icon = super::orither_icon(&phone.app);
            let (app, told, installed) = (app_id(phone), heard.clone(), !built());
            std::thread::spawn(move || {
                // The thread that answers COM for as long as Orither runs. A build that is not
                // installed borrows an app id, which is not its to answer for.
                let clicks = told.clone();
                let lasting = installed
                    && crate::activation::listen(&app.to_string(), icon.as_deref(), move |launched| {
                        let _ = clicks.send(Heard::Activated(launched));
                    })
                    .inspect_err(|err| tracing::warn!("no clicks from the Action Center: {err:#}"))
                    .is_ok();
                match Toasts::new(app, pictures, lasting, told, answers) {
                    Ok(toasts) => toasts.run(&hearing),
                    Err(err) => tracing::warn!("no notifications on this desktop: {err:#}"),
                }
            });
            Self { heard }
        }

        pub fn order(&self, order: Order) {
            let _ = self.heard.send(Heard::Order(Box::new(order)));
        }
    }

    /// Who keeps Windows from showing Orither's notifications, if anyone does. Windows often
    /// cannot say for a program from outside the Store, and then nobody is said to.
    pub fn held_back(phone: &Phone) -> Option<&'static str> {
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&app_id(phone)).ok()?;
        match notifier.Setting().ok()? {
            NotificationSetting::DisabledForApplication => Some("app"),
            NotificationSetting::DisabledForUser => Some("user"),
            NotificationSetting::DisabledByGroupPolicy => Some("policy"),
            _ => None,
        }
    }

    /// The app id Orither's installer gives its Start menu shortcut, its bundle identifier.
    /// Windows shows a toast under the name and icon of the shortcut with the toast's app id.
    fn app_id(phone: &Phone) -> HSTRING {
        HSTRING::from(if built() { BORROWED } else { phone.app.config().identifier.as_str() })
    }

    /// Whether this is a build as cargo leaves it, not one the installer put in place.
    fn built() -> bool {
        let exe = std::env::current_exe().ok();
        let folder = exe.as_deref().and_then(Path::parent);
        folder.is_some_and(|folder| folder.ends_with("target/debug") || folder.ends_with("target/release"))
    }

    /// A toast's tag, which Windows keeps to 64 characters, where the phone's keys run longer.
    fn tag(key: &str) -> HSTRING {
        HSTRING::from(&blake3::hash(key.as_bytes()).to_hex()[..32])
    }

    /// Words without the control characters XML forbids, which a toast fails on.
    fn printable(text: &str) -> String {
        text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
    }

    /// A moment as Windows counts it, in tenths of a microsecond since 1601.
    fn windows_time(at: SystemTime) -> DateTime {
        const UNTIL_1970: u64 = 11_644_473_600;
        let since = at.duration_since(UNIX_EPOCH).unwrap_or_default() + Duration::from_secs(UNTIL_1970);
        DateTime { UniversalTime: i64::try_from(since.as_nanos() / 100).unwrap_or(i64::MAX) }
    }

    /// What the toasts' thread hears: orders, and what the user did with a toast, by its serial.
    enum Heard {
        Order(Box<Order>),
        /// A click, with what the toast was launched with.
        Activated(String),
        Closed(u64, ToastDismissalReason),
    }

    /// One of the phone's notifications, as a toast.
    struct Entry {
        /// Which showing of it this is, as Windows may still tell of one it replaced.
        serial: u64,
        toast: ToastNotification,
        tag: HSTRING,
        title: String,
        conversation: Option<String>,
        picture: Option<PathBuf>,
        /// A phone that rings, which only this Orither can say has stopped.
        ringing: bool,
    }

    struct Toasts {
        app: HSTRING,
        group: HSTRING,
        notifier: ToastNotifier,
        history: ToastNotificationHistory,
        /// Where the notifications' pictures go, as a toast shows pictures from files only.
        pictures: Option<PathBuf>,
        shown: HashMap<String, Entry>,
        serial: u64,
        /// Numbers each update, so that Windows never takes an older one for the newer.
        sequence: u32,
        /// Whether a click reaches Orither when its toast's own events do not: from the Action
        /// Center, and after Orither has quit. Its notifications then stay when it does.
        lasting: bool,
        /// The last click, as it was launched.
        clicked: Option<(String, Instant)>,
        heard: Sender<Heard>,
        answers: UnboundedSender<Answer>,
    }

    impl Toasts {
        fn new(app: HSTRING, pictures: Option<PathBuf>, lasting: bool, heard: Sender<Heard>, answers: UnboundedSender<Answer>) -> Result<Self> {
            let notifier = ToastNotificationManager::CreateToastNotifierWithId(&app)?;
            // Toasts from an app id without a Start menu shortcut go nowhere, and nothing says so.
            // Windows often cannot say for an app from outside the Store ("Element not found")
            // even when its toasts show, so only a clear no is worth a warning.
            match notifier.Setting() {
                Ok(NotificationSetting::Enabled) => {}
                Ok(setting) => tracing::warn!("Windows holds back Orither's notifications: {setting:?}"),
                Err(err) => tracing::debug!("whether Windows shows notifications as {app}: {err}"),
            }
            let history = ToastNotificationManager::History()?;
            let group = HSTRING::from(GROUP);
            // Those of an Orither that ended without taking them away lead nowhere, unless a
            // click can start it again.
            if !lasting && let Err(err) = history.RemoveGroupWithId(&group, &app) {
                tracing::debug!("clearing old notifications: {err}");
            }
            if let Some(folder) = &pictures {
                forget_old_pictures(folder, if lasting { KEPT_FOR } else { Duration::ZERO });
            }
            Ok(Self { app, group, notifier, history, pictures, shown: HashMap::new(), serial: 0, sequence: 0, lasting, clicked: None, heard, answers })
        }

        fn run(mut self, hearing: &Receiver<Heard>) {
            while let Ok(heard) = hearing.recv() {
                match heard {
                    Heard::Order(order) => match *order {
                        Order::Stop(done) => {
                            if self.lasting {
                                self.stop_ringing();
                            } else {
                                self.close_all();
                            }
                            let _ = done.send(());
                            return;
                        }
                        order => self.follow(order),
                    },
                    Heard::Activated(launched) => self.activated(launched),
                    Heard::Closed(serial, reason) => self.closed(serial, reason),
                }
            }
        }

        fn follow(&mut self, order: Order) {
            let done = match order {
                Order::Show(note) => self.show(note),
                Order::Close(key) => {
                    self.close(&key);
                    Ok(())
                }
                Order::Keep { phone, keys } => {
                    let gone: Vec<String> =
                        self.shown.keys().filter(|key| key.starts_with(&phone) && !keys.contains(*key)).cloned().collect();
                    gone.iter().for_each(|key| self.close(key));
                    self.close_left_over(&phone, &keys).map_err(Into::into)
                }
                Order::CloseAll | Order::Stop(_) => {
                    self.close_all();
                    Ok(())
                }
            };
            if let Err(err) = done {
                tracing::warn!("showing a notification: {err:#}");
            }
        }

        fn show(&mut self, note: Note) -> Result<()> {
            let Note { shown, origin, icon, picture, ringing } = note;
            let title = if shown.title.is_empty() { shown.label.clone() } else { shown.title.clone() };
            // An update that asks for no attention changes the words where they show, and brings nothing back.
            if !shown.alert {
                return self.update(&shown.key, title, &shown.text, shown.conversation);
            }
            let picture = picture.and_then(|picture| self.keep_picture(&picture));
            let logo = picture.as_deref().map(|path| (path, true)).or_else(|| icon.as_deref().map(|path| (path, false)));
            // Orither's own come from Orither, which needs saying once.
            let attribution = if shown.label == origin { origin } else { format!("{} · {origin}", shown.label) };
            self.serial += 1;
            let launched = |button: Option<&Button>| {
                let launched = Launch {
                    key: shown.key.clone(),
                    app: shown.app.clone(),
                    label: shown.label.clone(),
                    title: title.clone(),
                    conversation: shown.conversation.clone(),
                    showing: self.serial,
                    button: button.map(|button| button.id.into()),
                };
                launched.write()
            };
            let buttons: Option<Vec<_>> = ringing.map(|buttons| buttons.into_iter().map(|button| (button.clone(), launched(Some(&button)))).collect());
            let launched = launched(None);
            let content = XmlDocument::new()?;
            content.LoadXml(&HSTRING::from(super::toast(&launched, logo, &printable(&attribution), shown.quiet, buttons.as_deref())))?;
            let toast = ToastNotification::CreateToastNotification(&content)?;
            let tag = tag(&shown.key);
            // A toast with the same tag and group takes the place of the one before, in the Action Center too.
            toast.SetTag(&tag)?;
            toast.SetGroup(&self.group)?;
            // Quiet ones go to the Action Center without popping up, as on the phone they are only listed.
            toast.SetSuppressPopup(shown.quiet)?;
            toast.SetData(&self.data(&title, &shown.text)?)?;
            if buttons.is_some() {
                let ends = windows_time(SystemTime::now() + RINGS_FOR);
                toast.SetExpirationTime(&PropertyValue::CreateDateTime(ends)?.cast::<IReference<DateTime>>()?)?;
            }
            self.hear(&toast, self.serial, launched)?;
            self.notifier.Show(&toast)?;
            let entry = Entry { serial: self.serial, toast, tag, title, conversation: shown.conversation, picture, ringing: buttons.is_some() };
            if let Some(before) = self.shown.insert(shown.key, entry) {
                self.forget_picture(before.picture);
            }
            Ok(())
        }

        fn update(&mut self, key: &str, title: String, text: &str, conversation: Option<String>) -> Result<()> {
            let Some(tag) = self.shown.get(key).map(|entry| entry.tag.clone()) else {
                return Ok(());
            };
            let data = self.data(&title, text)?;
            let updated = self.notifier.UpdateWithTagAndGroup(&data, &tag, &self.group)?;
            if updated == NotificationUpdateResult::Succeeded {
                if let Some(entry) = self.shown.get_mut(key) {
                    (entry.title, entry.conversation) = (title, conversation);
                }
            } else if updated == NotificationUpdateResult::NotificationNotFound {
                // Cleared from the Action Center, which Windows tells only apps from the Store.
                if let Some(entry) = self.shown.remove(key) {
                    self.forget_picture(entry.picture);
                }
            } else {
                tracing::warn!("updating a notification: Windows did not take the update");
            }
            Ok(())
        }

        /// The words a toast shows, for the places its content leaves for them.
        fn data(&mut self, title: &str, text: &str) -> windows::core::Result<NotificationData> {
            let data = NotificationData::new()?;
            let values = data.Values()?;
            values.Insert(&HSTRING::from("title"), &HSTRING::from(printable(title)))?;
            values.Insert(&HSTRING::from("text"), &HSTRING::from(printable(text)))?;
            self.sequence = self.sequence.wrapping_add(1).max(1);
            data.SetSequenceNumber(self.sequence)?;
            Ok(data)
        }

        /// Has Windows tell this thread when the toast is clicked or closed. It calls from
        /// threads of its own, and about a toast it replaced as well.
        fn hear(&self, toast: &ToastNotification, serial: u64, launched: String) -> Result<()> {
            let heard = self.heard.clone();
            toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, activated| {
                // What was launched is the toast's own words, or those of the button pressed.
                let said = activated.as_ref().and_then(|args| args.cast::<ToastActivatedEventArgs>().ok()?.Arguments().ok());
                let said = said.map(|said| said.to_string()).filter(|said| !said.is_empty());
                let _ = heard.send(Heard::Activated(said.unwrap_or_else(|| launched.clone())));
                Ok(())
            }))?;
            let heard = self.heard.clone();
            toast.Dismissed(&TypedEventHandler::<ToastNotification, ToastDismissedEventArgs>::new(move |_, dismissed| {
                if let Some(reason) = dismissed.as_ref().and_then(|dismissed| dismissed.Reason().ok()) {
                    let _ = heard.send(Heard::Closed(serial, reason));
                }
                Ok(())
            }))?;
            toast.Failed(&TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(|_, failed| {
                match failed.as_ref().and_then(|failed| failed.ErrorCode().ok()) {
                    Some(code) => tracing::warn!("showing a notification: {}", code.message()),
                    None => tracing::warn!("showing a notification: Windows did not show it"),
                }
                Ok(())
            }))?;
            Ok(())
        }

        fn find(&self, serial: u64) -> Option<String> {
            self.shown.iter().find(|(_, entry)| entry.serial == serial).map(|(key, _)| key.clone())
        }

        fn activated(&mut self, launched: String) {
            if self.clicked.as_ref().is_some_and(|(before, at)| *before == launched && at.elapsed() < SAME_CLICK) {
                return;
            }
            let Ok(Launch { key, app, label, title, conversation, button, .. }) = serde_json::from_str(&launched) else {
                tracing::warn!("a click on a notification that says nothing Orither knows");
                return;
            };
            self.clicked = Some((launched, Instant::now()));
            // It goes from here as a tap closes the phone's shade, which is not a dismissal:
            // whether a click reads it is for the app to say. One shown before Orither was
            // last started is not among these, and goes with the click.
            let (title, conversation) = match self.shown.remove(&key) {
                Some(entry) => {
                    self.take_away(&entry);
                    self.forget_picture(entry.picture);
                    (entry.title, entry.conversation)
                }
                None => (title, conversation),
            };
            let _ = self.answers.send(match button {
                Some(button) => Answer::Pressed { key, button },
                None => Answer::Clicked { lead: Lead { key, app, label }, title, conversation },
            });
        }

        /// Closes those of one phone, shown before Orither was last started, that are gone
        /// from the phone by now.
        fn close_left_over(&self, phone: &str, keys: &std::collections::HashSet<String>) -> windows::core::Result<()> {
            if !self.lasting {
                return Ok(());
            }
            for toast in self.history.GetHistoryWithId(&self.app)? {
                let launched = toast.Content()?.DocumentElement()?.GetAttribute(h!("launch"))?.to_string();
                let Ok(Launch { key, .. }) = serde_json::from_str(&launched) else { continue };
                if key.starts_with(phone) && !keys.contains(&key) {
                    self.history.RemoveGroupedTagWithId(&toast.Tag()?, &self.group, &self.app)?;
                }
            }
            Ok(())
        }

        fn closed(&mut self, serial: u64, reason: ToastDismissalReason) {
            // One that timed out waits in the Action Center, where a click opens it all the same,
            // and one hidden was hidden by Orither, or replaced.
            if reason != ToastDismissalReason::UserCanceled {
                return;
            }
            let Some((key, entry)) = self.find(serial).and_then(|key| self.shown.remove_entry(&key)) else {
                return;
            };
            self.take_away(&entry);
            self.forget_picture(entry.picture);
            let _ = self.answers.send(Answer::Dismissed(key));
        }

        fn close(&mut self, key: &str) {
            if let Some(entry) = self.shown.remove(key) {
                self.take_away(&entry);
                self.forget_picture(entry.picture);
            }
        }

        /// Takes away the phones that ring, which nothing would once Orither has quit.
        fn stop_ringing(&mut self) {
            let keys: Vec<String> = self.shown.iter().filter(|(_, entry)| entry.ringing).map(|(key, _)| key.clone()).collect();
            keys.iter().for_each(|key| self.close(key));
        }

        fn close_all(&mut self) {
            for entry in std::mem::take(&mut self.shown).into_values() {
                let _ = self.notifier.Hide(&entry.toast);
            }
            if let Err(err) = self.history.RemoveGroupWithId(&self.group, &self.app) {
                tracing::warn!("closing the notifications: {err}");
            }
            if let Some(folder) = &self.pictures {
                forget_old_pictures(folder, Duration::ZERO);
            }
        }

        /// Takes a toast off the screen and out of the Action Center.
        fn take_away(&self, entry: &Entry) {
            // Hiding fails for a toast that is no longer on the screen, which is no matter.
            let _ = self.notifier.Hide(&entry.toast);
            if let Err(err) = self.history.RemoveGroupedTagWithId(&entry.tag, &self.group, &self.app) {
                tracing::warn!("closing a notification: {err}");
            }
        }

        /// Writes a notification's picture for a toast to show, named after what it shows, as
        /// Windows may show a picture it read before under the same name.
        fn keep_picture(&self, picture: &Pixels) -> Option<PathBuf> {
            let folder = self.pictures.as_ref()?;
            let png = super::png(picture)?;
            let path = folder.join(format!("{}.png", blake3::hash(&png).to_hex()));
            let written = fs::create_dir_all(folder).and_then(|()| if path.exists() { Ok(()) } else { fs::write(&path, &png) });
            match written {
                Ok(()) => Some(path),
                Err(err) => {
                    tracing::warn!("keeping a notification's picture: {err}");
                    None
                }
            }
        }

        /// Deletes a picture no toast shows any longer.
        fn forget_picture(&self, picture: Option<PathBuf>) {
            if let Some(picture) = picture
                && !self.shown.values().any(|entry| entry.picture.as_ref() == Some(&picture))
            {
                let _ = fs::remove_file(picture);
            }
        }
    }

    /// Deletes the pictures that no toast in the Action Center can still show, but for
    /// Orither's own icon, which its registration names.
    fn forget_old_pictures(folder: &Path, older_than: Duration) {
        for file in fs::read_dir(folder).into_iter().flatten().flatten() {
            let age = file.metadata().and_then(|about| about.modified()).ok().and_then(|at| at.elapsed().ok());
            if file.file_name() != "orither.png" && age.is_none_or(|age| age >= older_than) {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}

/// On macOS they show through Tauri, which hears no clicks.
#[cfg(not(any(target_os = "linux", windows)))]
mod shade {
    use tauri::AppHandle;
    use tauri_plugin_notification::NotificationExt;
    use tokio::sync::mpsc::UnboundedSender;

    use super::{Answer, Order, Phone};

    pub fn held_back(_phone: &Phone) -> Option<&'static str> {
        None
    }

    pub struct Shade {
        app: AppHandle,
    }

    impl Shade {
        pub fn start(phone: &Phone, _answers: UnboundedSender<Answer>) -> Self {
            Self { app: phone.app.clone() }
        }

        pub fn order(&self, order: Order) {
            match order {
                Order::Show(note) if note.shown.alert && !note.shown.quiet => {
                    let shown = note.shown;
                    let title = if shown.title.is_empty() { shown.label } else { shown.title };
                    if let Err(err) = self.app.notification().builder().title(title).body(shown.text).show() {
                        tracing::warn!("showing a notification: {err}");
                    }
                }
                Order::Stop(done) => {
                    let _ = done.send(());
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_orithers_own_notifications_open_a_page_or_files() {
        let phone = super::super::tests::phone(1);
        let theirs = scoped(&phone, "own/1");
        for app in [FILES.to_owned(), opens("settings"), "com.example.app".to_owned()] {
            assert_eq!(opened_by(&theirs, &app), Some(Opens::App(phone, "own/1")), "{app}");
        }
        assert_eq!(opened_by("own/share/1", FILES), Some(Opens::Files));
        assert_eq!(opened_by("own/window/1", &opens("home")), Some(Opens::Page("home")));
        assert_eq!(opened_by("own/1", "com.whatsapp"), Some(Opens::WhatsApp));
        assert_eq!(opened_by(&theirs, "com.whatsapp"), Some(Opens::WhatsApp));
    }

    #[test]
    fn reads_a_picture_as_rows_of_pixels() {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 2, 3);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&[200; 2 * 3 * 3]).unwrap();
        let picture = pixels(&png).unwrap();
        assert_eq!((picture.width, picture.height, picture.row), (2, 3, 8));
        assert_eq!(&picture.data[..4], &[200, 200, 200, 255]);
        assert_eq!(picture.data.len(), 2 * 3 * 4);
        assert!(pixels(b"not a picture").is_none());
    }

    #[test]
    fn writes_a_picture_back_as_png() {
        let picture = Pixels { width: 2, height: 1, row: 8, data: vec![1, 2, 3, 4, 5, 6, 7, 8] };
        let again = pixels(&png(&picture).unwrap()).unwrap();
        assert_eq!((again.width, again.height, again.row, &again.data), (2, 1, 8, &picture.data));
        assert!(png(&Pixels { row: 9, ..picture }).is_none());
    }

    #[test]
    fn a_toast_binds_its_words_and_escapes_the_rest() {
        let logo = std::path::Path::new(r"C:\Users\Ada & Bo\cache\a.png");
        let xml = toast(r#"{"key":"a"}"#, Some((logo, true)), "Mail <work> · Ada's phone", false, None);
        assert!(xml.starts_with(r#"<toast launch="{&quot;key&quot;:&quot;a&quot;}"><visual><binding template="ToastGeneric">"#));
        assert!(xml.contains(r#"<image placement="appLogoOverride" hint-crop="circle" src="file:///C:\Users\Ada &amp; Bo\cache\a.png"/>"#));
        assert!(xml.contains("<text>{title}</text><text>{text}</text>"));
        assert!(xml.contains(r#"<text placement="attribution">Mail &lt;work&gt; · Ada's phone</text>"#));
        assert!(!xml.contains("<audio"));
        let marked = std::path::Path::new(r"C:\Users\a\100% #2\a.png");
        assert!(toast("", Some((marked, false)), "Mail", true, None).contains(r#"src="file:///C:\Users\a\100%25 %232\a.png""#));
        let xml = toast("", Some((logo, false)), "Mail", true, None);
        assert!(xml.contains(r#"<image placement="appLogoOverride" src="#));
        assert!(xml.ends_with(r#"</binding></visual><audio silent="true"/></toast>"#));
        assert!(!toast("", None, "Mail", false, None).contains("<image"));
    }

    #[test]
    fn a_ringing_phone_stays_on_the_screen_with_its_buttons() {
        let answer = (Button { id: "answer", label: "Answer" }, r#"{"button":"answer"}"#.to_owned());
        let decline = (Button { id: "decline", label: "Decline" }, r#"{"button":"decline"}"#.to_owned());
        let xml = toast("", None, "Ada's phone", false, Some(&[answer, decline]));
        assert!(xml.starts_with(r#"<toast launch="" scenario="incomingCall" useButtonStyle="true"><visual>"#));
        let buttons = concat!(
            r#"<actions><action content="Answer" arguments="{&quot;button&quot;:&quot;answer&quot;}" hint-buttonStyle="Success"/>"#,
            r#"<action content="Decline" arguments="{&quot;button&quot;:&quot;decline&quot;}" hint-buttonStyle="Critical"/></actions>"#
        );
        assert!(xml.contains(buttons), "{xml}");
        assert!(xml.contains(r#"loop="false""#));
        // Without anything to press, Windows would not keep it on the screen.
        assert!(toast("", None, "Ada's phone", false, Some(&[])).contains(r#"<action activationType="system" arguments="dismiss" content=""/>"#));
        assert!(!toast("", None, "Mail", false, None).contains("scenario"));
    }

    #[test]
    fn a_toast_is_launched_with_all_a_click_needs_and_not_too_much() {
        let files: Vec<String> = (0..200).map(|number| format!(r"C:\Users\Ada\Downloads\photo {number}.jpg")).collect();
        let launched = Launch {
            key: "own/files/1".into(),
            app: FILES.into(),
            label: "Orither".into(),
            title: "long ".repeat(100),
            conversation: serde_json::to_string(&files).ok(),
            showing: 7,
            button: None,
        }
        .write();
        assert!(launched.len() < 2500, "{}", launched.len());
        let read: Launch = serde_json::from_str(&launched).unwrap();
        assert_eq!((read.key.as_str(), read.title.chars().count()), ("own/files/1", LAUNCH_WORDS));
        let named: Vec<String> = serde_json::from_str(&read.conversation.unwrap()).unwrap();
        assert!(named.len() > 10 && named == files[..named.len()], "{}", named.len());
    }

    fn shown(key: &str, text: &str) -> Shown {
        Shown {
            key: key.into(),
            app: "com.example".into(),
            label: "Example".into(),
            title: "Ada".into(),
            text: text.into(),
            alert: true,
            quiet: false,
            picture: false,
            conversation: None,
        }
    }

    #[test]
    fn a_notification_posted_again_unchanged_shows_once() {
        let (mut memory, now) = (Memory::default(), Instant::now());
        assert_eq!(memory.heed(&shown("a", "Hi"), now), Heed::Show);
        assert_eq!(memory.heed(&shown("a", "Hi"), now), Heed::Skip);
        assert_eq!(memory.heed(&shown("a", "Hi"), now + BURST * 6), Heed::Skip);
        assert_eq!(memory.heed(&shown("a", "Hi\nAre you there?"), now), Heed::Show);
        assert_eq!(memory.heed(&shown("a", "Hi\nAre you there?"), now), Heed::Skip);
        let pictured = Shown { picture: true, ..shown("a", "Hi\nAre you there?") };
        assert_eq!(memory.heed(&pictured, now), Heed::Show);
    }

    #[test]
    fn one_removed_from_the_phone_shows_again_when_posted_again() {
        let (mut memory, now) = (Memory::default(), Instant::now());
        assert_eq!(memory.heed(&shown("a", "Hi"), now), Heed::Show);
        memory.removed("a");
        assert_eq!(memory.heed(&shown("a", "Hi"), now + BURST), Heed::Show);
    }

    #[test]
    fn a_burst_pops_up_only_the_first_few() {
        let (mut memory, now) = (Memory::default(), Instant::now());
        let heeded: Vec<Heed> = (0..6).map(|n| memory.heed(&shown(&n.to_string(), "Hi"), now)).collect();
        assert_eq!(heeded, [Heed::Show, Heed::Show, Heed::Show, Heed::Hush, Heed::Hush, Heed::Hush]);
        // One that popped up still shows its changes, without taking more room.
        assert_eq!(memory.heed(&shown("0", "Hi again"), now), Heed::Show);
        assert_eq!(memory.heed(&shown("6", "Hi"), now + BURST / 2), Heed::Hush);
        assert_eq!(memory.heed(&shown("7", "Hi"), now + BURST), Heed::Show);
    }

    #[test]
    fn quiet_ones_and_updates_that_ask_for_no_attention_take_no_room() {
        let (mut memory, now) = (Memory::default(), Instant::now());
        for n in 0..5 {
            assert_eq!(memory.heed(&Shown { quiet: true, ..shown(&format!("quiet {n}"), "Hi") }, now), Heed::Show);
            assert_eq!(memory.heed(&Shown { alert: false, ..shown(&format!("update {n}"), "Hi") }, now), Heed::Show);
        }
        assert_eq!(memory.heed(&shown("loud", "Hi"), now), Heed::Show);
    }

    /// The public keys of RFC 8032's first two Ed25519 test vectors.
    fn phones() -> (PeerId, PeerId) {
        let first = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a".parse().unwrap();
        let second = "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c".parse().unwrap();
        (first, second)
    }

    #[test]
    fn what_the_phone_has_as_it_reconnects_does_not_pop_up_again() {
        let (mut memory, now) = (Memory::default(), Instant::now());
        let (phone, _) = phones();
        let on = |key: &str, text: &str| shown(&scoped(&phone, key), text);
        memory.heed(&on("shown", "Hi"), now);
        memory.heed(&on("gone", "Hi"), now);
        let listed = [on("shown", "Hi"), on("came meanwhile", "Hello")];
        let keys = listed.iter().map(|shown| shown.key.clone()).chain([scoped(&phone, "odd")]).collect();
        memory.connected(&scoped(&phone, ""), &keys, &listed);
        let later = now + BURST;
        assert_eq!(memory.heed(&on("shown", "Hi"), later), Heed::Skip);
        assert_eq!(memory.heed(&on("came meanwhile", "Hello"), later), Heed::Skip);
        assert_eq!(memory.heed(&on("came meanwhile", "Hello\nAnyone?"), later), Heed::Show);
        assert_eq!(memory.heed(&on("gone", "Hi"), later), Heed::Show);
    }

    #[test]
    fn a_phone_that_reconnects_leaves_the_other_phones_notifications_alone() {
        let (mut memory, now) = (Memory::default(), Instant::now());
        let (work, personal) = phones();
        // The same app gives the same key on both phones.
        memory.heed(&shown(&scoped(&work, "0|com.whatsapp|1|null|10123"), "Hi"), now);
        memory.heed(&shown(&scoped(&personal, "0|com.whatsapp|1|null|10123"), "Hi"), now);
        memory.connected(&scoped(&work, ""), &HashSet::new(), &[]);
        let later = now + BURST;
        assert_eq!(memory.heed(&shown(&scoped(&personal, "0|com.whatsapp|1|null|10123"), "Hi"), later), Heed::Skip);
        assert_eq!(memory.heed(&shown(&scoped(&work, "0|com.whatsapp|1|null|10123"), "Hi"), later), Heed::Show);
    }

    #[test]
    fn a_key_here_names_its_phone_and_the_phones_own_key() {
        let (phone, other) = phones();
        let key = scoped(&phone, "0|com.example|7|a/b tag|10234");
        assert_eq!(unscoped(&key), Some((phone, "0|com.example|7|a/b tag|10234")));
        assert!(key.starts_with(&scoped(&phone, "")));
        assert!(!key.starts_with(&scoped(&other, "")));
        assert_eq!(unscoped("0|com.example|7|null|10234"), None);
    }
}
