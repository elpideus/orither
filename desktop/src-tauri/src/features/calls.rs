//! Puts the phone's calls on this computer's microphone and speakers. The sound
//! travels over the link like everything else: the phone's engine takes it from the
//! modem or from the calling app, and this side plays and records it (see
//! `platform::carry`). Where the phone has the computer as its Bluetooth headset,
//! the Hands-Free Profile carries it instead, as a fallback that needs no link.
//! Answering, ending and dialing are the phone's own `calls` feature, and pass
//! through to it untouched.

#[cfg(target_os = "linux")]
#[path = "calls/linux.rs"]
mod platform;
#[cfg(windows)]
#[path = "calls/windows.rs"]
mod platform;
#[cfg(not(any(target_os = "linux", windows)))]
#[path = "calls/unsupported.rs"]
mod platform;

#[path = "calls/ringing.rs"]
mod ringing;
#[path = "calls/sounds.rs"]
mod sounds;

use std::{
    collections::HashMap,
    convert::Infallible,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use orither_link::{Peer, PeerId, Route, Session};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sounds::Sounds;
use tauri::async_runtime;
use tauri_plugin_opener::OpenerExt;
use tokio::{
    sync::mpsc::{self, UnboundedReceiver, UnboundedSender},
    time::{sleep, timeout},
};

use super::{Feature, Phone, notifications::Own};
use crate::preferences;

pub use ringing::pressed;

/// Where the person talks in the calls of each phone that they answer or dial here, by phone.
const PLACES: &str = "calls-audio";
/// The phones' Bluetooth addresses, which `nearby` learns and keeps.
const ADDRESSES: &str = "nearby-phones";
/// Bluetooth's signals come in bursts while a connection sets up.
const SETTLE: Duration = Duration::from_millis(300);
/// A phone that did not take the computer as its headset is asked again only after this.
const RETRY: Duration = Duration::from_secs(30);
/// WirePlumber links a call's sound by itself, given a moment.
const LINK_WAIT: Duration = Duration::from_millis(1500);
/// How often a call's sound that stops at once is asked for again.
const CARRY_ATTEMPTS: u32 = 5;
/// Sound that flowed this long ended for a reason, and is not asked for again.
const CARRY_SETTLED: Duration = Duration::from_secs(5);
const CARRY_RETRY: Duration = Duration::from_millis(800);
/// A call that ends stops its sound a moment before the phone says that it ended.
const CALL_ENDS_IN: Duration = Duration::from_secs(2);
/// How long the phone may take to say which calls it has, or whether it hands their sound over.
const PHONE_SAYS_IN: Duration = Duration::from_secs(4);
/// How often it is looked whether the phone of a call that sounds here is still there.
const LISTENS_EVERY: Duration = Duration::from_millis(500);
/// The states of a call during which its sound matters.
const IN_CALL: [&str; 4] = ["ringing", "dialing", "active", "held"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum State {
    Unsupported,
    NoBluetooth,
    UnknownPhone,
    Unpaired,
    Pairing,
    Disconnected,
    Connecting,
    Connected,
}

/// Where the user wants a call to sound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Place {
    #[default]
    Computer,
    Phone,
}

/// Where a phone's calls sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Where {
    Computer,
    Phone,
    /// At another computer the phone is linked with.
    Another,
}

/// What the UI is told about one phone's call sound.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Audio {
    /// The Bluetooth fallback's state.
    state: State,
    /// Where a call sounds now, which is on the phone unless the user asked for it at a computer.
    #[serde(rename = "where")]
    place: Where,
    /// Where the user talks in the calls they answer or dial here.
    prefers: Place,
    /// Whether a call's sound can come to this computer.
    here: bool,
    /// Why it cannot, as an id, or why the last call's sound did not come.
    why: Option<Why>,
    /// The same in words, or what went wrong with Bluetooth.
    detail: Option<String>,
}

