//! Sets a phone up over one USB cable, from the moment it is plugged in. Orither sees the phone
//! before USB debugging is on and says the next step on it, in the words of its own menus. Once the
//! person allowed this computer and pressed "Set up my phone", the rest goes by itself: the app that
//! matches this computer, everything in the list, and the link, over the cable alone.
//!
//! The computer keeps the whole state and the UI draws it: `setup.open` answers it and starts the
//! looking, `setup.close` ends that, and the notice `setup.cable` brings it again whenever it changed.
//! [`phones`] says what is shown of a phone, [`work`] does what was asked for, and this file watches USB
//! and adb and brings the two together. Nothing runs while no screen is open and no setup is on its way.
//!
//! The person's calls each name a phone by its `id`: `words {language}` on the way to USB debugging,
//! `ask-again`, `driver`, `stop-program {pid}` and `restart-adb` for what stands in the way,
//! `start {skip}`, `skip`, `again`, `cancel` and `forget` for the setup itself.
//!
//! `gone {peer}` says whether a linked phone is on the cable without Orither, and `replaced` which links
//! were taken over by a newer one to the same phone, see [`same`].
//!
//! The app of a linked phone is updated with no cable at all, see [`update`].

mod grants;
mod holders;
mod install;
mod phones;
mod read;
mod same;
mod steps;
mod unasked;
mod update;
mod work;

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use async_trait::async_trait;
use orither_link::{Peer, PeerId, Session};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tauri::{
    Manager,
    async_runtime::{self, JoinHandle},
};
use tauri_plugin_opener::OpenerExt;
use tokio::{
    sync::Notify,
    time::{Instant, sleep, sleep_until},
};

pub(crate) use install::install_crypto;
pub use same::is_gone;

use super::{Feature, Phone, cable, notifications::Own};
use crate::{adb, link::Link, preferences, usb};
use grants::Part;
use phones::{Kept, Phones, Problem, Run, Said, State, Tracked, Wanted, World};
use read::About;
use same::Marks;
use steps::Language;
use update::Updates;

const ID: &str = "setup";
/// What is remembered of the phones, by the ids the screen knows them by.
const KEPT: &str = "cable-phones";
/// A setup whose phone was away for longer is not taken up again by itself: whoever plugs the phone in
/// tomorrow to charge it has forgotten.
const GOES_ON_WITHIN: u64 = 60 * 60;
/// A phone that did not say what it is gets asked again after this.
const ASK_AGAIN: Duration = Duration::from_secs(1);
/// A phone that did not say which one it is gets asked again after this, if its cable is still in.
const MARK_AGAIN: Duration = Duration::from_secs(10);
/// How often a phone is asked whether it has a network, while the screen says that it is ready.
const NETWORK_AGAIN: Duration = Duration::from_secs(3);

pub struct Setup {
    phone: Phone,
    updates: Arc<Updates>,
    /// The language of this computer.
    language: Language,
    phones: Mutex<Phones>,
    kept: Mutex<HashMap<String, Kept>>,
    marks: Mutex<Marks>,
    /// How many screens show the phones.
    open: AtomicUsize,
    /// What they were told last.
    told: Mutex<State>,
    /// The setups that run, by the phone's id.
    works: Mutex<HashMap<String, JoinHandle<()>>>,
    changed: Notify,
}

impl Setup {
    pub fn start(phone: Phone, notes: Own) -> Arc<dyn Feature> {
        let setup = Arc::new(Self {
            updates: Updates::new(phone.clone(), notes),
            language: steps::computers_language(),
            phones: Mutex::default(),
            kept: Mutex::new(preferences::read(&phone.app, KEPT).unwrap_or_default()),
            marks: Mutex::new(Marks::read(&phone)),
            open: AtomicUsize::default(),
            told: Mutex::default(),
            works: Mutex::default(),
            changed: Notify::new(),
            phone,
        });
        async_runtime::spawn(setup.clone().keep_up());
        Arc::new(Handle(setup))
    }

