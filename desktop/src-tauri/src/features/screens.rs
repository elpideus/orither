//! The computer's screens on the phone, the way AnyDesk shows a computer: the phone sees one
//! of the computer's monitors at a time and controls the computer as a trackpad, through the
//! `input` feature.
//!
//! The phone calls `screens.offer` to learn whether this computer can, then `screens.open {request}`,
//! and gets `{session, screens: [{name, x, y, width, height}]}` once the desktop shares its
//! monitors: the person is asked the first time, by the desktop on Linux and by Orither itself
//! on Windows ([`platform`]). The phone opens `screens.video {session, screen}` for the
//! one it shows (paced H.264 in scrcpy's framing, as the Wireless Monitor's), and opens
//! another when the person picks another, saying `screens.point {session, screen}` so that the
//! pointer moves onto it. `screens.close {session?, request?}` ends it, as does a link that stays
//! away for [`GRACE`]. While the person is asked there is no session, only the number of the
//! phone's `open`: naming that takes the question back where Orither asks, and has the desktop's
//! answer come to nothing ([`starts`](super::starts)).
//!
//! The person is asked about the phone, so the phone cannot answer: nothing it does with its
//! trackpad and keyboard reaches the computer until then ([`Phone::ignore`]).
//!
//! On Windows the person can also end it from the tray, which is `screens.stop` from this side.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use async_trait::async_trait;
use orither_link::{IncomingStream, PeerId, rate};
use orither_monitor::{
    screens::Screens,
    video::{self, Picture},
};
use serde_json::{Value, json};

use super::{
    Feature, Phone,
    on_show::OnShow,
    starts::{Starts, request},
};

#[cfg_attr(target_os = "linux", path = "screens/linux.rs")]
#[cfg_attr(windows, path = "screens/windows.rs")]
mod platform;

use platform::Platform;

const ID: &str = "screens";
/// How long the screens stay shared after the phone's link dropped, and with one that has not taken
/// their pictures yet.
const GRACE: Duration = Duration::from_secs(30);
const FPS: u32 = 60;
#[cfg(windows)]
const STOPPED: &str = "Your computer stopped sharing its screens.";
const LEFT: &str = "The phone no longer wants to see the screens.";
const BLUETOOTH: &str = "Seeing the computer's screens needs Wi-Fi, a USB cable or the internet: Bluetooth is too slow for it.";

struct Open {
    peer: PeerId,
    screens: Arc<Screens>,
    _on_show: OnShow,
    /// The phone's number for the `open` that got it this session last.
    request: Option<u64>,
    /// Whether the phone ever took the pictures.
    watched: bool,
    /// Since when nobody is known to watch: the phone's link dropped, or it has not taken the pictures yet.
    left: Option<Instant>,
}

/// The sessions that are open, and the platform's word to whoever is at the computer.
struct Shared {
    platform: Platform,
    open: Mutex<HashMap<u64, Open>>,
    /// Locked after `open`, where both are.
    starts: Mutex<Starts>,
}

pub struct ComputerScreens {
    phone: Phone,
    shared: Arc<Shared>,
    next: AtomicU64,
}

impl Shared {
    /// Ends the sessions that `over` picks. Dropping the last handle on the screens ends the
    /// capture.
    fn end(&self, over: impl Fn(u64, &Open) -> bool) {
        let mut open = self.open.lock().unwrap();
        let before = open.len();
        open.retain(|id, session| !over(*id, session));
        let ended = open.len() != before;
        drop(open);
        if ended {
            self.tell();
        }
    }

    /// Ends the session if [`GRACE`] from now its phone has not come for it.
    fn await_phone(self: &Arc<Self>, id: u64, open: &mut Open) {
        open.left = Some(Instant::now());
        let shared = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(GRACE).await;
            shared.end(|open, session| open == id && session.left.is_some_and(|left| left.elapsed() >= GRACE));
        });
    }

    fn tell(&self) {
        let phones: Vec<PeerId> = self.open.lock().unwrap().values().map(|open| open.peer).collect();
        self.platform.shared_with(&phones);
    }
}