/// Why a call's sound stays on the phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Why {
    /// This computer lacks something to play or record sound with.
    Computer,
    /// This computer's privacy settings keep the microphone from apps.
    #[cfg_attr(not(windows), allow(dead_code))]
    Microphone,
    /// The phone only hands a call's sound over while Orither's helper runs on it.
    Helper,
    /// The devices only reach each other over Bluetooth, which is too slow for it.
    SlowLink,
    /// It should have come, and did not.
    Failed,
    /// Another computer has it.
    Another,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub why: Why,
    pub words: String,
}

impl Problem {
    pub fn new(why: Why, words: impl Into<String>) -> Self {
        Self { why, words: words.into() }
    }
}

/// Where Windows lets programs use the microphone (learn.microsoft.com, "Launch Windows Settings").
const MICROPHONE_SETTINGS: &str = "ms-settings:privacy-microphone";
const NEEDS_HELPER: &str = "Your phone keeps a call's sound to itself until all of Orither runs on it";
const SLOW_LINK: &str = "Your phone is connected over Bluetooth only, which is too slow for a call's sound";
const NOTHING_CAME: &str = "Your phone did not hand over the call's sound";

/// What this computer knows of one phone over Bluetooth.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// Why this computer cannot be a phone's headset, when it cannot.
    pub unsupported: Option<String>,
    /// A Bluetooth adapter is there and on.
    pub adapter: bool,
    pub paired: bool,
    /// The phone has the computer as its hands-free device.
    pub connected: bool,
    /// A call's sound flows between the two right now.
    pub sounding: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Busy {
    Pairing,
    Connecting,
}

/// The state to show, for a phone whose address is `known` or not.
fn state_of(facts: &Facts, known: bool, busy: Option<Busy>) -> State {
    if facts.unsupported.is_some() {
        State::Unsupported
    } else if !facts.adapter {
        State::NoBluetooth
    } else if !known {
        State::UnknownPhone
    } else if busy == Some(Busy::Pairing) {
        State::Pairing
    } else if !facts.paired {
        State::Unpaired
    } else if facts.connected {
        State::Connected
    } else if busy == Some(Busy::Connecting) {
        State::Connecting
    } else {
        State::Disconnected
    }
}

/// Whether Bluetooth can carry a call's sound, when the link does not.
fn by_bluetooth(facts: &Facts) -> bool {
    facts.unsupported.is_none() && facts.adapter && facts.paired
}

/// Whether the phone keeps a call's sound to itself, from what it answered to `access/list`.
fn kept_by_phone(access: &Value) -> bool {
    let calls = access["items"].as_array().and_then(|items| items.iter().find(|item| item["id"] == "calls"));
    calls.and_then(|calls| calls["limits"].as_array()).is_some_and(|limits| limits.iter().any(|limit| limit == "no-sound"))
}

/// Whether the phone's `calls/changed` notice has a call that wants sound.
fn in_call(changed: &Value) -> bool {
    let calls = changed["calls"].as_array().map(Vec::as_slice).unwrap_or_default();
    calls.iter().any(|call| call["state"].as_str().is_some_and(|state| IN_CALL.contains(&state)))
}

fn place_in(body: &Value) -> Result<Place> {
    serde_json::from_value(body["to"].clone()).context("to the computer or the phone?")
}

struct Shared {
    phone: Phone,
    /// Shows the phones that ring while the window is not in front.
    ringing: ringing::Ringing,
    places: Mutex<HashMap<String, Place>>,
    busy: Mutex<HashMap<PeerId, Busy>>,
    /// Why the last attempt for each phone failed, until the next one.
    failures: Mutex<HashMap<PeerId, String>>,
    tried: Mutex<HashMap<PeerId, Instant>>,
    told: Mutex<HashMap<PeerId, Audio>>,
    /// Links for a call's sound that WirePlumber did not make, while there is a call.
    bridge: Mutex<Option<platform::Bridge>>,
    /// Each call whose sound comes over the link now, by phone and call id.
    carried: Mutex<HashMap<(PeerId, String), Carried>>,
    /// The calls each phone said it has, and which of them may sound here.
    sounds: Mutex<HashMap<PeerId, Sounds>>,
    changes: UnboundedSender<()>,
}