    async fn keep_up(self: Arc<Self>) {
        let (mut plugged, mut listing, mut ends) = (usb::phones(), adb::listing(), cable::ends());
        let mut look = None;
        loop {
            // What changes from here on is looked at in the next round.
            plugged.mark_unchanged();
            listing.mark_unchanged();
            ends.mark_unchanged();
            let again = self.look();
            if self.open.load(Ordering::Relaxed) > 0 || self.phones.lock().unwrap().any_wanted() {
                look.get_or_insert_with(adb::look);
            } else {
                look = None;
            }
            tokio::select! {
                _ = plugged.changed() => {}
                _ = listing.changed() => {}
                _ = ends.changed() => {}
                () = self.changed.notified() => {}
                () = sleep_until(again.unwrap_or_else(Instant::now)), if again.is_some() => {}
            }
        }
    }

    /// Takes in how things are, sets to work what is due, and tells the screen if it changed. Returns
    /// when something is to change by itself.
    fn look(self: &Arc<Self>) -> Option<Instant> {
        let open = self.open.load(Ordering::Relaxed) > 0;
        let now = Instant::now();
        let listing = adb::listing().borrow().clone();
        let ends = cable::ends().borrow().clone();
        self.tell_links_apart(&ends);
        let mut phones = self.phones.lock().unwrap();
        phones.told(&usb::phones().borrow(), &listing, |id| self.remembered(id), now);
        for phone in phones.iter_mut() {
            // Known once a cable told it, and until the phone is unlinked.
            let end = phone.ready().and_then(|serial| ends.get(serial).copied()).or(phone.peer);
            phone.peer = end.filter(|peer| self.is_linked(peer));
            self.see_to(phone, open);
            self.remember(phone);
        }
        if !open {
            return None;
        }
        let holders = || holders::holders(listing == adb::Listing::Foreign);
        let (shown, again) = phones.shown(&World::new(self.language, &listing, &holders), now);
        let state = State { phones: shown, problem: (!adb::available()).then_some(NO_ADB) };
        let mut told = self.told.lock().unwrap();
        if *told != state {
            self.phone.tell_ui(ID, "cable", json!(state));
            *told = state;
        }
        again
    }

    /// Asks the linked phones on the cables which ones they are, and puts a new link in the place of an
    /// old one to the same phone.
    fn tell_links_apart(self: &Arc<Self>, ends: &HashMap<String, PeerId>) {
        let peers = self.phone.node.peers();
        let mut marks = self.marks.lock().unwrap();
        marks.forget_unlinked(&self.phone, &peers);
        for (serial, peer) in marks.take_unasked(ends, &peers) {
            async_runtime::spawn(self.clone().ask_for_a_mark(serial, peer));
        }
        // Not there yet while Orither starts, which is looked at again once a phone connects.
        let Some(link) = self.phone.app.try_state::<Link>() else { return };
        for (old, new) in marks.replaced(&peers) {
            match link.replace(&old, &new) {
                Ok(()) => marks.forget(&self.phone, &old),
                Err(err) => tracing::warn!("putting a phone's new link in the place of its old one: {err:#}"),
            }
        }
    }

    async fn ask_for_a_mark(self: Arc<Self>, serial: String, peer: PeerId) {
        match same::mark(&serial, &peer).await {
            Ok(Some(mark)) => self.marks.lock().unwrap().learn(&self.phone, &peer, mark),
            Ok(None) => return tracing::info!("the phone on the cable does not say for certain which one it is"),
            Err(err) => {
                tracing::debug!("asking a phone on the cable which one it is: {err:#}");
                sleep(MARK_AGAIN).await;
                self.marks.lock().unwrap().ask_again(&serial);
            }
        }
        self.changed.notify_one();
    }

    /// Asks a phone what it is, and starts or ends the work on it.
    fn see_to(self: &Arc<Self>, phone: &mut Tracked, open: bool) {
        let mut works = self.works.lock().unwrap();
        let Some(serial) = phone.ready().map(str::to_owned) else {
            // It goes on from the start once the phone is back, and finds what is done already.
            if let Some(work) = works.remove(&phone.id) {
                work.abort();
            }
            return;
        };
        if phone.wanted() {
            works.entry(phone.id.clone()).or_insert_with(|| async_runtime::spawn(work::run(self.clone(), phone.id.clone(), serial)));
        } else if open && phone.run == Run::Idle && !phone.reading && (phone.stale || phone.about.is_none()) {
            phone.reading = true;
            // What changes from here on is asked for once more.
            phone.stale = false;
            async_runtime::spawn(self.clone().ask(phone.id.clone(), serial));
        } else if open && phone.is_shown_done() && !phone.reading {
            phone.reading = true;
            async_runtime::spawn(self.clone().ask_for_a_network(phone.id.clone(), serial));
        }
    }