impl ComputerScreens {
    pub fn new(phone: Phone) -> Arc<Self> {
        let shared = Shared { platform: Platform::new(phone.clone()), open: Mutex::default(), starts: Mutex::default() };
        Arc::new(Self { phone, shared: Arc::new(shared), next: AtomicU64::new(1) })
    }

    async fn open(&self, peer: &PeerId, request: Option<u64>) -> Result<Value> {
        if self.phone.session_of(peer)?.route() == orither_link::Route::Nearby {
            bail!(BLUETOOTH);
        }
        {
            let mut open = self.shared.open.lock().unwrap();
            if !self.shared.starts.lock().unwrap().ask(peer, request) {
                bail!(LEFT);
            }
            // The same phone asking again, after its link came back or from a new view, gets the
            // session it had.
            if let Some((id, open)) = open.iter_mut().find(|(_, open)| open.peer == *peer) {
                open.request = request;
                self.shared.await_phone(*id, open);
                return Ok(describe(*id, &open.screens));
            }
        }
        let screens = self.shared.platform.open(peer).await?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let answer = describe(id, &screens);
        let mut new = Open { peer: *peer, screens: Arc::new(screens), _on_show: OnShow::begin(), request, watched: false, left: None };
        {
            let mut open = self.shared.open.lock().unwrap();
            // The person may have allowed it long after the phone left, and nobody would see them.
            if !self.shared.starts.lock().unwrap().wants(peer, request) {
                bail!(LEFT);
            }
            tracing::info!("{} screens shared with {peer}", new.screens.screens.len());
            self.shared.await_phone(id, &mut new);
            open.insert(id, new);
        }
        self.shared.tell();
        Ok(answer)
    }

    fn get(&self, peer: &PeerId, body: &Value) -> Result<Arc<Screens>> {
        let id = body["session"].as_u64().context("no session")?;
        let open = self.shared.open.lock().unwrap();
        let open = open.get(&id).filter(|open| open.peer == *peer).ok_or_else(|| anyhow!("no screens {id}"))?;
        Ok(open.screens.clone())
    }

    /// The person ends it at the computer. The phone would open it again by itself, so it is
    /// told why, and the person is asked before it sees them again.
    #[cfg(windows)]
    fn stop(&self) {
        let sessions: Vec<(u64, PeerId)> = self.shared.open.lock().unwrap().iter().map(|(id, open)| (*id, open.peer)).collect();
        self.shared.platform.forget(&sessions.iter().map(|(_, peer)| peer.to_string()).collect::<Vec<_>>());
        for (id, peer) in &sessions {
            tell_failed(&self.phone, peer, ID, &json!(id), STOPPED);
        }
        self.shared.end(|_, _| true);
    }

    fn close(&self, peer: &PeerId, body: &Value) {
        let starts = || self.shared.starts.lock().unwrap();
        // The question that the person has before them may be about a newer `open` than this one.
        if starts().wants(peer, request(body)) {
            self.shared.platform.no_longer_asks(peer);
        }
        starts().take_back(peer, body);
        self.shared.end(|id, open| open.peer == *peer && starts().ends(peer, body, id, open.request));
    }
}

/// What the phone needs to offer the screens: their number, names and shapes.
fn describe(id: u64, screens: &Screens) -> Value {
    let list: Vec<Value> = screens
        .screens
        .iter()
        .map(|screen| {
            let (x, y) = screen.position.unwrap_or_default();
            let (width, height) = screen.size.unwrap_or_default();
            json!({ "name": screen.name, "x": x, "y": y, "width": width, "height": height })
        })
        .collect();
    json!({ "session": id, "screens": list })
}

/// Tells the phone why its pictures cannot start, where it would otherwise only see the stream
/// end.
pub(super) fn tell_capture_failed(phone: &Phone, incoming: &IncomingStream, kind: &str, err: anyhow::Error) -> anyhow::Error {
    tell_failed(phone, &incoming.peer, kind, &incoming.body["session"], &format!("This computer could not capture its screen: {err:#}"));
    err
}

