//! The computer's screens on the phone, the way AnyDesk shows a computer: the phone sees one
//! of the computer's monitors at a time and controls the computer as a trackpad, through the
//! `input` feature.
//!
//! The phone calls `screens.offer` to learn whether this computer can, then `screens.open`,
//! and gets `{session, screens: [{name, x, y, width, height}]}` once the desktop shares its
//! monitors: it asks its user the first time, in its own dialog, and the restore token kept
//! in [`TOKEN`] skips that later. The phone opens `screens.video {session, screen}` for the
//! one it shows (paced H.264 in scrcpy's framing, as the Wireless Monitor's), and opens
//! another when the person picks another, saying `screens.point {session, screen}` so that the
//! pointer moves onto it. `screens.close {session}` ends it, as does a link that stays away
//! for [`GRACE`].
//!
//! Linux only, through the desktop's ScreenCast portal.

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
    portal::Portal,
    screens::{Options, Screens},
    session::{self, Picture},
};
use serde_json::{Value, json};

use super::{Feature, Phone};
use crate::preferences;

const ID: &str = "screens";
/// The app id the portal knows Orither by, as for the monitor.
const APP_ID: &str = "dev.orither.desktop";
const TOKEN: &str = "screens-restore-token";
/// How long the desktop's dialog may wait for the person.
const ANSWER_WITHIN: Duration = Duration::from_secs(120);
/// How long the screens stay shared after the phone's link dropped.
const GRACE: Duration = Duration::from_secs(30);
const FPS: u32 = 60;
const NO_PORTAL: &str = "This computer's desktop cannot share its screens. It needs a desktop portal with screen sharing, as KDE Plasma and GNOME have.";
const REFUSED: &str = "Your computer did not allow sharing its screens. Try again, and allow it there.";
const BLUETOOTH: &str = "Seeing the computer's screens needs Wi-Fi, a USB cable or the internet: Bluetooth is too slow for it.";

struct Open {
    peer: PeerId,
    screens: Arc<Screens>,
    /// When the phone's link dropped, while it has not come back.
    left: Option<Instant>,
}

pub struct ComputerScreens {
    phone: Phone,
    open: Arc<Mutex<HashMap<u64, Open>>>,
    next: AtomicU64,
}

impl ComputerScreens {
    pub fn new(phone: Phone) -> Arc<Self> {
        Arc::new(Self { phone, open: Arc::default(), next: AtomicU64::new(1) })
    }

    async fn offer() -> Value {
        let supported = tokio::task::spawn_blocking(|| Portal::connect(None).map(|portal| portal.offer().screens()))
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false);
        if supported { json!({ "supported": true }) } else { json!({ "supported": false, "why": NO_PORTAL }) }
    }

    async fn open(&self, peer: &PeerId) -> Result<Value> {
        if self.phone.session_of(peer)?.route() == orither_link::Route::Nearby {
            bail!(BLUETOOTH);
        }
        // The same phone asking again, after its link came back or from a new view, gets the
        // session it had.
        if let Some((id, open)) = self.open.lock().unwrap().iter_mut().find(|(_, open)| open.peer == *peer) {
            open.left = None;
            return Ok(describe(*id, &open.screens));
        }
        let app = self.phone.app.clone();
        let restore_token = preferences::read::<String>(&app, TOKEN);
        let options = Options { app_id: Some(APP_ID.into()), restore_token, answer_within: ANSWER_WITHIN };
        let screens = tokio::task::spawn_blocking(move || Screens::open(options)).await?.map_err(explain)?;
        // A token is good for one start, so each start leaves the next one.
        if let Some(token) = &screens.restore_token {
            preferences::write(&app, TOKEN, token);
        }
        tracing::info!("{} screens shared with {peer}", screens.screens.len());
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let answer = describe(id, &screens);
        self.open.lock().unwrap().insert(id, Open { peer: *peer, screens: Arc::new(screens), left: None });
        Ok(answer)
    }

    fn get(&self, peer: &PeerId, body: &Value) -> Result<Arc<Screens>> {
        let id = body["session"].as_u64().context("no session")?;
        let open = self.open.lock().unwrap();
        let open = open.get(&id).filter(|open| open.peer == *peer).ok_or_else(|| anyhow!("no screens {id}"))?;
        Ok(open.screens.clone())
    }

    fn close(&self, peer: &PeerId, body: &Value) {
        if let Some(id) = body["session"].as_u64() {
            let mut open = self.open.lock().unwrap();
            if open.get(&id).is_some_and(|open| open.peer == *peer) {
                // Dropping the last handle ends the portal session.
                open.remove(&id);
            }
        }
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

/// Words for the person, where the portal's would mean nothing to them.
fn explain(err: anyhow::Error) -> anyhow::Error {
    match err.downcast_ref::<orither_monitor::portal::Failure>() {
        Some(orither_monitor::portal::Failure::Refused) => anyhow!(REFUSED),
        Some(_) => anyhow!(NO_PORTAL),
        None => err,
    }
}

#[async_trait]
impl Feature for ComputerScreens {
    fn id(&self) -> &'static str {
        ID
    }

    async fn answer(&self, peer: &PeerId, method: &str, body: &Value) -> Option<Result<Value>> {
        match method {
            "offer" => Some(Ok(Self::offer().await)),
            "open" => Some(self.open(peer).await),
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
        let index = incoming.body["screen"].as_u64().context("no screen")? as usize;
        let route = self.phone.session_of(&incoming.peer)?.route();
        let top = rate::monitor_top(route).context(BLUETOOTH)?;
        // The screen's own size: the phone fits it to its own, and zooms.
        let picture = Picture { width: 0, height: 0, fps: FPS, kbps: top / 1000, encoder: None };
        let video = match tokio::task::spawn_blocking(move || screens.video(index, picture)).await? {
            Ok(video) => video,
            Err(err) => return Err(super::monitor::tell_capture_failed(&self.phone, &incoming, ID, err)),
        };
        tracing::info!("screen {} to the phone: {}x{} with {}", index + 1, video.width, video.height, video.encoder.name());
        session::send_video(video, incoming.stream, top).await
    }

    /// A phone that came back in time keeps its screens, whatever it asks first.
    fn connected(&self, session: &orither_link::Session) {
        let peer = session.peer();
        for open in self.open.lock().unwrap().values_mut().filter(|open| open.peer == peer) {
            open.left = None;
        }
    }

    fn disconnected(&self, peer: &PeerId) {
        let mut open = self.open.lock().unwrap();
        let leaving: Vec<u64> = open
            .iter_mut()
            .filter(|(_, open)| open.peer == *peer)
            .map(|(id, open)| {
                open.left = Some(Instant::now());
                *id
            })
            .collect();
        drop(open);
        for id in leaving {
            let open = self.open.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(GRACE).await;
                let mut open = open.lock().unwrap();
                if open.get(&id).is_some_and(|screens| screens.left.is_some_and(|left| left.elapsed() >= GRACE)) {
                    tracing::info!("screens {id}: the phone did not come back");
                    open.remove(&id);
                }
            });
        }
    }

    fn stopping(&self) {
        self.open.lock().unwrap().clear();
    }
}
