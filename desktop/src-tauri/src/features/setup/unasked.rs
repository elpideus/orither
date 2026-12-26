//! Updates a phone's older app with nobody pressing Update, when the phone connects.
//!
//! It does so unless the person turned automatic updates off, and only on ways where the phone
//! asks nothing (its running helper, or its cable), where it costs nothing (its cable, the same
//! network, or straight over the internet when the phone says its network is free), and while
//! nothing of the phone is in use, here or at another computer. One that failed is left alone for a day or until the next cable.
//! Where it cannot, a notification says so and what to do. An app newer than this computer's
//! stays, and the notification is about the computer.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use orither_link::{PeerId, Route, Session};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::Manager;
use tokio::time::{Instant, sleep};

use super::update::{Later, Updates, Way, is_free_elsewhere};
use crate::{
    features::{
        helper,
        notifications::{self, OwnNote},
        updates,
    },
    link::Link,
    preferences,
};

/// How long after a phone connects its app is looked at, once the link settled.
const LOOK_AFTER: Duration = Duration::from_secs(3);
/// How long a phone that connected may take to find its quickest way and to have its helper back.
const READY_WITHIN: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_secs(2);
/// How often to look for a way later, as the phone may have come home meanwhile.
const LOOK_LATER: Duration = Duration::from_secs(5 * 60);
/// How often to look whether what is in use has ended.
const QUIET_AGAIN: Duration = Duration::from_secs(10);
/// How long the traffic is watched to see whether a file, a call or a picture is on its way.
const WATCHED: Duration = Duration::from_secs(2);
/// How long an update that is on the phone but for its last byte waits for what is in use.
const QUIET_WITHIN: Duration = Duration::from_secs(10 * 60);
/// The phones told their app needs updating, each with the version here it was told of.
pub(super) const TOLD: &str = "phone-updates-told";
/// The updates that did not work yet, by phone.
pub(super) const TRIED: &str = "phone-updates-tried";
/// How often an update may be cut short, as by a phone that leaves, before that counts as failing.
const TRIES: u32 = 3;
const DAY: u64 = 24 * 60 * 60;

/// Why a phone still has an older app.
#[derive(Clone, Copy)]
enum Why<'a> {
    /// It is not for this computer to update it unasked.
    NotTried,
    /// Something of the phone has been in use for long.
    Waits,
    Failed(&'a str),
}

/// Whether now is the time to update a phone unasked.
#[derive(Debug, PartialEq)]
enum Moment {
    Now,
    /// Something of the phone is in use, here or at another computer.
    InUse,
    /// There is no way that asks nothing, costs nothing and is quick enough.
    NoWay,
}

/// What came of the updates of a phone that did not work.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Tried {
    /// The version it was to get.
    version: String,
    /// When the last one began, in seconds since 1970.
    at: u64,
    times: u32,
    /// Whether its cable was in.
    cable: bool,
}

impl Tried {
    /// Whether this no longer keeps `version` from being tried.
    fn is_over(&self, version: &str, now: u64, cable: bool) -> bool {
        self.version != version || now.saturating_sub(self.at) >= DAY || (cable && !self.cable)
    }

    /// This with one more try, or `None` when there were enough.
    fn again(&self, version: &str, now: u64, cable: bool) -> Option<Self> {
        let times = if self.is_over(version, now, cable) { 0 } else { self.times };
        (times < TRIES).then(|| Self { version: version.to_owned(), at: now, times: times + 1, cable })
    }
}

/// Whether an update may take this way without anybody's word.
/// A relay costs nothing, but it is slow: an update fills it for twenty minutes and more.
fn is_free(route: Route, metered: bool) -> bool {
    match route {
        Route::Cable | Route::Local => true,
        Route::Internet => !metered,
        Route::Relay | Route::Nearby => false,
    }
}

impl Updates {
    /// Looks at the app of a phone that connected, for as long as this link to it lasts and there
    /// is something to do about it.
    pub async fn look_at(self: Arc<Self>, session: Session) {
        let peer = session.peer();
        sleep(LOOK_AFTER).await;
        let mut looked = None;
        let mut told = false;
        let mut waits = false;
        while session.is_alive() {
            let Ok(about) = session.call("system", "about", json!({})).await else { return };
            let app = self.compared(&peer, &about);
            let since = *looked.get_or_insert_with(|| {
                self.tell_about(&peer, "phone-app", app.clone());
                Instant::now()
            });
            if app["outdated"] != true {
                self.updated(&peer);
                if app["newer"] == true {
                    self.tell_newer(&peer, &app);
                }
                return;
            }
            // The one from before the phone left may still be ending.
            if app["updating"] == true {
                sleep(LOOK_AGAIN).await;
                continue;
            }
            if !updates::automatic(&self.phone.app) || self.next_try(&peer, &session).is_none() {
                return self.tell_outdated(&peer, &app, Why::NotTried);
            }
            let wait = match self.moment(&session, &about).await {
                Moment::Now => return self.try_it(peer, &session, &app).await,
                Moment::InUse => {
                    if !std::mem::replace(&mut waits, true) {
                        tracing::info!("the app on {} gets its update once nothing of the phone is in use", peer.fmt_short());
                    }
                    // What never ends would keep the update away without a word.
                    if since.elapsed() >= QUIET_WITHIN && !std::mem::replace(&mut told, true) {
                        self.tell_outdated(&peer, &app, Why::Waits);
                    }
                    QUIET_AGAIN
                }
                Moment::NoWay if since.elapsed() < READY_WITHIN => LOOK_AGAIN,
                Moment::NoWay => {
                    if !std::mem::replace(&mut told, true) {
                        self.tell_outdated(&peer, &app, Why::NotTried);
                    }
                    LOOK_LATER
                }
            };
            sleep(wait).await;
        }
    }

