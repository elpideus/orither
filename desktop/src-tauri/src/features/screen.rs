//! Shows the phone on this computer: its whole screen, or a single app running
//! on a display of its own. Either way the phone captures and encodes, and a
//! window in a process of its own decodes and draws, see [`orither_viewer`].
//!
//! An app can also come over from the phone while it runs. It then moves to the
//! window's display as it is, and back to the phone when the window closes. Or
//! it opens from one of its notifications, where the notification leads.

use std::{
    collections::{HashMap, HashSet},
    env, fs,
    ops::ControlFlow,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use orither_link::{PeerId, Route, Session, video};
use orither_viewer::{self as viewer, Options, control};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{Manager, async_runtime};
use tokio::{
    io::{self, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command},
    sync::mpsc::{Sender, channel},
    time,
};

use super::{Feature, Phone, devices::tidy, helper::{ensure_able, ensure_engine}, notifications::{self, Own, OwnNote}, transfer::file_name};
use package::Package;
use crate::VIEWER;

/// The size an app's display starts at, unless its window says otherwise.
const APP_DISPLAY: (u32, u32) = (1100, 720);
/// The density of an app's display, at which an app lays itself out as on a tablet.
const APP_DPI: u32 = 200;
/// Apps that take part of their sizes from the phone's own screen, whatever display they are on, and the
/// rest from their window's. Only at the phone's own density do both fit together, which costs the phone
/// many more pixels, so the others go without. Android tells nobody which apps these are: each was seen.
const SIZED_BY_THE_PHONE: [&str; 1] = ["com.instagram.android"];
/// Names one more such app, for trying this without an account.
const ALSO_SIZED_BY_THE_PHONE: &str = "ORITHER_TEST_PHONE_DENSITY";
/// How long a new window may take to say how large it is.
const SIZED_WITHIN: Duration = Duration::from_secs(3);
/// How long a window that lost its picture may take to end.
const ENDS_WITHIN: Duration = Duration::from_secs(2);
/// How long a window waits for a phone whose link has ended. By another way it is mostly back within a few
/// seconds, but over the internet it took 14.
const BACK_WITHIN: Duration = Duration::from_secs(30);
const LOOK_EVERY: Duration = Duration::from_millis(200);
/// How much of the video may wait to become whole packets.
const VIDEO_BUFFER: usize = 64 * 1024;
/// How long after a capture's end the phone's word may still come of why.
const WORD_WITHIN: Duration = Duration::from_millis(300);
/// A window opens without its app's icon rather than waiting longer for it.
const ICON_WITHIN: Duration = Duration::from_secs(2);
/// What a person reads when the window's process fails.
const NO_WINDOW_HERE: &str = "Orither could not open a window for your phone's screen. The log file says why.";
/// How often an open window asks whether its clicks reach the phone, and how long an answer may take.
const TOUCH_CHECK_EVERY: Duration = Duration::from_secs(3);
const TOUCH_ANSWER_WITHIN: Duration = Duration::from_secs(2);
/// Video encoders take sizes in multiples of this.
const ALIGNMENT: u32 = 8;
/// The bit rate and the longest side of a picture that a route can carry.
/// Bluetooth moves about 500 kbit/s. Should the link carry less than the phone
/// sends, the phone drops pictures to stay live (see `orither_link::video`), so
/// these stay at what a route usually manages rather than at its best.
fn quality(route: Route) -> (u32, u32) {
    match route {
        // A phone's encoder at its own size, with room to spare on the cable.
        Route::Cable => (16_000_000, 2560),
        Route::Local => (8_000_000, 1920),
        Route::Internet => (6_000_000, 1920),
        Route::Relay => (4_000_000, 1920),
        Route::Nearby => (350_000, 960),
    }
}

/// The longest side of an app's display. An app fills its window at the window's own size, also on a wide
/// screen, and mostly stands still, so it may be larger than what moves all the while.
fn app_max_size(route: Route) -> u32 {
    match route {
        Route::Cable | Route::Local | Route::Internet => 3440,
        Route::Relay | Route::Nearby => quality(route).1,
    }
}

/// The size of an app's display for a window. Where that is more than the route carries, the phone makes it
/// smaller in the same shape, and its density with it.
fn display_size((width, height): (u32, u32)) -> (u32, u32) {
    let align = |side: u32| (side / ALIGNMENT * ALIGNMENT).max(ALIGNMENT);
    (align(width), align(height))
}

/// One phone screen on its way to one window.
struct Showing {
    options: Vec<String>,
    window: Options,
    /// What of the phone's `access/list` it takes.
    thing: &'static str,
    /// Sent to the phone before the first frame and after the window closes.
    first: Vec<Vec<u8>>,
    last: Vec<Vec<u8>>,
    /// The app that the window is for, by its package.
    app: Option<String>,
    /// That app already running on the phone, to move onto the window's display.
    task: Option<i64>,
    /// A notification to follow on the window's display.
    lead: Option<Lead>,
}

/// How a window's time ended, unless it failed.
#[derive(Clone, Copy)]
enum Ended {
    /// It was closed here, or its phone was unlinked.
    Closed,
    /// Its capture was stopped on the phone.
    Stopped,
    /// The phone was away for longer than [`BACK_WITHIN`].
    Away,
}

/// Why a capture ended, where the phone says it.
#[derive(Clone, Copy, PartialEq)]
enum Said {
    /// The person turned its question down.
    Refused,
    /// Another computer has it now.
    Taken,
}

/// The app in front on the phone, as the phone describes it.
#[derive(Deserialize)]
struct Front {
    task: i64,
    package: Package,
    label: String,
}

impl Showing {
    fn common() -> Vec<String> {
        [
            "video_codec=h264",
            "audio=false",
            "control=true",
            "send_device_meta=false",
            "send_dummy_byte=false",
            "clipboard_autosync=false",
            "power_on=true",
            "keep_active=true",
        ]
        .map(str::to_owned)
        .into()
    }

    fn mirror(title: String, screen_off: bool) -> Self {
        let (first, last) = if screen_off {
            (vec![control::display_power(false)], vec![control::display_power(true)])
        } else {
            (Vec::new(), Vec::new())
        };
        let window = Options { title, app_id: "orither-mirror".into(), icon: None, flex: false, bit_rate: 0 };
        Self { options: Self::common(), window, thing: "screen", first, last, app: None, task: None, lead: None }
    }

    /// An app on a display of its own, which follows the size of its window.
    fn own_display(package: &Package, label: String, icon: Option<PathBuf>) -> Self {
        let mut options = Self::common();
        options.extend(["flex_display=true", "vd_system_decorations=false"].map(str::to_owned));
        if SIZED_BY_THE_PHONE.contains(&&**package) || env::var(ALSO_SIZED_BY_THE_PHONE).is_ok_and(|also| also == **package) {
            // A phone whose Orither is older ignores it.
            options.push("phone_density=true".into());
        }
        let window = Options { title: tidy(&label), app_id: app_id(package), icon, flex: true, bit_rate: 0 };
        let app = Some(package.to_string());
        Self { options, window, thing: "app-windows", first: Vec::new(), last: Vec::new(), app, task: None, lead: None }
    }

    /// An app that already runs on the phone. Its display hands it back to the
    /// phone when it goes away, so closing the window loses nothing.
    fn hand_off(front: Front, icon: Option<PathBuf>) -> Self {
        let mut showing = Self::own_display(&front.package, front.label, icon);
        showing.options.push("vd_destroy_content=false".into());
        showing.task = Some(front.task);
        showing
    }

    /// An app opened from one of its notifications.
    fn led(package: &Package, lead: Lead, icon: Option<PathBuf>) -> Self {
        let mut showing = Self::own_display(package, lead.label.clone(), icon);
        showing.lead = Some(lead);
        showing
    }

    /// What its window shows, as a message names it.
    fn what(&self) -> String {
        let title = &self.window.title;
        if self.app.is_some() { title.clone() } else { format!("{title}'s screen") }
    }

    /// What the UI needs to open it again: the app, or null for the phone's screen.
    fn again(&self) -> Value {
        json!({ "app": self.app.as_ref().map(|package| json!({ "package": package, "label": self.window.title })) })
    }

    /// Runs until the window closes, the phone ends it, or its link is gone for good. `opened` learns
    /// the window's process, and `captured` the phone's name for each capture, and when one is lost.
    async fn run(
        mut self,
        phone: &Phone,
        session: Session,
        opened: impl FnOnce(Option<u32>) + Send,
        captured: impl Fn(Option<&Value>) + Send + Sync,
    ) -> Result<Ended> {
        let mut viewer = Command::new(env::current_exe()?)
            .arg(VIEWER)
            .args(self.window.to_args())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .context("opening the window")?;
        opened(viewer.id());
        let said = async_runtime::spawn(hear(viewer.stderr.take().context("no way to hear the window")?));
        let pictures = feed(viewer.stdin.take().context("no way to reach the window")?);
        let input = viewer.stdout.take().context("no way to reach the window")?;
        let pane = Pane { pictures, input, early: Vec::new(), begun: false };
        let shown = self.converse(phone, session, pane, captured).await;
        // A window that could not open is the reason for whatever followed from it.
        ended_well(&mut viewer, said).await?;
        shown
    }

    /// Shows one capture after the other: each ends with the link it was asked for on, and the phone
    /// goes on by another one, as when its cable is pulled.
    async fn converse(
        &mut self,
        phone: &Phone,
        mut session: Session,
        mut pane: Pane,
        captured: impl Fn(Option<&Value>) + Send + Sync,
    ) -> Result<Ended> {
        // The window opens first, so that the display starts at the window's size
        // and an app adapts to the computer once rather than again a moment later.
        if self.window.flex {
            let Some((size, scale)) = first_size(&mut pane.input, &mut pane.early).await else { return Ok(Ended::Closed) };
            let (width, height) = display_size(size);
            self.options.push(format!("new_display={width}x{height}/{}", display_dpi(scale)));
        }
        loop {
            let shown = self.capture(&session, &mut pane, &captured).await;
            // Whatever ended it while the link holds is meant: the window closed, or the phone said no.
            if session.is_alive() {
                return shown;
            }
            captured(None);
            tracing::info!("the link ended under a window, which waits for the next one");
            match self.wait_for(phone, session.peer(), &mut pane).await? {
                ControlFlow::Continue(back) => session = back,
                ControlFlow::Break(ended) => return Ok(ended),
            }
        }
    }

    /// Waits until a phone whose link ended is back, which its window shows, or until nobody waits any more.
    async fn wait_for(&self, phone: &Phone, peer: PeerId, pane: &mut Pane) -> Result<ControlFlow<Ended, Session>> {
        if pane.begun && pane.pictures.send(viewer::lost()).await.is_err() {
            return Ok(ControlFlow::Break(Ended::Closed));
        }
        let linked = async {
            // One that was unlinked meanwhile does not come back.
            while phone.node.peers().iter().any(|status| status.peer.id == peer) {
                if let Some(session) = phone.node.session(&peer) {
                    return Some(session);
                }
                time::sleep(LOOK_EVERY).await;
            }
            None
        };
        let back = async {
            let session = match time::timeout(BACK_WITHIN, linked).await {
                Ok(Some(session)) => session,
                Ok(None) => return Ok(ControlFlow::Break(Ended::Closed)),
                Err(_) => return Ok(ControlFlow::Break(Ended::Away)),
            };
            // On some phones pulling the cable ends the helper too. A link that is gone again is seen by whoever uses it.
            match ensure_able(phone, &session, self.thing).await {
                Err(err) if session.is_alive() => Err(err),
                _ => Ok(ControlFlow::Continue(session)),
            }
        };
        while_open(&mut pane.input, &mut pane.early, back).await.unwrap_or(Ok(ControlFlow::Break(Ended::Closed)))
    }

    async fn capture(&mut self, session: &Session, pane: &mut Pane, captured: &(impl Fn(Option<&Value>) + Send + Sync)) -> Result<Ended> {
        let (bit_rate, max_size) = quality(session.route());
        let max_size = if self.window.flex { app_max_size(session.route()) } else { max_size };
        let fitted = [format!("video_bit_rate={bit_rate}"), format!("max_size={max_size}")];
        let options: Vec<_> = self.options.iter().chain(&fitted).collect();
        let capture = session.call("screen", "start", json!({ "options": options, "channels": 2, "app": self.app })).await?;
        captured(Some(&capture));
        let shown = self.show(session, &capture, bit_rate, pane).await;
        let session = session.clone();
        let stop = async move { session.call("screen", "stop", json!({ "session": capture })).await };
        if matches!(shown, Ok(Ended::Closed)) {
            // On a link that has fallen silent the answer never comes, and until it did the closed window
            // would count as open, which swallows the click that opens it again.
            async_runtime::spawn(stop);
        } else {
            // By its answer it is known whether the link still holds.
            let _ = stop.await;
        }
        shown
    }

    async fn show(&mut self, session: &Session, capture: &Value, bit_rate: u32, pane: &mut Pane) -> Result<Ended> {
        let Pane { pictures, input, early, begun } = pane;
        // The phone names its codec once it can take a resize. One sent before
        // that stops the capture, and the window sends its size as it opens.
        let starting = async {
            let attach = json!({ "session": capture, "channel": 0, "paced": true });
            let mut video = session.open("screen", "attach", attach).await?;
            let steering = session.open("screen", "attach", json!({ "session": capture, "channel": 1 })).await?;
            let start = video::start(&mut video.recv).await.context("the phone's capture stopped as it started")?;
            anyhow::Ok((video, steering, start))
        };
        // The phone may ask its owner first, who can close the window instead.
        let Some(started) = while_open(input, early, starting).await else { return Ok(Ended::Closed) };
        let (mut video, mut steering, (paced, codec)) = started?;
        let again = std::mem::replace(begun, true);
        if again {
            ensure!(codec == video::H264, "the phone could not start its video");
            // What the window said last was about the picture before. It says its size again.
            early.clear();
            pictures.send(viewer::back(bit_rate)).await?;
        } else {
            pictures.send(codec.into()).await?;
        }
        for message in &self.first {
            steering.send.write_all(message).await?;
        }
        steering.send.write_all(&std::mem::take(early)).await?;
        let brought = if let Some(task) = self.task {
            let moved = session.call("screen", "move", json!({ "session": capture, "task": task })).await;
            // It went back to the phone's own screen while the link was away, and may be closed there since.
            if again { moved.is_ok() } else { moved.context("moving the app to this computer").map(|_| true)? }
        } else if let Some(lead) = self.lead.take() {
            let led = session.call("notifications", "open", lead.open(capture)).await;
            led.inspect_err(|err| tracing::warn!("following a notification: {err:#}")).is_ok()
        } else {
            false
        };
        if !brought && let Some(app) = &self.app {
            steering.send.write_all(&control::start_app(app)).await?;
        }

        let (mut arriving, mut arrived) = io::duplex(VIDEO_BUFFER);
        // Whole packets only, as another capture may follow in the same window.
        let passing = async {
            while let Ok(Some(packet)) = video::next_packet(&mut arrived).await {
                if pictures.send(packet).await.is_err() {
                    break;
                }
            }
        };
        let mut ignored = io::sink();
        let ended = tokio::select! {
            _ = video::receive(&mut video.recv, paced.then_some(&mut video.send), &mut arriving) => Ended::Stopped,
            () = passing => Ended::Closed,
            said = io::copy(input, &mut steering.send) => if said.is_ok() { Ended::Closed } else { Ended::Stopped },
            _ = io::copy(&mut steering.recv, &mut ignored) => Ended::Stopped,
            () = describe_link(session) => Ended::Closed,
            () = tell_silence(session, pictures) => Ended::Closed,
        };
        let parting = async {
            for message in &self.last {
                steering.send.write_all(message).await?;
            }
            steering.send.flush().await?;
            anyhow::Ok(())
        };
        match parting.await {
            Err(err) if matches!(ended, Ended::Closed) && session.is_alive() => Err(err),
            // Otherwise the phone is what went first, or its capture did.
            _ => Ok(ended),
        }
    }
}

/// A window, as the captures that it shows one after the other reach it.
struct Pane {
    pictures: Sender<Vec<u8>>,
    input: ChildStdout,
    /// What it said for the phone while no capture could take it.
    early: Vec<u8>,
    /// Whether a capture's video has reached it.
    begun: bool,
}

/// Gives the window what it is sent, each piece whole, until it is closed.
fn feed(mut pictures: ChildStdin) -> Sender<Vec<u8>> {
    let (sender, mut pieces) = channel::<Vec<u8>>(1);
    async_runtime::spawn(async move {
        while let Some(piece) = pieces.recv().await {
            if pictures.write_all(&piece).await.is_err() {
                break;
            }
        }
    });
    sender
}

/// Whether the phone refuses this computer's touches, as Xiaomi, Redmi and POCO phones
/// do without "USB debugging (Security settings)": scrcpy said so, or the phone's own
/// note of that setting says it is off. Unknown counts as no.
async fn touch_refused(session: &Session) -> bool {
    let Ok(Ok(touch)) = time::timeout(TOUCH_ANSWER_WITHIN, session.call("screen", "touch", json!({}))).await else {
        return false;
    };
    tracing::debug!("the phone on touches: {touch}");
    refuses(&touch)
}

/// The phone's answer to `screen.touch` says that touches go nowhere.
fn refuses(touch: &Value) -> bool {
    touch["refused"].as_bool() == Some(true) || (touch["xiaomi"].as_bool() == Some(true) && touch["setting"].as_str() == Some("0"))
}

/// Asks now and then while a window is open whether its clicks reach the phone, and
/// tells the person once if they do not. Never ends, so it lasts as long as the window.
async fn watch_touch(phone: &Phone, peer: PeerId, mut told: bool) {
    loop {
        time::sleep(TOUCH_CHECK_EVERY).await;
        // Its link may be another one by now.
        if !told
            && let Some(session) = phone.node.session(&peer)
            && touch_refused(&session).await
        {
            told = true;
            warn_touch(phone, &session);
        }
    }
}

fn warn_touch(phone: &Phone, session: &Session) {
    let name = phone.peers().into_iter().find(|status| status.peer.id == session.peer()).map(|status| status.peer.device.name);
    phone.tell_ui("screen", "touch", json!({ "phone": name.unwrap_or_else(|| "the phone".into()) }));
}

/// Has the window say so while the phone does not answer, long before the link ends of it. Ends only
/// with the window.
async fn tell_silence(session: &Session, pictures: &Sender<Vec<u8>>) {
    loop {
        session.falls_silent().await;
        if pictures.send(viewer::lost()).await.is_err() {
            return;
        }
        session.speaks().await;
        if pictures.send(viewer::here()).await.is_err() {
            return;
        }
    }
}

/// Says every few seconds how the link carries the video, when the environment sets
/// `ORITHER_VIDEO_STATS`, as the window then says how the video arrives.
async fn describe_link(session: &Session) {
    if env::var_os("ORITHER_VIDEO_STATS").is_none() {
        return std::future::pending().await;
    }
    loop {
        time::sleep(Duration::from_secs(2)).await;
        eprintln!("link: {}", session.describe_paths());
    }
}

/// Logs what the window's process says on standard error, which on Windows would otherwise
/// go nowhere, and returns the last line that says something.
async fn hear(said: ChildStderr) -> Option<String> {
    let mut lines = BufReader::new(said);
    let (mut line, mut last) = (Vec::new(), None);
    while lines.read_until(b'\n', &mut line).await.is_ok_and(|read| read > 0) {
        let text = String::from_utf8_lossy(&line).trim_end().to_owned();
        line.clear();
        tracing::info!("window: {text}");
        // A panic ends with a note about backtraces, which says nothing of what went wrong.
        if !text.is_empty() && !text.starts_with("note: ") {
            last = Some(text);
        }
    }
    last
}

/// Fails when the window's process failed, as when this computer cannot draw a window at all.
/// A window that is still open, or was closed, or lost its picture, is no failure.
async fn ended_well(viewer: &mut Child, said: async_runtime::JoinHandle<Option<String>>) -> Result<()> {
    let Ok(Ok(status)) = time::timeout(ENDS_WITHIN, viewer.wait()).await else { return Ok(()) };
    if status.success() {
        return Ok(());
    }
    let why = said.await.ok().flatten().unwrap_or_else(|| status.to_string());
    tracing::warn!("the window failed, {status}: {why}");
    bail!("{NO_WINDOW_HERE}")
}

/// The density Android draws a window's display at, higher on a screen that scales things up, so
/// that a phone's app reads as large there as the computer's own programs.
fn display_dpi(scale: f64) -> u32 {
    (f64::from(APP_DPI) * scale.clamp(1.0, 4.0)).round() as u32
}

/// Reads the window's first messages, which in a window that follows its size are its screen's
/// scale and its size, and keeps the size with anything else read for the phone. None when the
/// window closed before saying.
async fn first_size(input: &mut ChildStdout, early: &mut Vec<u8>) -> Option<((u32, u32), f64)> {
    let reading = async {
        let mut buffer = [0; 256];
        // A message can come in pieces, as stdout writes up to a newline byte first.
        while control::partial_opening(early) {
            let read = input.read(&mut buffer).await.ok().filter(|&read| read > 0)?;
            early.extend_from_slice(&buffer[..read]);
        }
        Some(())
    };
    if let Ok(None) = time::timeout(SIZED_WITHIN, reading).await {
        return None;
    }
    let scale = control::take_screen_scale(early);
    let size = control::split_resize(early).map(|((width, height), _)| (width.into(), height.into()));
    Some((size.unwrap_or(APP_DISPLAY), scale))
}

/// Waits for `ready`, and keeps in `early` what the window says for the phone meanwhile. None
/// when the window closed first.
async fn while_open<T>(
    input: &mut (impl AsyncRead + Unpin),
    early: &mut Vec<u8>,
    ready: impl Future<Output = T>,
) -> Option<T> {
    let closed = async {
        let mut buffer = [0; 1024];
        while let Ok(read @ 1..) = input.read(&mut buffer).await {
            early.extend_from_slice(&buffer[..read]);
        }
    };
    tokio::select! {
        ready = ready => Some(ready),
        () = closed => None,
    }
}

fn app_id(package: &Package) -> String {
    format!("orither-{package}")
}

#[derive(Deserialize)]
struct App {
    package: Package,
    label: Option<String>,
    /// The phone it is on, or else the one in use.
    peer: Option<String>,
}

/// One of the phone's notifications, and the app that posted it.
pub struct Lead {
    pub key: String,
    pub app: String,
    pub label: String,
}

impl Lead {
    /// What the phone needs to open the notification on a capture's display.
    fn open(&self, capture: &Value) -> Value {
        json!({ "session": capture, "key": self.key, "app": self.app })
    }
}

/// The app's icon, fetched from the phone the first time it is needed. `package` is as the phone said it.
pub async fn app_icon(phone: &Phone, session: &Session, package: &str) -> Result<PathBuf> {
    let package = Package::of(package)?;
    let folder = phone.app.path().app_data_dir()?.join("apps");
    let icon = folder.join(file_name(&format!("{package}.png")));
    if !icon.exists() {
        let mut stream = session.open("apps", "icon", json!({ "package": &*package })).await?;
        let mut png = Vec::new();
        AsyncReadExt::read_to_end(&mut stream.recv, &mut png).await?;
        ensure!(!png.is_empty(), "the phone has no icon of {package}");
        // Written whole or not at all, as the desktop may read it any moment.
        fs::create_dir_all(&folder)?;
        let part = icon.with_extension("part");
        fs::write(&part, png)?;
        fs::rename(part, &icon)?;
    }
    Ok(icon)
}

/// A window on the screen, or on its way there.
#[derive(Clone, Debug, Default, PartialEq)]
struct Shown {
    /// The phone's capture behind it, once it runs.
    capture: Option<Value>,
    process: Option<u32>,
}

/// The windows on the screen, by the phone and what they show of it.
#[derive(Default)]
struct Open(Mutex<HashMap<Key, Shown>>);

type Key = (PeerId, String);

impl Open {
    /// Makes room for a window, or returns the one there is already.
    fn begin(&self, key: &Key) -> Option<Shown> {
        let mut open = self.0.lock().unwrap();
        let before = open.get(key).cloned();
        if before.is_none() {
            open.insert(key.clone(), Shown::default());
        }
        before
    }

    fn note(&self, key: &Key, change: impl FnOnce(&mut Shown)) {
        self.0.lock().unwrap().get_mut(key).map(change);
    }

    fn get(&self, key: &Key) -> Option<Shown> {
        self.0.lock().unwrap().get(key).cloned()
    }

    /// The window is gone. Returns the capture it had.
    fn end(&self, key: &Key) -> Option<Value> {
        self.0.lock().unwrap().remove(key)?.capture
    }

    fn any_of(&self, peer: &PeerId) -> bool {
        self.0.lock().unwrap().keys().any(|(phone, _)| phone == peer)
    }
}

/// Brings a window that is open already in front of the others, as the one the person asked for.
#[cfg(windows)]
fn raise(shown: &Shown) {
    if let Some(process) = shown.process {
        front::raise(process);
    }
}

/// Elsewhere the desktop alone decides which window is in front.
#[cfg(not(windows))]
fn raise(_: &Shown) {}

#[cfg(windows)]
#[path = "screen/front.rs"]
mod front;

#[derive(Clone)]
pub struct Screen {
    phone: Phone,
    open: Arc<Open>,
    /// What the phone said of captures as they ended, until their windows are gone.
    said: Arc<Mutex<HashMap<String, Said>>>,
    notes: Own,
    /// The phones that took their windows with them, until they are back.
    away: Arc<Mutex<HashSet<PeerId>>>,
}

impl Screen {
    pub fn new(phone: Phone, notes: Own) -> Self {
        Self { phone, open: Arc::default(), said: Arc::default(), notes, away: Arc::default() }
    }

    /// Shows something unless it is on the screen already.
    fn present(&self, shows: String, session: Session, mut showing: Showing) {
        let peer = session.peer();
        let window = format!("{peer}/{shows}");
        let key = (peer, shows);
        if let Some(shown) = self.open.begin(&key) {
            return raise(&shown);
        }
        let screen = self.clone();
        async_runtime::spawn(async move {
            let Self { phone, open, .. } = &screen;
            let (what, again) = (showing.what(), showing.again());
            showing.window.bit_rate = quality(session.route()).0;
            let refused = touch_refused(&session).await;
            if refused {
                showing.window.title = format!("{} · clicks are off on the phone", showing.window.title);
                warn_touch(phone, &session);
            }
            let closed = |capture: Value| phone.tell_ui_about(&peer, "screen", "closed", json!({ "session": capture }));
            let opened = |process| open.note(&key, |shown| shown.process = process);
            let captured = |capture: Option<&Value>| {
                open.note(&key, |shown| {
                    if let Some(lost) = std::mem::replace(&mut shown.capture, capture.cloned()) {
                        closed(lost);
                    }
                });
            };
            let shown = tokio::select! {
                shown = showing.run(phone, session, opened, captured) => shown,
                () = watch_touch(phone, peer, refused) => Ok(Ended::Closed),
            };
            if matches!(shown, Err(_) | Ok(Ended::Stopped)) {
                time::sleep(WORD_WITHIN).await;
            }
            let capture = open.end(&key);
            let said = capture.as_ref().and_then(Value::as_str).and_then(|capture| screen.said.lock().unwrap().remove(capture));
            match shown {
                Ok(Ended::Closed) => {}
                Ok(Ended::Stopped) if said == Some(Said::Taken) => screen.say_it_moved(&window, &what, &peer, again),
                Ok(Ended::Stopped) => screen.say_why(&window, "Stopped on the phone".into(), what, false),
                Ok(Ended::Away) => screen.say_it_went(&peer),
                Err(err) => {
                    tracing::warn!("{}: {err:#}", key.1);
                    // The UI says of a refusal that it was one.
                    if said != Some(Said::Refused) {
                        screen.say_why(&window, "That didn't work".into(), format!("{err:#}"), true);
                    }
                }
            }
            if let Some(capture) = capture {
                closed(capture);
            }
        });
    }

    /// Says why a window is gone: in Orither's own window, or in a notification while that is not on the screen.
    fn say_why(&self, key: &str, title: String, text: String, problem: bool) {
        self.say(key, title, text, json!({ "problem": problem }));
    }

    /// The newest computer to open something of the phone has it, and any other may open it again.
    fn say_it_moved(&self, key: &str, what: &str, peer: &PeerId, again: Value) {
        let title = format!("{what} is on another computer");
        self.say(key, title, "Open it here again to bring it back.".into(), json!({ "problem": false, "again": again, "phone": peer.to_string() }));
    }

    fn say(&self, key: &str, title: String, text: String, mut more: Value) {
        if crate::window_shown(&self.phone.app) {
            more["id"] = json!(key);
            more["title"] = json!(title);
            more["detail"] = json!(text);
            return self.phone.tell_ui("screen", "gone", more);
        }
        self.notes.show(OwnNote {
            key: format!("window/{key}"),
            app: notifications::opens("home"),
            label: "Orither".into(),
            title,
            text,
            icon: notifications::orither_icon(&self.phone.app),
            conversation: None,
        });
    }

    /// Once for all the windows that a phone took with it.
    fn say_it_went(&self, peer: &PeerId) {
        if self.away.lock().unwrap().insert(*peer) {
            let title = format!("{} went away", self.phone.name(peer));
            self.say_why(&peer.to_string(), title, "What you had open from it here has closed. Open it again once the phone is back.".into(), false);
        }
    }

    async fn view(&self, body: &Value) -> Result<Value> {
        let session = self.phone.session_for(body["peer"].as_str())?;
        ensure_able(&self.phone, &session, "screen").await?;
        let showing = Showing::mirror(self.phone.name(&session.peer()), body["screenOff"].as_bool().unwrap_or(false));
        self.present("mirror".into(), session, showing);
        Ok(Value::Null)
    }

    async fn app(&self, app: App) -> Result<Value> {
        let session = self.phone.session_for(app.peer.as_deref())?;
        ensure_able(&self.phone, &session, "app-windows").await?;
        let label = match app.label {
            Some(label) => label,
            None => self.label_of(&session, &app.package).await?,
        };
        let icon = self.identity(&session, &app.package, &label).await;
        if let Err(err) = &icon {
            tracing::warn!("giving {} its icon: {err:#}", app.package);
        }
        let showing = Showing::own_display(&app.package, label, icon.ok());
        self.present(app.package.to_string(), session, showing);
        Ok(Value::Null)
    }

    /// Takes over the app in front on the phone, which the user sent from there.
    async fn hand_off(&self, peer: PeerId) -> Result<()> {
        let session = self.phone.session_of(&peer)?;
        ensure_engine(&self.phone, &session).await?;
        let front = session.call("screen", "foreground", Value::Null).await?;
        // With nothing to send, the phone has said so itself.
        let Some(front) = serde_json::from_value::<Option<Front>>(front)? else { return Ok(()) };
        match self.open.get(&(peer, front.package.to_string())) {
            // The app has a window already, which may have lost it to the phone.
            Some(shown) => {
                raise(&shown);
                if let Some(capture) = shown.capture {
                    session.call("screen", "move", json!({ "session": capture, "task": front.task })).await?;
                }
            }
            None => {
                let icon = self.identity(&session, &front.package, &front.label).await;
                if let Err(err) = &icon {
                    tracing::warn!("giving {} its icon: {err:#}", front.package);
                }
                let key = front.package.to_string();
                let showing = Showing::hand_off(front, icon.ok());
                self.present(key, session, showing);
            }
        }
        Ok(())
    }

    /// Opens where a notification of this phone leads, in the window of the app that posted it.
    pub async fn notification(&self, session: Session, lead: Lead) -> Result<()> {
        ensure_engine(&self.phone, &session).await?;
        let package = Package::of(&lead.app)?;
        match self.open.get(&(session.peer(), package.to_string())) {
            Some(shown) => {
                raise(&shown);
                // Without a capture, its window is on the way.
                if let Some(capture) = shown.capture {
                    session.call("notifications", "open", lead.open(&capture)).await?;
                }
            }
            None => {
                let icon = self.identity(&session, &package, &lead.label).await;
                if let Err(err) = &icon {
                    tracing::warn!("giving {package} its icon: {err:#}");
                }
                let showing = Showing::led(&package, lead, icon.ok());
                self.present(package.to_string(), session, showing);
            }
        }
        Ok(())
    }

    async fn label_of(&self, session: &Session, package: &str) -> Result<String> {
        let apps = session.call("apps", "list", json!({})).await?;
        let listed = apps.as_array().and_then(|apps| apps.iter().find(|app| app["package"] == package));
        Ok(listed.and_then(|app| app["label"].as_str()).unwrap_or(package).to_owned())
    }

    /// Fetches the app's icon and, where the desktop reads them, writes the entry
    /// that shows it in the taskbar and the launcher as if it were installed.
    async fn identity(&self, session: &Session, package: &Package, label: &str) -> Result<PathBuf> {
        let icon = time::timeout(ICON_WITHIN, app_icon(&self.phone, session, package)).await.context("the phone took too long")??;
        #[cfg(any(target_os = "linux", windows))]
        write_entry(package, label, &icon)?;
        #[cfg(not(any(target_os = "linux", windows)))]
        let _ = label;
        Ok(icon)
    }
}

/// Where the entries of the phone's apps are, if this computer has a place for them.
pub fn entries() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let data = env::var_os("XDG_DATA_HOME").map(PathBuf::from);
        let data = data.or_else(|| Some(Path::new(&env::var_os("HOME")?).join(".local/share")));
        Some(data?.join("applications"))
    }
    #[cfg(windows)]
    return shortcut::folder();
    #[cfg(not(any(target_os = "linux", windows)))]
    None
}