/// A call's sound on the link, which stops when this is dropped.
struct Carried {
    task: async_runtime::JoinHandle<()>,
    /// When the phone was last there.
    heard: Arc<Mutex<Instant>>,
}

impl Drop for Carried {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Keeps `last` at the moment the phone was last heard, while a call's sound flows both ways. A
/// phone that is gone is only missed half a minute later.
async fn listen(session: &Session, last: &Mutex<Instant>) -> Infallible {
    let mut before = session.heard();
    loop {
        sleep(LISTENS_EVERY).await;
        let now = session.heard();
        if now != before {
            *last.lock().unwrap() = Instant::now();
            before = now;
        }
    }
}

impl Shared {
    /// Why the link cannot bring a call's sound here, if it cannot. Bluetooth hands-free
    /// is the fallback then.
    async fn link_problem(&self, peer: &PeerId) -> Option<Problem> {
        if let Some(problem) = async_runtime::spawn_blocking(platform::missing).await.ok().flatten() {
            return Some(problem);
        }
        let session = self.phone.session_of(peer).ok()?;
        if session.route() == Route::Nearby {
            return Some(Problem::new(Why::SlowLink, SLOW_LINK));
        }
        // Without an answer the phone is given the benefit of the doubt.
        let access = timeout(PHONE_SAYS_IN, session.call("access", "list", json!({}))).await.ok()?.ok()?;
        kept_by_phone(&access).then(|| Problem::new(Why::Helper, NEEDS_HELPER))
    }

    /// The calls being talked on whose sound the user wants here.
    fn wanted_here(&self, peer: &PeerId) -> Vec<String> {
        self.sounds.lock().unwrap().get(peer).map(Sounds::wanted).unwrap_or_default()
    }

    /// Why a call's sound is not here.
    fn stays(&self, peer: &PeerId) -> Option<Problem> {
        self.sounds.lock().unwrap().get(peer)?.why()
    }

    /// Whether the phone gives this computer the sound of the calls it has.
    fn comes(&self, peer: &PeerId) -> bool {
        self.sounds.lock().unwrap().get(peer).is_some_and(Sounds::comes)
    }

    /// The phone's connection is gone, or another took its place, and what carried its calls'
    /// sound with it.
    fn gone(&self, peer: &PeerId) {
        let mut heard = HashMap::new();
        self.carried.lock().unwrap().retain(|(phone, id), carried| {
            if phone == peer {
                heard.insert(id.clone(), *carried.heard.lock().unwrap());
            }
            phone != peer
        });
        self.sounds.lock().unwrap().entry(*peer).or_default().gone(&heard);
    }

    /// Looks after the calls of a phone that connects, which says by itself only what changes
    /// from now on. It may do so before its old connection was missed.
    fn came(self: Arc<Self>, session: Session, followed: bool) {
        let peer = session.peer();
        self.gone(&peer);
        self.sounds.lock().unwrap().entry(peer).or_default().connected(Instant::now());
        async_runtime::spawn(async move {
            if let Ok(Ok(calls)) = timeout(PHONE_SAYS_IN, session.call("calls", "list", json!({}))).await {
                // What it said by itself meanwhile is newer.
                let known = self.sounds.lock().unwrap().get(&peer).is_some_and(Sounds::known);
                if !known && session.is_alive() {
                    self.told(peer, calls);
                }
            }
            if followed {
                self.reconnect(peer);
            }
        });
    }

    /// The phone says which calls it has.
    fn told(self: &Arc<Self>, peer: PeerId, calls: Value) {
        self.ringing.told(peer, &calls);
        let calling = in_call(&calls);
        let lost = self.sounds.lock().unwrap().entry(peer).or_default().told(calls, Instant::now());
        if calling && !self.comes(&peer) {
            // Android gives a call to whichever headset is connected.
            self.clone().leave_bluetooth(peer);
        }
        if let Some(lost) = lost {
            self.phone.tell_ui_about(&peer, "calls", "failed", json!({ "call": lost.call, "error": lost.why }));
        }
        self.carry_calls(peer);
        let _ = self.changes.send(());
        // Only the phone in focus is followed there, and any of them may lose a call's sound to another computer.
        if self.peer().is_ok_and(|followed| followed != peer) {
            let shared = self.clone();
            async_runtime::spawn(async move { shared.tell(&peer).await });
        }
    }