    async fn ask(self: Arc<Self>, id: String, serial: String) {
        let about = About::read(&serial, &self.version()).await;
        let offline = read::offline(&serial).await;
        if let Err(err) = &about {
            tracing::info!("asking a phone on the cable what it is: {err:#}");
            sleep(ASK_AGAIN).await;
        }
        let _ = self.with(&id, |phone| {
            phone.reading = false;
            if let Ok(offline) = offline {
                phone.offline = offline;
            }
            match about {
                Ok(about) => phone.is(about),
                Err(_) => phone.stale = true,
            }
            Ok(())
        });
    }

    /// Looks again, a moment later, whether the phone works without the cable.
    async fn ask_for_a_network(self: Arc<Self>, id: String, serial: String) {
        sleep(NETWORK_AGAIN).await;
        let offline = read::offline(&serial).await;
        let _ = self.with(&id, |phone| {
            phone.reading = false;
            if let Ok(offline) = offline {
                phone.offline = offline;
            }
            Ok(())
        });
    }

    /// Does something to what is known of a phone, and has the screen told.
    fn with<T>(&self, id: &str, act: impl FnOnce(&mut Tracked) -> Result<T>) -> Result<T> {
        let done = act(self.phones.lock().unwrap().get(id).context("that phone is no longer plugged in")?);
        self.changed.notify_one();
        done
    }

    fn remembered(&self, id: &str) -> Kept {
        let mut kept = self.kept.lock().unwrap().get(id).cloned().unwrap_or_default();
        kept.wanted = kept.wanted.filter(|wanted| now().saturating_sub(wanted.since) < GOES_ON_WITHIN);
        kept
    }

    fn remember(&self, phone: &Tracked) {
        let mut kept = self.kept.lock().unwrap();
        if kept.get(&phone.id).unwrap_or(&Kept::default()) == &phone.kept {
            return;
        }
        if phone.kept == Kept::default() {
            kept.remove(&phone.id);
        } else {
            kept.insert(phone.id.clone(), phone.kept.clone());
        }
        preferences::write(&self.phone.app, KEPT, &*kept);
    }

    fn is_linked(&self, peer: &PeerId) -> bool {
        self.phone.node.peers().iter().any(|status| status.peer.id == *peer)
    }

    fn version(&self) -> String {
        self.phone.app.package_info().version.to_string()
    }

    async fn command(self: &Arc<Self>, method: &str, body: &Value) -> Option<Result<Value>> {
        let id = body["id"].as_str().unwrap_or_default();
        let nothing = |done: Result<()>| done.map(|()| Value::Null);
        Some(match method {
            "open" => {
                if self.open.fetch_add(1, Ordering::Relaxed) == 0 {
                    self.phones.lock().unwrap().looked_at(Instant::now());
                }
                self.look();
                self.changed.notify_one();
                Ok(json!(*self.told.lock().unwrap()))
            }
            "close" => {
                // One close for each open, but a screen that was loaded anew forgot its own.
                if self.open.load(Ordering::Relaxed) > 0 {
                    self.open.fetch_sub(1, Ordering::Relaxed);
                }
                self.changed.notify_one();
                Ok(Value::Null)
            }
            "words" => nothing(asked(body, "language").and_then(|language| {
                self.with(id, |phone| {
                    phone.kept.language = Some(language);
                    Ok(())
                })
            })),
            "ask-again" => nothing(adb::run(&["reconnect", "offline"]).await.map(drop)),
            "driver" => nothing(self.with(id, |phone| {
                self.phone.app.opener().open_url(DRIVERS, None::<&str>)?;
                phone.searching = Some(Instant::now());
                Ok(())
            })),
            "stop-program" => nothing(match asked(body, "pid") {
                Ok(pid) => adb::stop(pid).await,
                Err(err) => Err(err),
            }),
            "restart-adb" => nothing(adb::restart().await),
            "start" => nothing(asked::<Vec<Part>>(body, "skip").and_then(|skip| {
                self.with(id, |phone| {
                    ensure!(phone.ready().is_some() && phone.about.is_some(), "The phone is not ready yet.");
                    if !phone.wanted() {
                        phone.start(&skip, now());
                    }
                    Ok(())
                })
            })),
            // Has the phone ask once more, or goes on after a stop.
            "again" => nothing(self.with(id, |phone| {
                if phone.wanted() {
                    phone.said = Some(Said::Again);
                } else {
                    phone.go_on(Wanted { since: now(), ..phone.asked.clone() });
                }
                Ok(())
            })),
            "skip" => nothing(self.with(id, |phone| {
                phone.said = Some(Said::Skip);
                Ok(())
            })),
            // What is on stays on.
            "cancel" | "forget" => nothing(self.with(id, |phone| {
                phone.end(Run::Idle);
                if let Some(work) = self.works.lock().unwrap().remove(id) {
                    work.abort();
                }
                Ok(())
            })),
            "phone-app" => match asked(body, "peer") {
                Ok(peer) => self.updates.phone_app(&peer).await,
                Err(err) => Err(err),
            },
            "gone" => match asked(body, "peer") {
                Ok(peer) => Ok(json!(is_gone(&self.phone, &peer).await)),
                Err(err) => Err(err),
            },
            "replaced" => Ok(json!(crate::link::replaced(&self.phone.app))),
            "update" => nothing(asked(body, "peer").map(|peer| self.updates.start(peer))),
            _ => return None,
        })
    }
}

