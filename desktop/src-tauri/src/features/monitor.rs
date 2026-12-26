//! The Wireless Monitor, the computer's side: a phone or tablet asks for a monitor, the
//! desktop makes one ([`orither_monitor`], through its portal and its own dialog), and its
//! pictures go to the phone paced while touch comes back.
//!
//! The phone calls `monitor.offer` to learn whether this computer can make one (`{supported,
//! why}`), then `monitor.start {width, height, density, request}` with its screen in pixels and
//! gets `{session, width, height, scale}`, then opens `monitor.video {session}` (paced
//! H.264, scrcpy's framing) and `monitor.input {session}` (16-byte records, see
//! `orither_monitor::record`). `monitor.stop {session?, request?}` ends it, or has the desktop's
//! answer to that start come to nothing ([`starts`](super::starts)); the computer says
//! `monitor.ended {session, why}` when the desktop ends it.
//!
//! A link that drops keeps the monitor for [`GRACE`], so the windows on it stay put
//! through a moment without Wi-Fi; the phone that asks again in time gets the same one. A new one
//! waits as long for the phone to take its pictures.
//!
//! Over a USB cable (the `cable` feature) the pictures go at the highest bit rate and with the
//! least delay, which makes motion on the phone the smoothest.
//!
//! Behind the `monitor` cargo feature, which is on by default, and Linux only.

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
use orither_link::{IncomingStream, PeerId, Route, rate};
use orither_monitor::{
    portal::{Failure, Portal},
    record::{Record, SIZE},
    session::{Monitor, Opened, Options},
    video::{self, Picture},
};
use serde_json::{Value, json};

use super::{
    Feature, Phone, is_kde_on_x11,
    on_show::OnShow,
    starts::{Starts, request},
};
use crate::preferences;

const ID: &str = "monitor";
/// The app id the portal knows Orither by. KDE keys the dialog, the restore token and the
/// output's remembered place and scale by it (docs/wireless-monitor.md, the owner's call).
const APP_ID: &str = "dev.orither.desktop";
const TOKEN: &str = "monitor-restore-token";
/// How long the desktop's dialog may wait for the person.
const ANSWER_WITHIN: Duration = Duration::from_secs(120);
/// How long a monitor outlives the link that dropped, and how long a new one waits for its phone.
const GRACE: Duration = Duration::from_secs(30);
const FPS: u32 = 60;
const NO_PORTAL: &str = "This computer's desktop cannot make a second screen. It needs KDE Plasma 6 or GNOME with a desktop portal that makes virtual monitors.";
const KDE_ON_X11: &str = "On X11, KDE makes no second screen. Choose the Wayland session when you log in to this computer.";
const UNANSWERED: &str = "Nobody answered on your computer. Try again, and allow it there.";
const FAILED: &str = "Your computer could not start the second screen.";
const REFUSED: &str = "Your computer did not allow the second screen. Try again, and allow it there.";
const LEFT: &str = "The phone no longer wants a second screen.";

struct Open {
    peer: PeerId,
    monitor: Arc<Monitor>,
    _on_show: OnShow,
    width: u32,
    height: u32,
    route: Route,
    /// The phone's number for the start that got it this monitor last.
    request: Option<u64>,
    /// Whether the phone ever took its pictures.
    watched: bool,
    /// Since when nobody is known to watch: the phone's link dropped, or it has not taken the pictures yet.
    left: Option<Instant>,
}

pub struct WirelessMonitor {
    phone: Phone,
    open: Arc<Mutex<HashMap<u64, Open>>>,
    /// Locked after `open`, where both are.
    starts: Mutex<Starts>,
    next: AtomicU64,
}

impl WirelessMonitor {
    pub fn new(phone: Phone) -> Arc<Self> {
        Arc::new(Self { phone, open: Arc::default(), starts: Mutex::default(), next: AtomicU64::new(1) })
    }