    /// Carries the sound of each call being talked on over the link, for phones whose
    /// calls should sound here, and stops the rest. While the link carries calls, the
    /// phone is kept from sending them to this computer over Bluetooth as well, which
    /// Android does by itself once the computer is a paired headset.
    fn carry_calls(self: &Arc<Self>, peer: PeerId) {
        let wanted = self.wanted_here(&peer);
        self.carried.lock().unwrap().retain(|(phone, id), _| *phone != peer || wanted.contains(id));
        if wanted.is_empty() {
            return;
        }
        let shared = self.clone();
        async_runtime::spawn(async move {
            if shared.link_problem(&peer).await.is_some() {
                shared.carried.lock().unwrap().retain(|(phone, _), _| *phone != peer);
                return;
            }
            // Asking the phone took a moment, in which the calls may have changed.
            let wanted = shared.wanted_here(&peer);
            if wanted.is_empty() {
                return;
            }
            let Ok(session) = shared.phone.session_of(&peer) else { return };
            shared.clone().leave_bluetooth(peer);
            let mut carried = shared.carried.lock().unwrap();
            for id in wanted {
                carried.entry((peer, id.clone())).or_insert_with(|| {
                    tracing::info!("carrying a call's sound over the link");
                    let heard = Arc::new(Mutex::new(Instant::now()));
                    let (shared, session, last) = (shared.clone(), session.clone(), heard.clone());
                    let task = async_runtime::spawn(async move {
                        tokio::select! {
                            () = shared.carry(session.clone(), id) => {}
                            never = listen(&session, &last) => match never {},
                        }
                    });
                    Carried { task, heard }
                });
            }
        });
    }

    /// Carries one call's sound until the call ends, which ends this too. Should the sound
    /// stop before that, the call is back on the phone, and the UI hears why.
    async fn carry(self: Arc<Self>, session: Session, call: String) {
        let mut outcome = Ok(());
        // The phone can refuse in the first moments of a call, before Android has set the
        // call up for sound. Sound that stops that quickly is asked for again, a few times.
        for attempt in 1..=CARRY_ATTEMPTS {
            let started = Instant::now();
            outcome = platform::carry(session.clone(), &call).await;
            if started.elapsed() >= CARRY_SETTLED {
                break;
            }
            match &outcome {
                Err(err) => tracing::info!("call sound, attempt {attempt}: {err:#}"),
                Ok(()) => tracing::info!("call sound stopped at once, attempt {attempt}"),
            }
            sleep(CARRY_RETRY).await;
        }
        sleep(CALL_ENDS_IN).await;
        let error = outcome.err().map_or_else(|| NOTHING_CAME.to_owned(), |err| format!("{err:#}"));
        tracing::warn!("call sound: {error}");
        let peer = session.peer();
        self.sounds.lock().unwrap().entry(peer).or_default().failed(&call, &error);
        self.phone.tell_ui_about(&peer, "calls", "failed", json!({ "call": call, "error": error }));
        let _ = self.changes.send(());
    }

    /// Drops the phone's Bluetooth hands-free connection to this computer, if it has one.
    fn leave_bluetooth(self: Arc<Self>, peer: PeerId) {
        let connected = self.told.lock().unwrap().get(&peer).is_some_and(|audio| audio.state == State::Connected);
        let Some(address) = self.address(&peer).filter(|_| connected) else { return };
        async_runtime::spawn(async move {
            let gone = async_runtime::spawn_blocking(move || platform::disconnect(&address)).await;
            match gone {
                Ok(Ok(())) => tracing::info!("left Bluetooth hands-free, the call's sound goes another way"),
                Ok(Err(err)) => tracing::warn!("leaving Bluetooth hands-free: {err:#}"),
                Err(err) => tracing::warn!("leaving Bluetooth hands-free: {err:#}"),
            }
            let _ = self.changes.send(());
        });
    }