/// Where Windows offers the drivers it found (learn.microsoft.com, "Launch Windows Settings").
const DRIVERS: &str = "ms-settings:windowsupdate-optionalupdates";
const NO_ADB: Problem = Problem { title: "Orither’s tool for cables is missing", detail: adb::MISSING };

/// What a call says under `name`.
fn asked<T: DeserializeOwned>(body: &Value, name: &str) -> Result<T> {
    serde_json::from_value(body[name].clone()).with_context(|| format!("the call lacks a valid {name}"))
}

/// Seconds since 1970.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |passed| passed.as_secs())
}

/// The `Feature` is implemented on a handle, because a setup outlives the call that starts it.
struct Handle(Arc<Setup>);

#[async_trait]
impl Feature for Handle {
    fn id(&self) -> &'static str {
        ID
    }

    fn connected(&self, session: &Session) {
        self.0.changed.notify_one();
        async_runtime::spawn(self.0.updates.clone().look_at(session.clone()));
    }

    fn disconnected(&self, _peer: &PeerId) {
        self.0.changed.notify_one();
    }

    fn access_changed(&self, peer: &PeerId) {
        self.0.phones.lock().unwrap().iter_mut().filter(|phone| phone.peer == Some(*peer)).for_each(|phone| phone.stale = true);
        self.0.changed.notify_one();
    }

    /// Another computer is about to update this phone's app, which would end what it does here.
    async fn answer(&self, peer: &PeerId, method: &str, _body: &Value) -> Option<Result<Value>> {
        if method != "in-use" {
            return None;
        }
        Some(match self.0.phone.session_of(peer) {
            Ok(session) => Ok(json!(self.0.updates.uses(&session).await)),
            Err(err) => Err(err),
        })
    }

    /// A setup at work: an update would end the app it talks to, and close what the phone asks.
    fn in_use(&self, peer: &PeerId) -> bool {
        self.0.phones.lock().unwrap().iter().any(|phone| phone.peer == Some(*peer) && phone.is_at_work())
    }

    fn replaced(&self, old: &PeerId, new: &Peer) {
        for name in [unasked::TOLD, unasked::TRIED] {
            preferences::hand_over_file(&self.0.phone.app, name, old, &new.id);
        }
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        self.0.command(method, body).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_phone_by_its_id() {
        let id = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        assert_eq!(asked::<PeerId>(&json!({ "peer": id }), "peer").unwrap().to_string(), id);
        assert!(asked::<PeerId>(&json!({}), "peer").is_err());
        assert!(asked::<PeerId>(&json!({ "peer": "nobody" }), "peer").is_err());
    }

    #[test]
    fn the_ticks_come_by_the_rows_ids() {
        assert_eq!(asked::<Vec<Part>>(&json!({ "skip": ["control", "sound"] }), "skip").unwrap(), [Part::Control, Part::Sound]);
        assert!(asked::<Vec<Part>>(&json!({ "skip": ["everything"] }), "skip").is_err());
    }
}