    async fn start(&self, peer: &PeerId, body: &Value) -> Result<Value> {
        if is_kde_on_x11() {
            bail!(KDE_ON_X11);
        }
        let session = self.phone.session_of(peer)?;
        let route = session.route();
        if rate::monitor_top(route).is_none() {
            bail!("A second screen needs Wi-Fi, a USB cable or the internet: Bluetooth is too slow for it.");
        }
        let number = |key: &str| body[key].as_u64().map(|value| value as u32);
        let (width, height) = fit(number("width").context("no width")?, number("height").context("no height")?, route);
        let scale = scale_for(body["density"].as_f64().unwrap_or(160.0));
        let request = request(body);
        {
            let mut open = self.open.lock().unwrap();
            if !self.starts.lock().unwrap().ask(peer, request) {
                bail!(LEFT);
            }
            // The same phone asking again after its link came back gets the monitor it had.
            if let Some((id, open)) = open.iter_mut().find(|(_, open)| open.peer == *peer) {
                open.request = request;
                self.await_phone(*id, open);
                return Ok(json!({ "session": id, "width": open.width, "height": open.height, "scale": scale }));
            }
        }
        // Until the desktop's answer, as for the computer's screens.
        let _ignoring = self.phone.ignore(*peer);
        let app = self.phone.app.clone();
        let restore_token = preferences::read::<String>(&app, TOKEN);
        let options = Options { app_id: Some(APP_ID.into()), restore_token, answer_within: ANSWER_WITHIN };
        let monitor = tokio::task::spawn_blocking(move || Monitor::open(options)).await?.map_err(explain)?;
        let Opened { name, restore_token } = monitor.opened.clone();
        // A token is good for one start, so each start leaves the next one.
        if let Some(token) = restore_token {
            preferences::write(&app, TOKEN, &token);
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut new = Open { peer: *peer, monitor: Arc::new(monitor), _on_show: OnShow::begin(), width, height, route, request, watched: false, left: None };
        let mut open = self.open.lock().unwrap();
        // The person may have allowed it long after the phone left. Nobody would see it, or could end it.
        if !self.starts.lock().unwrap().wants(peer, request) {
            tracing::info!("monitor {name} goes: {peer} left before it was there");
            bail!(LEFT);
        }
        tracing::info!("monitor {name} for {peer}, {width}x{height} over {route:?}");
        self.await_phone(id, &mut new);
        open.insert(id, new);
        Ok(json!({ "session": id, "width": width, "height": height, "scale": scale }))
    }

    /// Whether the desktop may be asking what this phone must not answer. The question may be on
    /// this very monitor.
    fn asked(&self, peer: &PeerId) -> bool {
        self.phone.ignored.has(peer) || self.phone.control_asked.load(Ordering::Relaxed)
    }

    fn get(&self, peer: &PeerId, body: &Value) -> Result<(Arc<Monitor>, u32, u32, Route)> {
        let id = body["session"].as_u64().context("no session")?;
        let open = self.open.lock().unwrap();
        let open = open.get(&id).filter(|open| open.peer == *peer).ok_or_else(|| anyhow!("no monitor {id}"))?;
        Ok((open.monitor.clone(), open.width, open.height, open.route))
    }

    fn stop(&self, peer: &PeerId, body: &Value) {
        let mut open = self.open.lock().unwrap();
        let mut starts = self.starts.lock().unwrap();
        starts.take_back(peer, body);
        // Dropping the last handle closes the portal session: the output goes away.
        open.retain(|id, open| open.peer != *peer || !starts.ends(peer, body, *id, open.request));
    }

    /// Ends the monitor if [`GRACE`] from now its phone has not come for it.
    fn await_phone(&self, id: u64, open: &mut Open) {
        open.left = Some(Instant::now());
        let open = self.open.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(GRACE).await;
            let mut open = open.lock().unwrap();
            if open.get(&id).is_some_and(|monitor| monitor.left.is_some_and(|left| left.elapsed() >= GRACE)) {
                tracing::info!("monitor {id}: its phone did not come for it");
                open.remove(&id);
            }
        });
    }
}

/// The phone's screen fitted to what the route carries: the long side at most 2560 pixels
/// over a cable or the local network, 1920 over the internet and 1280 through a relay, both sides
/// multiples of 8, the shape kept.
fn fit(width: u32, height: u32, route: Route) -> (u32, u32) {
    let most = match route {
        Route::Cable | Route::Local => 2560,
        Route::Internet => 1920,
        Route::Relay | Route::Nearby => 1280,
    };
    let long = width.max(height).max(1);
    let shrink = (f64::from(most) / f64::from(long)).min(1.0);
    let side = |pixels: u32| ((f64::from(pixels) * shrink) as u32 / 8 * 8).max(200);
    (side(width), side(height))
}

/// A desktop scale for the phone's density: about three quarters of Android's, to the
/// nearest quarter (a 420 dpi phone 2, a 320 dpi tablet 1.5).
fn scale_for(density_dpi: f64) -> f64 {
    let android = density_dpi / 160.0;
    ((android * 0.75 * 4.0).round() / 4.0).clamp(1.0, 3.0)
}