    /// The phone a UI request names, or else the one the UI shows.
    fn peer_for(&self, body: &Value) -> Result<PeerId> {
        match body["peer"].as_str() {
            Some(peer) => peer.parse().context("invalid device id"),
            None => self.peer(),
        }
    }

    /// The phone the UI shows.
    fn peer(&self) -> Result<PeerId> {
        self.phone.selected().context("no phone is linked")
    }

    fn address(&self, peer: &PeerId) -> Option<String> {
        let mut addresses: HashMap<String, String> = preferences::read(&self.phone.app, ADDRESSES)?;
        addresses.remove(&peer.to_string())
    }

    fn place(&self, peer: &PeerId) -> Place {
        self.places.lock().unwrap().get(&peer.to_string()).copied().unwrap_or_default()
    }

    fn set_place(&self, peer: &PeerId, place: Place) {
        let mut places = self.places.lock().unwrap();
        places.insert(peer.to_string(), place);
        preferences::write(&self.phone.app, PLACES, &*places);
    }

    async fn facts(&self, address: Option<String>) -> Facts {
        async_runtime::spawn_blocking(move || platform::facts(address.as_deref())).await.unwrap_or_default()
    }

    async fn audio(&self, peer: &PeerId) -> (Audio, Facts) {
        let address = self.address(peer);
        let known = address.is_some();
        let facts = self.facts(address).await;
        let problem = self.problem(peer, &facts).await;
        let here = problem.is_none();
        // One that Bluetooth carries is here, whatever became of the link.
        let stays = self.stays(peer).filter(|_| !facts.sounding);
        let place = match (&problem, &stays) {
            (_, Some(stays)) if stays.why == Why::Another => Where::Another,
            (None, None) if self.comes(peer) => Where::Computer,
            _ => Where::Phone,
        };
        let problem = problem.or(stays);
        let prefers = self.place(peer);
        let busy = self.busy.lock().unwrap().get(peer).copied();
        let failure = self.failures.lock().unwrap().get(peer).cloned();
        let (why, words) = problem.map(|problem| (problem.why, problem.words)).unzip();
        (Audio { state: state_of(&facts, known, busy), place, prefers, here, why, detail: words.or(failure) }, facts)
    }

    /// Why a call's sound cannot come to this computer, neither over the link nor over Bluetooth.
    async fn problem(&self, peer: &PeerId, facts: &Facts) -> Option<Problem> {
        if by_bluetooth(facts) { None } else { self.link_problem(peer).await }
    }

    async fn audio_now(&self, body: &Value) -> Result<Value> {
        let peer = self.peer_for(body)?;
        Ok(serde_json::to_value(self.audio(&peer).await.0)?)
    }

    /// Tells the UI about a phone's call sound, if anything changed.
    async fn tell(&self, peer: &PeerId) -> Facts {
        let (audio, facts) = self.audio(peer).await;
        let before = self.told.lock().unwrap().insert(*peer, audio.clone());
        if before.as_ref() != Some(&audio) {
            self.phone.tell_ui_about(peer, "calls", "audio", serde_json::to_value(&audio).unwrap_or_default());
        }
        facts
    }

    fn set_busy(&self, peer: &PeerId, busy: Option<Busy>) {
        let mut all = self.busy.lock().unwrap();
        match busy {
            Some(busy) => all.insert(*peer, busy),
            None => all.remove(peer),
        };
        let _ = self.changes.send(());
    }

    fn failed(&self, peer: &PeerId, outcome: &Result<()>) {
        let mut failures = self.failures.lock().unwrap();
        match outcome {
            Ok(()) => failures.remove(peer),
            Err(err) => {
                tracing::warn!("call sound: {err:#}");
                failures.insert(*peer, format!("{err:#}"))
            }
        };
    }

