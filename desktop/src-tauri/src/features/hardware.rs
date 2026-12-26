//! Lends the phone's microphone, speaker and camera to this computer. A device
//! stays on for as long as it is wanted, and comes back when the phone does.

#[cfg(target_os = "linux")]
#[path = "hardware/linux.rs"]
mod platform;

#[cfg(windows)]
#[path = "hardware/windows.rs"]
mod platform;

#[cfg(not(any(target_os = "linux", windows)))]
#[path = "hardware/unsupported.rs"]
mod platform;

#[cfg(any(target_os = "linux", windows))]
#[path = "hardware/capture.rs"]
mod capture;

#[cfg(any(target_os = "linux", windows))]
#[path = "hardware/filming.rs"]
mod filming;

#[cfg(any(target_os = "linux", windows))]
#[path = "hardware/picture.rs"]
mod picture;

#[cfg(any(target_os = "linux", windows))]
#[path = "hardware/turned.rs"]
mod turned;

/// The virtual sound cables programs may have, apart from Windows' module so that it is tested
/// everywhere.
#[cfg(any(windows, test))]
#[path = "hardware/cable.rs"]
mod cable;

#[path = "hardware/lending.rs"]
mod lending;

#[path = "hardware/stops.rs"]
mod stops;

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result};
use lending::Lending;
use orither_link::{PeerId, Session};
use serde_json::{Value, json};
use stops::Stops;
use tokio::time::timeout;

use super::{Feature, Phone};
use crate::preferences;

const DEVICES: [&str; 3] = ["microphone", "speaker", "camera"];
const WANTED: &str = "hardware-wanted";
/// How long the phone may take to hear that a device was turned on again.
const HEARS_WITHIN: Duration = Duration::from_secs(5);

pub struct Hardware {
    phone: Phone,
    wanted: Mutex<HashSet<String>>,
    /// The devices there now, which [`platform`] tidies up once their tasks are dropped.
    lending: Lending,
    stops: Arc<Mutex<Stops>>,
}

/// Takes the camera out of the list that programs look for cameras in, as on a new computer.
#[cfg(windows)]
pub fn take_camera_away(app: &tauri::AppHandle) -> Result<()> {
    platform::want("camera", false, app).map(drop)
}

impl Hardware {
    pub fn new(phone: Phone) -> Arc<dyn Feature> {
        // Only one Orither runs at a time, so any device there now was left by a crash.
        platform::remove_devices();
        let wanted: HashSet<String> = preferences::read(&phone.app, WANTED).unwrap_or_else(|| platform::AT_FIRST.map(str::to_owned).into());
        for id in DEVICES {
            if let Err(err) = platform::want(id, wanted.contains(id), &phone.app) {
                tracing::warn!("{id}: {err:#}");
            }
        }
        Arc::new(Self { phone, wanted: Mutex::new(wanted), lending: Lending::default(), stops: Arc::default() })
    }

    /// Starts a device, unless something already explained why it cannot be.
    fn start(&self, id: &str, session: Session) {
        if platform::blocked(id).is_some() || self.stops.lock().unwrap().is_stopped(id) || self.lending.runs(id) {
            return;
        }
        let (stops, phone) = (self.stops.clone(), self.phone.clone());
        let work = {
            let (name, session, stops, phone) = (id.to_owned(), session.clone(), stops.clone(), phone.clone());
            async move {
                lift(&name, &session, &stops).await;
                platform::run(&name, &phone, session).await
            }
        };
        let name = id.to_owned();
        self.lending.start(id, session.peer(), work, move |ended| match ended {
            // The phone went away, and the device comes back with it.
            _ if !session.is_alive() => tracing::info!("{name}: its phone is gone"),
            Err(err) => failed(&phone, &name, &err),
            Ok(()) if stops.lock().unwrap().ended(&name) => was_stopped(&phone, &name),
            Ok(()) => {}
        });
    }

    /// The phone stopped a device: `now`, or before and it says so as it connects or refuses it.
    fn stopped(&self, peer: &PeerId, id: &str, now: bool) {
        if self.lending.lender().is_some_and(|lender| lender != *peer) || !self.stops.lock().unwrap().told(id, *peer, now) {
            return;
        }
        self.lending.stop(id);
        if now {
            was_stopped(&self.phone, id);
        } else {
            self.phone.tell_ui("hardware", "changed", Value::Null);
        }
    }

    /// Another computer has a device of the phone now, which lends it to the newest that asks.
    fn taken(&self, peer: &PeerId, id: &str) {
        if self.lending.lender() == Some(*peer) && self.stops.lock().unwrap().took(id, *peer) {
            self.lending.stop(id);
            tracing::info!("{id}: another computer has it now");
            gone(&self.phone, id, &format!("Another computer uses your phone's {id} now. Turn it on here to take it back."), true);
        }
    }

    /// Somebody turned a device on again at the phone.
    fn resumed(&self, peer: &PeerId, id: &str) {
        self.stops.lock().unwrap().resumed(id);
        let wanted = self.wanted.lock().unwrap().contains(id);
        let lends = self.phone.selected() == Some(*peer);
        if wanted && lends && let Ok(session) = self.phone.session_of(peer) {
            self.start(id, session);
        }
        self.phone.tell_ui("hardware", "changed", Value::Null);
    }