#[cfg(target_os = "linux")]
fn write_entry(package: &Package, label: &str, icon: &Path) -> Result<()> {
    let folder = entries().context("no home folder")?;
    fs::create_dir_all(&folder)?;
    // An AppImage runs from a mount that goes away with it.
    let program = env::var_os("APPIMAGE").map_or_else(env::current_exe, |path| Ok(path.into()))?;
    fs::write(folder.join(format!("{}.desktop", app_id(package))), entry(&program, package, label, icon))?;
    Ok(())
}

/// The words of an entry. The phone's own word for its app stays on its line and is only a word there.
#[cfg(target_os = "linux")]
fn entry(program: &Path, package: &Package, label: &str, icon: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName={label}\nComment={ENTRY_SAYS}\n\
         Exec=\"{program}\" {OPEN_APP} {package}\nIcon={icon}\nStartupWMClass={id}\nTerminal=false\n\
         Categories=Utility;\n",
        label = tidy(label).replace('\\', r"\\"),
        program = program.display(),
        icon = icon.display(),
        id = app_id(package),
    )
}

mod package;
#[cfg(any(windows, test))]
mod shortcut;

/// Puts the app in the Start menu, under the id its window takes, which gives the
/// window the shortcut's name and icon in the taskbar.
#[cfg(windows)]
fn write_entry(package: &Package, label: &str, icon: &Path) -> Result<()> {
    shortcut::write(package, label, icon)
}