    /// Asks BlueZ to pair with the phone. Both devices show a code for the user to confirm.
    async fn pair(self: Arc<Self>, body: &Value) -> Result<Value> {
        let peer = self.peer_for(body)?;
        let address = self.address(&peer).context("this computer doesn't know the phone's Bluetooth address yet")?;
        self.set_busy(&peer, Some(Busy::Pairing));
        let shared = self.clone();
        async_runtime::spawn(async move {
            let paired = platform::pair(&address).await;
            shared.failed(&peer, &paired);
            shared.set_busy(&peer, None);
            // Pairing for calls means the user wants them here.
            if paired.is_ok() {
                shared.set_place(&peer, Place::Computer);
                shared.connect(peer, address).await;
            }
        });
        self.audio_now(body).await
    }

    /// Tells the phone where the person chose to have its calls, which takes a call going on from
    /// whichever computer has it.
    async fn tell_phone(&self, peer: &PeerId, place: Place) -> Result<()> {
        let Ok(session) = self.phone.session_of(peer) else { return Ok(()) };
        session.call("calls", "sound", json!({ "to": place })).await?;
        Ok(())
    }

    /// The user answers or dials here: the call's sound comes to where they talk in such calls, or
    /// else stays on the phone. Says whether it comes here.
    async fn talk(self: Arc<Self>, body: &Value) -> Result<Value> {
        let peer = self.peer_for(body)?;
        let here = self.place(&peer) == Place::Computer;
        let moved = self.clone().route(peer, if here { Place::Computer } else { Place::Phone }).await;
        if let Err(err) = &moved {
            tracing::info!("the call's sound stays on the phone: {err:#}");
        }
        Ok(json!(here && moved.is_ok()))
    }

    async fn move_to(self: Arc<Self>, body: &Value) -> Result<Value> {
        let peer = self.peer_for(body)?;
        self.clone().route(peer, place_in(body)?).await?;
        self.audio_now(body).await
    }

    /// Where the user talks in the calls they answer or dial here from now on.
    async fn prefer(&self, body: &Value) -> Result<Value> {
        let peer = self.peer_for(body)?;
        self.set_place(&peer, place_in(body)?);
        self.audio_now(body).await
    }

    /// Moves the sound of the calls going on to the computer or back to the phone. Sound that
    /// cannot come here stays where it is, and the error says why.
    async fn route(self: Arc<Self>, peer: PeerId, place: Place) -> Result<()> {
        if place == Place::Computer {
            let facts = self.facts(self.address(&peer)).await;
            if let Some(problem) = self.problem(&peer, &facts).await {
                bail!(problem.words);
            }
        }
        self.tell_phone(&peer, place).await?;
        self.failures.lock().unwrap().remove(&peer);
        let stayed = self.sounds.lock().unwrap().entry(peer).or_default().asked(place == Place::Computer);
        self.carried.lock().unwrap().retain(|(phone, id), _| *phone != peer || !stayed.contains(id));
        match place {
            // The link carries the sound; Bluetooth joins in only for a phone already paired for it.
            Place::Computer => {
                self.tried.lock().unwrap().remove(&peer);
                self.clone().reconnect(peer);
            }
            Place::Phone => {
                if let Some(address) = self.address(&peer) {
                    let gone = async_runtime::spawn_blocking(move || platform::disconnect(&address)).await?;
                    self.failed(&peer, &gone);
                }
            }
        }
        let _ = self.changes.send(());
        self.carry_calls(peer);
        Ok(())
    }

    async fn connect(&self, peer: PeerId, address: String) {
        self.tried.lock().unwrap().insert(peer, Instant::now());
        self.set_busy(&peer, Some(Busy::Connecting));
        let connected = async_runtime::spawn_blocking(move || {
            platform::connect(&address)?;
            // A call already going on moves over too, as it would to a headset turned on mid-call.
            platform::pull(&address);
            anyhow::Ok(())
        })
        .await
        .unwrap_or_else(|err| Err(err.into()));
        self.failed(&peer, &connected);
        self.set_busy(&peer, None);
    }