    /// Does the one-time setup a device needs, then starts it if it is wanted.
    async fn set_up(&self, body: &Value) -> Result<Value> {
        let id = body["id"].as_str().context("no device")?;
        platform::set_up(id).await?;
        let wanted = self.wanted.lock().unwrap().contains(id);
        if wanted && let Ok(session) = self.phone.session() {
            self.start(id, session);
        }
        Ok(self.devices())
    }

    fn start_wanted(&self, session: &Session) {
        let wanted: Vec<_> = self.wanted.lock().unwrap().iter().cloned().collect();
        wanted.iter().for_each(|id| self.start(id, session.clone()));
    }

    fn set(&self, body: &Value) -> Result<Value> {
        let id = body["id"].as_str().context("no device")?;
        let on = body["on"].as_bool().context("neither on nor off")?;
        let there = on && platform::want(id, true, &self.phone.app)?;
        let mut wanted = self.wanted.lock().unwrap();
        if on {
            wanted.insert(id.to_owned());
        } else {
            wanted.remove(id);
        }
        preferences::write(&self.phone.app, WANTED, &*wanted);
        drop(wanted);

        self.stops.lock().unwrap().turned(id, on);
        if on {
            match self.phone.session() {
                Ok(session) => self.start(id, session),
                Err(err) if !there => return Err(err),
                Err(_) => {}
            }
        } else {
            self.lending.stop(id);
            platform::want(id, false, &self.phone.app)?;
        }
        // The tray turns the camera off too.
        self.phone.tell_ui("hardware", "changed", Value::Null);
        Ok(Value::Null)
    }

    fn devices(&self) -> Value {
        let (wanted, stops) = (self.wanted.lock().unwrap(), self.stops.lock().unwrap());
        let device = |id: &&str| {
            let blocked = platform::blocked(id);
            let lent = wanted.contains(*id) || self.lending.runs(id);
            let stopped = lent && stops.is_stopped(id);
            let on = blocked.is_none() && lent && !stopped;
            json!({ "id": id, "on": on, "stopped": stopped, "taken": stopped && stops.is_taken(id), "blocked": blocked, "setup": platform::can_set_up(id), "how": platform::how(id) })
        };
        Value::Array(DEVICES.iter().map(device).collect())
    }
}

/// Has the phone lend a device again that somebody turned on here since it was stopped there.
async fn lift(id: &str, session: &Session, stops: &Mutex<Stops>) {
    // The speaker is only ever stopped for now.
    if id == "speaker" || !stops.lock().unwrap().unheard(id) {
        return;
    }
    let said = timeout(HEARS_WITHIN, session.call("hardware", "again", json!({ "what": id }))).await;
    if let Ok(Err(err)) = &said {
        tracing::debug!("{id}: the phone keeps no Stop: {err:#}");
    }
    if said.is_ok() && session.is_alive() {
        stops.lock().unwrap().heard(id);
    }
}

/// Tells the person why a device went by itself.
fn failed(phone: &Phone, id: &str, err: &anyhow::Error) {
    tracing::warn!("{id}: {err:#}");
    gone(phone, id, &format!("{err:#}"), false);
}

/// Somebody stopped a device at the phone, or another app there took it.
fn was_stopped(phone: &Phone, id: &str) {
    tracing::info!("{id}: stopped at the phone");
    gone(phone, id, &format!("The {id} on your phone was stopped. Turn it on here to use it again."), true);
}

/// Has the person told, and the pages look at the devices again.
fn gone(phone: &Phone, id: &str, error: &str, stopped: bool) {
    phone.tell_ui("hardware", "failed", json!({ "id": id, "error": error, "stopped": stopped }));
    phone.tell_ui("hardware", "changed", Value::Null);
}

#[async_trait::async_trait]
impl Feature for Hardware {
    fn id(&self) -> &'static str {
        "hardware"
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        Some(match method {
            "devices" => Ok(self.devices()),
            "set" => self.set(body),
            "setup" => self.set_up(body).await,
            _ => return None,
        })
    }

    /// Only the phone the UI shows lends its devices.
    fn connected(&self, session: &Session) {
        self.stops.lock().unwrap().connected(session.peer());
        let theirs = self.phone.selected() == Some(session.peer());
        if self.lending.connected(session.peer(), theirs) {
            self.start_wanted(session);
        }
    }

    fn disconnected(&self, peer: &PeerId) {
        if self.lending.lender() == Some(*peer) {
            self.lending.stop_all();
        }
    }

    /// Those of the phone before are given back, also while the one in focus now is away.
    fn switched(&self, session: Option<&Session>) {
        if session.map(Session::peer) == self.lending.lender() {
            return;
        }
        self.lending.stop_all();
        if let Some(session) = session {
            self.start_wanted(session);
        }
    }

    fn notice(&self, peer: &PeerId, method: &str, body: &Value) -> bool {
        let Some(id) = body["what"].as_str().filter(|id| DEVICES.contains(id)) else { return false };
        match method {
            "stopped" => self.stopped(peer, id, !body["session"].is_null()),
            "taken" => self.taken(peer, id),
            "resumed" => self.resumed(peer, id),
            _ => return false,
        }
        true
    }

    /// A stopped device goes once its task ends, which may come too late as Orither quits.
    fn stopping(&self) {
        self.lending.stop_all();
        platform::remove_devices();
    }
}