/// What an entry says of its app, by which it is known as Orither's.
pub const ENTRY_SAYS: &str = "On your phone, through Orither";
/// Opens an app from outside, as its launcher entry does.
pub const OPEN_APP: &str = "--open-app";

#[async_trait::async_trait]
impl Feature for Screen {
    fn id(&self) -> &'static str {
        "screen"
    }

    fn in_use(&self, peer: &PeerId) -> bool {
        self.open.any_of(peer)
    }

    fn connected(&self, session: &Session) {
        self.away.lock().unwrap().remove(&session.peer());
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        Some(match method {
            "view" => self.view(body).await,
            "app" => match serde_json::from_value(body.clone()) {
                Ok(app) => self.app(app).await,
                Err(err) => Err(err.into()),
            },
            _ => return None,
        })
    }

    fn notice(&self, peer: &PeerId, method: &str, body: &Value) -> bool {
        let said = match method {
            "refused" => Some(Said::Refused),
            "taken" => Some(Said::Taken),
            _ => None,
        };
        if let (Some(said), Some(capture)) = (said, body["session"].as_str()) {
            self.said.lock().unwrap().insert(capture.to_owned(), said);
        }
        if method != "handoff" {
            return false;
        }
        let (screen, peer) = (self.clone(), *peer);
        async_runtime::spawn(async move {
            if let Err(err) = screen.hand_off(peer).await {
                tracing::warn!("taking an app over: {err:#}");
                screen.phone.tell_ui("screen", "failed", json!({ "error": format!("{err:#}") }));
            }
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the window's process: a script run by this system's shell, with its
    /// standard error heard.
    async fn window_that(unix: &str, windows: &str) -> Result<()> {
        let (shell, flag, script) = if cfg!(windows) { ("cmd", "/C", windows) } else { ("sh", "-c", unix) };
        let mut child = Command::new(shell).args([flag, script]).stderr(Stdio::piped()).spawn().unwrap();
        let said = async_runtime::spawn(hear(child.stderr.take().unwrap()));
        ended_well(&mut child, said).await
    }

    #[test]
    fn only_a_window_that_failed_is_reported() {
        async_runtime::block_on(async {
            let ended = window_that("echo 'video stream: the phone went' >&2", "echo video stream: the phone went 1>&2").await;
            assert!(ended.is_ok());
            let failed = window_that("echo 'no adapter' >&2; exit 1", "echo no adapter 1>&2 & exit 1").await;
            assert_eq!(failed.unwrap_err().to_string(), NO_WINDOW_HERE);
            // One that says more than a pipe holds is read all the way, and does not hang.
            let chatty = window_that(
                "i=0; while [ $i -lt 5000 ]; do echo 'video window: 60 fps, 8000 kbit/s' >&2; i=$((i+1)); done; exit 3",
                "(for /L %i in (1,1,5000) do @echo video window: 60 fps, 8000 kbit/s 1>&2) & exit 3",
            );
            assert!(chatty.await.is_err());
        });
    }

    #[test]
    fn an_app_opened_twice_keeps_the_window_it_has() {
        let phones = [
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
        ];
        let [key, others] = phones.map(|phone| (phone.parse().unwrap(), "com.example".to_owned()));
        let open = Open::default();
        assert_eq!(open.begin(&key), None);
        open.note(&key, |shown| shown.process = Some(7));
        open.note(&key, |shown| shown.capture = Some(json!("a")));
        let shown = Shown { capture: Some(json!("a")), process: Some(7) };
        // A click on the app again, and then on one of its notifications.
        assert_eq!(open.begin(&key), Some(shown.clone()));
        assert_eq!(open.get(&key), Some(shown));
        // The same app of another phone is another window.
        assert_eq!(open.begin(&others), None);
        assert_eq!(open.end(&key), Some(json!("a")));
        assert!(!open.any_of(&key.0) && open.any_of(&others.0));
    }

    #[test]
    fn a_window_can_close_before_its_first_picture() {
        async_runtime::block_on(async {
            let (mut window, mut input) = io::duplex(64);
            let mut early = b"size".to_vec();
            window.write_all(b", then a touch").await.unwrap();
            let picture = while_open(&mut input, &mut early, async {
                time::sleep(Duration::from_millis(20)).await;
                "picture"
            });
            assert_eq!(picture.await, Some("picture"));
            assert_eq!(early, b"size, then a touch");
            drop(window);
            assert_eq!(while_open(&mut input, &mut early, std::future::pending::<()>()).await, None);
        });
    }

    #[cfg(unix)]
    #[test]
    fn the_last_line_that_says_something_is_kept() {
        async_runtime::block_on(async {
            let mut child = Command::new("sh")
                .args(["-c", "printf 'first\\nwindow: no adapter\\nnote: run with x\\n\\n' >&2"])
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            assert_eq!(hear(child.stderr.take().unwrap()).await.as_deref(), Some("window: no adapter"));
        });
    }

    #[test]
    fn a_scaled_screen_draws_the_display_denser() {
        assert_eq!(display_dpi(1.0), APP_DPI);
        assert_eq!(display_dpi(1.5), 300);
        assert_eq!(display_dpi(0.5), APP_DPI);
        assert_eq!(display_dpi(9.0), 800);
    }

    #[test]
    fn only_an_app_sized_by_the_phone_gets_the_phones_density() {
        let asks = |package: &str| Showing::own_display(&Package::of(package).unwrap(), "App".into(), None).options.contains(&"phone_density=true".to_owned());
        assert!(asks("com.instagram.android"));
        assert!(!asks("com.google.android.apps.nbu.files"));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn an_entry_runs_orither_whatever_the_phone_calls_its_app() {
        let package = Package::of("com.example.app").unwrap();
        let written = |label: &str| entry(Path::new("/opt/orither"), &package, label, Path::new("/icons/a.png"));
        for label in ["Maps\nExec=evil", "Maps\rExec=evil", "Maps\u{b}\u{85}\0Exec=evil"] {
            let entry = written(label);
            assert!(!entry.contains('\r'), "{entry}");
            assert_eq!(entry.lines().filter(|line| line.starts_with("Exec=")).collect::<Vec<_>>(), [r#"Exec="/opt/orither" --open-app com.example.app"#]);
            assert_eq!(entry.lines().nth(2), Some("Name=Maps Exec=evil"));
        }
        // The format reads a backslash as the start of a code, such as `\n`.
        assert_eq!(written(r"A\nB").lines().nth(2), Some(r"Name=A\\nB"));
    }

    #[test]
    fn a_display_fits_the_route_and_the_encoder() {
        assert_eq!(display_size((1650, 1080)), (1648, 1080));
        assert_eq!(display_size((3380, 1405)), (3376, 1400));
        assert_eq!(display_size((3, 0)), (8, 8));
    }

    #[test]
    fn touches_count_as_refused_only_on_a_clear_no() {
        assert!(refuses(&json!({ "refused": true, "xiaomi": true, "setting": "1" })));
        assert!(refuses(&json!({ "refused": false, "xiaomi": true, "setting": "0" })));
        assert!(!refuses(&json!({ "refused": false, "xiaomi": true, "setting": "1" })));
        // A phone that is no Xiaomi, or keeps the setting elsewhere, says nothing about it.
        assert!(!refuses(&json!({ "refused": false, "xiaomi": false, "setting": "0" })));
        assert!(!refuses(&json!({ "refused": false, "xiaomi": true, "setting": "" })));
        assert!(!refuses(&json!(null)));
    }
}