    /// Connects a phone whose call should sound here, unless that was just tried. At any other time
    /// Android would give a call to this computer that the user takes on the phone.
    fn reconnect(self: Arc<Self>, peer: PeerId) {
        let recently = self.tried.lock().unwrap().get(&peer).is_some_and(|tried| tried.elapsed() < RETRY);
        if !self.comes(&peer) || recently || self.busy.lock().unwrap().contains_key(&peer) {
            return;
        }
        // Connecting would pull that call over.
        if self.stays(&peer).is_some() {
            return;
        }
        let Some(address) = self.address(&peer) else { return };
        async_runtime::spawn(async move {
            let facts = self.facts(Some(address.clone())).await;
            // Bluetooth hands-free is only the fallback, for when the link cannot carry the sound.
            if by_bluetooth(&facts) && !facts.connected && self.link_problem(&peer).await.is_some() {
                self.connect(peer, address).await;
            }
        });
    }

    /// Keeps the UI up to date with Bluetooth and PipeWire, and links a call's sound
    /// should WirePlumber leave it unlinked.
    async fn follow(self: Arc<Self>, mut changes: UnboundedReceiver<()>) {
        while changes.recv().await.is_some() {
            sleep(SETTLE).await;
            while changes.try_recv().is_ok() {}
            let Ok(peer) = self.peer() else { continue };
            let facts = self.tell(&peer).await;
            match self.address(&peer).filter(|_| facts.sounding) {
                Some(address) => self.bridge(&address).await,
                None => drop(self.bridge.lock().unwrap().take()),
            }
        }
    }

    async fn bridge(&self, address: &str) {
        if self.bridge.lock().unwrap().is_some() {
            return;
        }
        sleep(LINK_WAIT).await;
        match platform::bridge(address).await {
            Ok(bridge) => *self.bridge.lock().unwrap() = Some(bridge),
            Err(err) => tracing::warn!("linking the call's sound: {err:#}"),
        }
    }
}

pub struct Calls {
    shared: Arc<Shared>,
}

impl Calls {
    pub fn start(phone: Phone, notes: Own) -> Arc<dyn Feature> {
        // Only one Orither runs at a time, so any link left now was left by a crash.
        platform::tidy();
        let (changes, heard) = mpsc::unbounded_channel();
        platform::watch(changes.clone());
        let places = preferences::read(&phone.app, PLACES).unwrap_or_default();
        let shared = Arc::new(Shared {
            ringing: ringing::Ringing::start(phone.clone(), notes),
            phone,
            places: Mutex::new(places),
            busy: Mutex::default(),
            failures: Mutex::default(),
            tried: Mutex::default(),
            told: Mutex::default(),
            bridge: Mutex::default(),
            carried: Mutex::default(),
            sounds: Mutex::default(),
            changes,
        });
        async_runtime::spawn(shared.clone().follow(heard));
        Arc::new(Self { shared })
    }

    /// Whether `peer` is the phone whose calls the computer follows.
    fn followed(&self, peer: &PeerId) -> bool {
        self.shared.phone.selected() == Some(*peer)
    }
}

#[async_trait::async_trait]
impl Feature for Calls {
    fn id(&self) -> &'static str {
        "calls"
    }

    fn in_use(&self, peer: &PeerId) -> bool {
        self.shared.sounds.lock().unwrap().get(peer).is_some_and(Sounds::any)
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        let shared = self.shared.clone();
        Some(match method {
            "audio" => shared.audio_now(body).await,
            "pair" => shared.pair(body).await,
            "route" => shared.move_to(body).await,
            "talk" => shared.talk(body).await,
            "prefer" => shared.prefer(body).await,
            "microphone-settings" => shared.phone.app.opener().open_url(MICROPHONE_SETTINGS, None::<&str>).map(|()| Value::Null).map_err(Into::into),
            _ => return None,
        })
    }

    fn connected(&self, session: &Session) {
        let followed = self.followed(&session.peer());
        self.shared.clone().came(session.clone(), followed);
        if followed {
            let _ = self.shared.changes.send(());
        }
    }

    fn switched(&self, session: Option<&Session>) {
        let _ = self.shared.changes.send(());
        if let Some(session) = session {
            self.shared.clone().reconnect(session.peer());
        }
    }