/// `monitor.failed {kind, session, why}`, `kind` being `monitor` or `screens`: the phone does
/// not start the pictures again by itself.
fn tell_failed(phone: &Phone, peer: &PeerId, kind: &str, session: &Value, why: &str) {
    if let Ok(link) = phone.session_of(peer) {
        let _ = link.notify("monitor", "failed", json!({ "kind": kind, "session": session, "why": why }));
    }
}

#[async_trait]
impl Feature for ComputerScreens {
    fn id(&self) -> &'static str {
        ID
    }

    fn in_use(&self, peer: &PeerId) -> bool {
        self.shared.open.lock().unwrap().values().any(|open| open.peer == *peer)
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        #[cfg(windows)]
        if method == "stop" {
            self.stop();
            return Some(Ok(Value::Null));
        }
        self.shared.platform.command(method, body)
    }

    async fn answer(&self, peer: &PeerId, method: &str, body: &Value) -> Option<Result<Value>> {
        match method {
            "offer" => Some(Ok(match self.shared.platform.blocked().await {
                None => json!({ "supported": true }),
                Some(why) => json!({ "supported": false, "why": why }),
            })),
            "open" => Some(self.open(peer, request(body)).await),
            "close" => {
                self.close(peer, body);
                Some(Ok(Value::Null))
            }
            _ => None,
        }
    }

    fn notice(&self, peer: &PeerId, method: &str, body: &Value) -> bool {
        match method {
            "close" => self.close(peer, body),
            "point" => {
                let screen = body["screen"].as_u64().and_then(|screen| usize::try_from(screen).ok());
                if let (Ok(screens), Some(screen)) = (self.get(peer, body), screen) {
                    screens.point_at(screen);
                }
            }
            _ => return false,
        }
        true
    }

    async fn stream(&self, incoming: IncomingStream) -> Result<()> {
        if incoming.method != "video" {
            bail!("screens take no stream {}", incoming.method);
        }
        let screens = self.get(&incoming.peer, &incoming.body)?;
        for open in self.shared.open.lock().unwrap().values_mut().filter(|open| Arc::ptr_eq(&open.screens, &screens)) {
            (open.watched, open.left) = (true, None);
        }
        let index = incoming.body["screen"].as_u64().context("no screen")? as usize;
        let route = self.phone.session_of(&incoming.peer)?.route();
        let top = rate::monitor_top(route).context(BLUETOOTH)?;
        // The screen's own size: the phone fits it to its own, and zooms.
        let picture = Picture { width: 0, height: 0, fps: FPS, kbps: top / 1000, encoder: None };
        let video = match tokio::task::spawn_blocking(move || screens.video(index, picture)).await? {
            Ok(video) => video,
            Err(err) => {
                // The desktop may have ended it. The phone asks again, and gets a new one then.
                let failed = incoming.body["session"].as_u64();
                self.shared.end(|id, _| Some(id) == failed);
                return Err(tell_capture_failed(&self.phone, &incoming, ID, err));
            }
        };
        tracing::info!("screen {} to the phone: {}x{} with {}", index + 1, video.width, video.height, video.encoder.name());
        video::send_video(video, incoming.stream, top).await
    }

    /// A phone that came back in time keeps its screens, whatever it asks first.
    fn connected(&self, session: &orither_link::Session) {
        let peer = session.peer();
        self.shared.platform.no_longer_asks(&peer);
        for open in self.shared.open.lock().unwrap().values_mut().filter(|open| open.peer == peer && open.watched) {
            open.left = None;
        }
    }

    #[cfg(windows)]
    fn replaced(&self, old: &PeerId, new: &orither_link::Peer) {
        self.shared.platform.replaced(old, new);
    }

    fn disconnected(&self, peer: &PeerId) {
        self.shared.platform.no_longer_asks(peer);
        for (id, open) in self.shared.open.lock().unwrap().iter_mut().filter(|(_, open)| open.peer == *peer) {
            self.shared.await_phone(*id, open);
        }
    }

    fn stopping(&self) {
        self.shared.open.lock().unwrap().clear();
    }
}