    async fn try_it(&self, peer: PeerId, session: &Session, app: &Value) {
        let Some(tried) = self.next_try(&peer, session) else { return };
        let enough = tried.times == TRIES;
        self.remember_try(&peer, Some(tried.clone()));
        match self.run_update(peer, Way::Unasked).await {
            // The person pressed Update meanwhile.
            None => {}
            Some(Ok(())) => self.tell_updated(&peer),
            // The next link to it tries again.
            Some(Err(err)) if err.is::<Later>() && !enough => {}
            Some(Err(err)) => {
                self.remember_try(&peer, Some(Tried { times: TRIES, ..tried }));
                self.tell_outdated(&peer, app, Why::Failed(&format!("{err:#}")));
            }
        }
    }

    async fn moment(&self, session: &Session, about: &Value) -> Moment {
        if !is_free(session.route(), about["app"]["metered"] != false) {
            return Moment::NoWay;
        }
        let itself = helper::runs(session).await.unwrap_or(false);
        if !itself && !matches!(helper::on_usb(session).await, Ok(Some(_))) {
            return Moment::NoWay;
        }
        if self.is_quiet(session).await { Moment::Now } else { Moment::InUse }
    }

    /// Whether something of the phone is in use here: a call or a screen, or a file, the microphone
    /// or the camera, which show as traffic.
    pub(super) async fn uses(&self, session: &Session) -> bool {
        self.phone.app.try_state::<Link>().is_some_and(|link| link.in_use(&session.peer())) || session.is_busy(WATCHED).await
    }

    async fn is_quiet(&self, session: &Session) -> bool {
        !self.uses(session).await && is_free_elsewhere(session).await
    }

    /// Waits until nothing of the phone is in use. False if that took too long, or it left.
    pub(super) async fn gets_quiet(&self, session: &Session) -> bool {
        let deadline = Instant::now() + QUIET_WITHIN;
        while session.is_alive() && Instant::now() < deadline {
            if self.is_quiet(session).await {
                return true;
            }
            sleep(LOOK_AGAIN).await;
        }
        false
    }

    /// The next try to count, unless this phone has had enough of them for now.
    fn next_try(&self, peer: &PeerId, session: &Session) -> Option<Tried> {
        let tried: HashMap<String, Tried> = preferences::read(&self.phone.app, TRIED).unwrap_or_default();
        tried.get(&peer.to_string()).cloned().unwrap_or_default().again(&self.version(), now(), session.on_cable())
    }

    fn remember_try(&self, peer: &PeerId, last: Option<Tried>) {
        let mut tried: HashMap<String, Tried> = preferences::read(&self.phone.app, TRIED).unwrap_or_default();
        let changed = match last {
            Some(last) => tried.insert(peer.to_string(), last).is_none_or(|_| true),
            None => tried.remove(&peer.to_string()).is_some(),
        };
        if changed {
            preferences::write(&self.phone.app, TRIED, &tried);
        }
    }

    /// The phone's app is up to date: what was said and tried is over.
    pub(super) fn updated(&self, peer: &PeerId) {
        self.notes.close(update_key(peer));
        self.remember_try(peer, None);
    }

    /// Says that a phone's app is older: whenever an update failed, or else once for each version here.
    fn tell_outdated(&self, peer: &PeerId, app: &Value, why: Why) {
        let ours = self.version();
        if !self.tell_first(&peer.to_string(), &ours) && !matches!(why, Why::Failed(_)) {
            return;
        }
        let (title, text) = update_words(self.name(peer).as_deref(), app["installed"].as_str().unwrap_or_default(), &ours, why);
        self.notes.show(self.note(update_key(peer), &page_of(peer), title, text));
    }

    fn tell_newer(&self, peer: &PeerId, app: &Value) {
        let Some(theirs) = app["installed"].as_str() else { return };
        if self.tell_first(&format!("{peer}/newer"), theirs) {
            let (title, text) = newer_words(self.name(peer).as_deref(), theirs, &self.version());
            self.notes.show_quietly(self.note(update_key(peer), "settings/updates", title, text));
        }
    }

    fn tell_updated(&self, peer: &PeerId) {
        let title = format!("Orither on {} was updated.", self.name(peer).as_deref().unwrap_or("your phone"));
        self.notes.show_quietly(self.note(format!("phone-updated/{peer}"), &page_of(peer), title, String::new()));
    }