    /// A call is a good moment to bring its sound here, should the phone have dropped
    /// the computer. The notice still goes on to the UI.
    fn notice(&self, peer: &PeerId, method: &str, body: &Value) -> bool {
        if method == "changed" {
            self.shared.told(*peer, body.clone());
            if in_call(body) && self.followed(peer) {
                self.shared.clone().reconnect(*peer);
            }
        }
        false
    }

    fn replaced(&self, old: &PeerId, new: &Peer) {
        let mut places = self.shared.places.lock().unwrap();
        if preferences::hand_over(&mut places, old, &new.id) {
            preferences::write(&self.shared.phone.app, PLACES, &*places);
            let (shared, new) = (self.shared.clone(), new.id);
            tauri::async_runtime::spawn(async move { shared.tell(&new).await });
        }
    }

    fn disconnected(&self, peer: &PeerId) {
        self.shared.ringing.gone(*peer);
        self.shared.gone(peer);
    }

    fn stopping(&self) {
        self.shared.carried.lock().unwrap().clear();
        *self.shared.bridge.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(adapter: bool, paired: bool, connected: bool) -> Facts {
        Facts { unsupported: None, adapter, paired, connected, sounding: false }
    }

    #[test]
    fn what_is_missing_first_is_what_shows() {
        let unsupported = Facts { unsupported: Some("no PipeWire".into()), ..facts(true, true, true) };
        assert_eq!(state_of(&unsupported, true, None), State::Unsupported);
        assert_eq!(state_of(&facts(false, true, true), true, None), State::NoBluetooth);
        assert_eq!(state_of(&facts(true, true, true), false, None), State::UnknownPhone);
        assert_eq!(state_of(&facts(true, false, false), true, None), State::Unpaired);
    }

    #[test]
    fn pairing_and_connecting_show_until_they_are_done() {
        assert_eq!(state_of(&facts(true, false, false), true, Some(Busy::Pairing)), State::Pairing);
        assert_eq!(state_of(&facts(true, true, false), true, Some(Busy::Connecting)), State::Connecting);
        assert_eq!(state_of(&facts(true, true, true), true, Some(Busy::Connecting)), State::Connected);
        assert_eq!(state_of(&facts(true, true, false), true, None), State::Disconnected);
    }

    #[test]
    fn the_ui_reads_states_and_places_as_words() {
        let audio = Audio { state: State::NoBluetooth, place: Where::Computer, prefers: Place::Phone, here: true, why: None, detail: None };
        let told = json!({ "state": "no-bluetooth", "where": "computer", "prefers": "phone", "here": true, "why": null, "detail": null });
        assert_eq!(serde_json::to_value(audio).unwrap(), told);
        assert_eq!(serde_json::to_value(Where::Another).unwrap(), json!("another"));
        assert_eq!(serde_json::to_value(Why::SlowLink).unwrap(), json!("slow-link"));
        assert_eq!(serde_json::from_value::<Place>(json!("phone")).unwrap(), Place::Phone);
        assert!(serde_json::from_value::<Place>(json!("tablet")).is_err());
    }

    #[test]
    fn a_phone_says_whether_it_hands_a_calls_sound_over() {
        let list = |limits: Value| json!({ "items": [{ "id": "touch", "limits": ["no-sound"] }, { "id": "calls", "limits": limits }] });
        assert!(kept_by_phone(&list(json!(["no-sound"]))));
        assert!(!kept_by_phone(&list(json!([]))));
    }

    #[test]
    fn bluetooth_carries_only_for_a_paired_phone() {
        assert!(by_bluetooth(&facts(true, true, false)));
        assert!(!by_bluetooth(&facts(true, false, false)));
        assert!(!by_bluetooth(&facts(false, true, false)));
        assert!(!by_bluetooth(&Facts { unsupported: Some("no".into()), ..facts(true, true, true) }));
    }

    #[test]
    fn only_live_calls_want_sound() {
        assert!(in_call(&json!({ "calls": [{ "state": "ended" }, { "state": "ringing" }] })));
        assert!(!in_call(&json!({ "calls": [{ "state": "ended" }] })));
        assert!(!in_call(&json!({ "calls": [] })));
        assert!(!in_call(&json!(null)));
    }
}