#[async_trait]
impl Feature for WirelessMonitor {
    fn id(&self) -> &'static str {
        ID
    }

    fn in_use(&self, peer: &PeerId) -> bool {
        self.open.lock().unwrap().values().any(|open| open.peer == *peer)
    }

    async fn answer(&self, peer: &PeerId, method: &str, body: &Value) -> Option<Result<Value>> {
        match method {
            "offer" if is_kde_on_x11() => Some(Ok(json!({ "supported": false, "why": KDE_ON_X11 }))),
            "offer" => {
                let supported = tokio::task::spawn_blocking(|| Portal::connect(None).map(|portal| portal.offer().virtual_monitor()))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or(false);
                Some(Ok(if supported { json!({ "supported": true }) } else { json!({ "supported": false, "why": NO_PORTAL }) }))
            }
            "start" => Some(self.start(peer, body).await),
            "stop" => {
                self.stop(peer, body);
                Some(Ok(Value::Null))
            }
            _ => None,
        }
    }

    fn notice(&self, peer: &PeerId, method: &str, body: &Value) -> bool {
        if method == "stop" {
            self.stop(peer, body);
        }
        method == "stop"
    }

    async fn stream(&self, incoming: IncomingStream) -> Result<()> {
        let (monitor, width, height, route) = self.get(&incoming.peer, &incoming.body)?;
        match incoming.method.as_str() {
            "video" => {
                for open in self.open.lock().unwrap().values_mut().filter(|open| Arc::ptr_eq(&open.monitor, &monitor)) {
                    (open.watched, open.left) = (true, None);
                }
                let top = rate::monitor_top(route).context("not over Bluetooth")?;
                let picture = Picture { width, height, fps: FPS, kbps: top / 1000, encoder: None };
                let video = match tokio::task::spawn_blocking(move || monitor.video(picture)).await? {
                    Ok(video) => video,
                    Err(err) => return Err(super::screens::tell_capture_failed(&self.phone, &incoming, ID, err)),
                };
                video::send_video(video, incoming.stream, top).await
            }
            "input" => {
                let mut recv = incoming.stream.recv;
                let mut bytes = [0; SIZE];
                while recv.read_exact(&mut bytes).await.is_ok() {
                    match Record::decode(&bytes) {
                        // Its finger may be down since before, and would stay so without this.
                        Some(_) if self.asked(&incoming.peer) => monitor.release(),
                        Some(record) => monitor.input(record),
                        None => {}
                    }
                }
                // Whatever the phone held down when it went away comes up.
                monitor.release();
                Ok(())
            }
            other => bail!("monitor takes no stream {other}"),
        }
    }

    fn let_go(&self, peer: &PeerId) {
        self.open.lock().unwrap().values().filter(|open| open.peer == *peer).for_each(|open| open.monitor.release());
    }

    /// A phone that came back in time keeps its monitor, whatever it asks first.
    fn connected(&self, session: &orither_link::Session) {
        let peer = session.peer();
        for open in self.open.lock().unwrap().values_mut().filter(|open| open.peer == peer && open.watched) {
            open.left = None;
        }
    }

    fn disconnected(&self, peer: &PeerId) {
        for (id, open) in self.open.lock().unwrap().iter_mut().filter(|(_, open)| open.peer == *peer) {
            open.monitor.release();
            self.await_phone(*id, open);
        }
    }

    fn stopping(&self) {
        self.open.lock().unwrap().clear();
    }
}

/// Words for the person, where the portal's would mean nothing to them.
fn explain(err: anyhow::Error) -> anyhow::Error {
    match err.downcast_ref::<Failure>() {
        Some(Failure::Refused) => anyhow!(REFUSED),
        Some(Failure::Unanswered) => anyhow!(UNANSWERED),
        Some(Failure::Unsupported | Failure::NoScreens) => anyhow!(NO_PORTAL),
        None => {
            tracing::warn!("starting the second screen: {err:#}");
            anyhow!(FAILED)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_of_what_the_portal_says_reaches_the_phone() {
        assert_eq!(explain(anyhow!("CreateSession answered 2")).to_string(), FAILED);
        assert_eq!(explain(anyhow!(Failure::Unanswered).context("Start within 120s")).to_string(), UNANSWERED);
        assert_eq!(explain(Failure::Refused.into()).to_string(), REFUSED);
    }

    #[test]
    fn a_tablet_is_fitted_to_the_route() {
        assert_eq!(fit(2560, 1600, Route::Local), (2560, 1600));
        assert_eq!(fit(2560, 1600, Route::Internet), (1920, 1200));
        assert_eq!(fit(2560, 1600, Route::Relay), (1280, 800));
        // A phone held upright, 1080x2400: the long side is capped, both sides stay multiples of 8.
        let (w, h) = fit(1080, 2400, Route::Internet);
        assert_eq!((w % 8, h % 8), (0, 0));
        assert!(h <= 1920 && w < h);
    }

    #[test]
    fn scale_follows_density() {
        assert_eq!(scale_for(420.0), 2.0);
        assert_eq!(scale_for(320.0), 1.5);
        assert_eq!(scale_for(160.0), 1.0);
    }
}