    /// Whether `version` was not told of under `key` yet, which it then was.
    fn tell_first(&self, key: &str, version: &str) -> bool {
        let mut told: HashMap<String, String> = preferences::read(&self.phone.app, TOLD).unwrap_or_default();
        if told.get(key).is_some_and(|told| told == version) {
            return false;
        }
        told.insert(key.to_owned(), version.to_owned());
        preferences::write(&self.phone.app, TOLD, &told);
        true
    }

    fn name(&self, peer: &PeerId) -> Option<String> {
        self.phone.peers().into_iter().find(|status| status.peer.id == *peer).map(|status| status.peer.device.name)
    }

    fn note(&self, key: String, page: &str, title: String, text: String) -> OwnNote {
        let icon = notifications::orither_icon(&self.phone.app);
        OwnNote { key, app: notifications::opens(page), label: "Orither".into(), title, text, icon, conversation: None }
    }
}

/// The key of the notification that one of the two needs updating.
fn update_key(peer: &PeerId) -> String {
    format!("phone-update/{peer}")
}

/// The phone's own page in Orither's window, with Update on it.
fn page_of(peer: &PeerId) -> String {
    format!("settings/phones/{peer}")
}

/// What the notification about an older app says: the phone, the version it has where it says,
/// and this computer's, or why this computer could not update it by itself.
fn update_words(name: Option<&str>, installed: &str, ours: &str, why: Why) -> (String, String) {
    let title = format!("Update Orither on {}", name.unwrap_or("your phone"));
    let text = match why {
        Why::Failed(problem) => problem.to_owned(),
        Why::Waits => format!("It has {installed}, this computer {ours}. It updates by itself once no call, screen or file of the phone is in use here. Click to update it now."),
        Why::NotTried => format!("It has {installed}, this computer {ours}. Click to update it from Settings, with no cable."),
    };
    (title, text)
}

/// What the notification about a phone's newer app says.
fn newer_words(name: Option<&str>, theirs: &str, ours: &str) -> (String, String) {
    let text = format!("Orither on {} is newer: it has {theirs}, this computer {ours}. Click to look for the update.", name.unwrap_or("your phone"));
    ("Update Orither on this computer".into(), text)
}

/// Seconds since 1970.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |passed| passed.as_secs())
}

#[cfg(test)]
mod tests {
    use super::super::update::NO_WAY;
    use super::*;

    #[test]
    fn the_update_notification_names_the_phone_and_both_versions() {
        let (title, text) = update_words(Some("POCO F7"), "0.7.0", "0.7.1", Why::NotTried);
        assert_eq!(title, "Update Orither on POCO F7");
        assert_eq!(text, "It has 0.7.0, this computer 0.7.1. Click to update it from Settings, with no cable.");
        // What kept this computer from doing it by itself is what the person has to know.
        assert_eq!(update_words(None, "0.7.0", "0.7.1", Why::Failed(NO_WAY)), ("Update Orither on your phone".into(), NO_WAY.into()));
    }

    #[test]
    fn an_update_that_waits_for_long_says_what_for() {
        let (title, text) = update_words(Some("POCO F7"), "0.7.0", "0.7.1", Why::Waits);
        assert_eq!(title, "Update Orither on POCO F7");
        assert!(text.contains("0.7.0") && text.contains("0.7.1") && text.contains("once no call"));
    }

    #[test]
    fn a_newer_phone_is_about_the_computer() {
        let (title, text) = newer_words(Some("POCO F7"), "0.7.1", "0.7.0");
        assert_eq!(title, "Update Orither on this computer");
        assert!(text.contains("POCO F7") && text.contains("0.7.1"));
    }

    #[test]
    fn an_update_goes_over_the_internet_only_from_a_network_known_to_be_free() {
        assert!(is_free(Route::Cable, true) && is_free(Route::Local, true));
        assert!(is_free(Route::Internet, false) && !is_free(Route::Internet, true));
        assert!(!is_free(Route::Relay, false) && !is_free(Route::Nearby, false));
    }

    #[test]
    fn a_failed_update_waits_a_day_or_for_the_cable() {
        let failed = Tried { version: "0.7.0".into(), at: 1_000_000, times: TRIES, cable: false };
        assert!(failed.again("0.7.0", 1_000_060, false).is_none());
        assert_eq!(failed.again("0.7.0", 1_000_060, true).unwrap().times, 1);
        assert_eq!(failed.again("0.7.0", 1_000_000 + DAY, false).unwrap().times, 1);
        assert_eq!(failed.again("0.7.1", 1_000_060, false).unwrap().times, 1);
        // One that failed on its cable is no reason to try on every one after it.
        assert!(Tried { cable: true, ..failed }.again("0.7.0", 1_000_060, true).is_none());
    }

    #[test]
    fn a_phone_that_leaves_in_the_middle_gets_three_tries() {
        let mut tried = Tried::default();
        for times in 1..=TRIES {
            tried = tried.again("0.7.0", 1_000_000, true).unwrap();
            assert_eq!(tried.times, times);
        }
        assert!(tried.again("0.7.0", 1_000_000, true).is_none());
    }
}
