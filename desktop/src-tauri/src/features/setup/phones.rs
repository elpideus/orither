//! What is known of each phone on a cable, and what the screen shows of it. Nothing here asks a
//! phone or the system: it is told what USB, adb and the work say, and what time it is.

use std::time::Duration;

use orither_link::PeerId;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::time::Instant;

use super::{
    grants::{self, App, Left, Part, Progress, Row},
    holders::Holder,
    install::Stop,
    read::About,
    steps::{self, Language, Step},
};
use crate::{
    adb::{self, Listed, Listing},
    usb::{Brand, Plugged},
};

/// Turning USB debugging on takes a phone off USB for a moment. Only after this it counts as unplugged.
const GONE_AFTER: Duration = Duration::from_secs(3);
/// How long adb may take to find a phone that USB shows.
const FOUND_WITHIN: Duration = Duration::from_secs(4);
/// The same while adb's server still starts.
const STARTS_WITHIN: Duration = Duration::from_secs(12);
/// How long the person may take to find the phone's question before it gets help.
const LONG_AFTER: Duration = Duration::from_secs(20);
/// How often to look whether a program that holds a phone has let go of it.
const LOOK_AGAIN: Duration = Duration::from_secs(2);
/// How long Windows may look for a driver.
const SEARCH_WITHIN: Duration = Duration::from_secs(300);

/// What the screen shows.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct State {
    pub phones: Vec<Shown>,
    pub problem: Option<Problem>,
}

/// Something wrong with this computer.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Problem {
    pub title: &'static str,
    pub detail: &'static str,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Shown {
    pub id: String,
    pub name: String,
    pub brand: Brand,
    pub peer: Option<PeerId>,
    #[serde(flatten)]
    pub at: At,
}

/// Where a phone is on its way.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "at", rename_all = "lowercase")]
pub enum At {
    Steps { steps: Vec<Step>, words: Words },
    Driver { detail: &'static str, searching: bool, page: Option<&'static str> },
    Held { holders: Vec<Holder> },
    Connecting,
    Allow { step: Box<Step>, long: bool },
    Unready { detail: &'static str },
    Ready { rows: Vec<Row>, app: Option<String> },
    Working { rows: Vec<Row>, waits: Option<Box<Waits>> },
    Paused { rows: Vec<Row> },
    Stopped { rows: Vec<Row>, stop: Box<Stop> },
    Done { rows: Vec<Row>, left: Vec<Left>, quicker: Option<&'static str>, offline: Option<&'static str> },
}

/// The language of the menus in the steps, and the others there are.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Words {
    pub language: &'static str,
    pub others: Vec<Named>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Named {
    pub id: &'static str,
    pub name: &'static str,
}

/// Something that waits for the person at the phone.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Waits {
    pub id: &'static str,
    pub step: Step,
    pub seconds: Option<u32>,
    /// The words of the button that leaves this out, where setup can do without.
    pub skip: Option<&'static str>,
    /// The words of the button that has the phone ask once more.
    pub again: Option<&'static str>,
}

/// What the person answered on the computer to something in [`Waits`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Skip,
    Again,
}

/// What is remembered of a phone from one start of Orither to the next.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Kept {
    /// The language of its menus, where the person chose one.
    pub language: Option<Language>,
    /// A setup that was started and has not ended.
    pub wanted: Option<Wanted>,
}

/// What the person asked for with "Set up my phone".
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    pub skip: Vec<Part>,
    /// What goes off on the phone, decided before anything was turned on.
    pub off: Vec<String>,
    /// When, in seconds since 1970.
    pub since: u64,
}

/// Where the work on a phone is, beyond [`Kept::wanted`].
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Run {
    #[default]
    Idle,
    Working,
    Stopped(Stop),
    Done(Vec<Left>),
}

/// Everything known of one phone.
pub struct Tracked {
    pub id: String,
    plugged: Plugged,
    /// Since when USB no longer shows it.
    gone: Option<Instant>,
    adb: Option<adb::State>,
    /// Since when adb no longer reaches it, after it did.
    lost: Option<Instant>,
    /// Since when it is as USB and adb say.
    since: Instant,
    /// What adb calls it.
    serial: Option<String>,
    pub kept: Kept,
    pub run: Run,
    /// What was asked for last, for going on after a stop.
    pub asked: Wanted,
    pub rows: Vec<Row>,
    pub waits: Option<Box<Waits>>,
    pub said: Option<Said>,
    /// What the phone said of itself, once it let this computer ask.
    pub about: Option<About>,
    /// Whether that is to be asked again.
    pub stale: bool,
    /// Whether it is being asked now.
    pub reading: bool,
    /// The linked phone it is.
    pub peer: Option<PeerId>,
    /// What it takes before the cable can go, if only the cable reaches it now.
    pub offline: Option<&'static str>,
    /// Since when Windows looks for a driver.
    pub searching: Option<Instant>,
    /// What was shown last, which stays while the phone comes back.
    last: Option<At>,
}

impl Tracked {
    fn new(id: String, plugged: Plugged, kept: Kept, now: Instant) -> Self {
        let run = if kept.wanted.is_some() { Run::Working } else { Run::Idle };
        let asked = kept.wanted.clone().unwrap_or_default();
        Self {
            id, plugged, kept, run, asked, gone: None, adb: None, lost: None, since: now, serial: None, rows: Vec::new(), waits: None, said: None,
            about: None, stale: false, reading: false, peer: None, offline: None, searching: None, last: None,
        }
    }

    /// Takes in what the phone said of itself. Without Orither on it, it is no linked phone any more.
    pub fn is(&mut self, about: About) {
        if about.app == App::Missing {
            self.peer = None;
        }
        self.about = Some(about);
    }

    pub fn brand(&self) -> Brand {
        self.about.as_ref().and_then(|about| about.brand).unwrap_or(self.plugged.brand)
    }

    /// What adb calls it, once the person let this computer in and while it is there.
    pub fn ready(&self) -> Option<&str> {
        self.serial.as_deref().filter(|_| self.adb == Some(adb::State::Ready))
    }

    pub fn wanted(&self) -> bool {
        self.run == Run::Working
    }

    /// Whether the work on it goes on now. Without its cable it waits, for as long as that takes.
    pub fn is_at_work(&self) -> bool {
        self.wanted() && self.ready().is_some()
    }

    /// Whether the screen says that it is ready, and with that whether the cable may go.
    pub fn is_shown_done(&self) -> bool {
        matches!(self.last, Some(At::Done { .. }))
    }

    /// What the list says before the button, with `skip` unticked.
    pub fn before(&self, skip: &[Part]) -> Vec<Row> {
        self.about.as_ref().map_or_else(Vec::new, |about| grants::rows(&about.before(self.peer.is_some(), skip)))
    }

    /// The same once the button is pressed or is not needed. What is on needs no words then, and what the
    /// phone asks meanwhile needs the room.
    pub fn at_work(&self, skip: &[Part]) -> Vec<Row> {
        let mut rows = self.before(skip);
        rows.iter_mut().filter(|row| row.state == Progress::On).for_each(|row| row.note = None);
        rows
    }

    /// Takes the button's word. Only rows that could be unticked count as unticked.
    pub fn start(&mut self, skip: &[Part], since: u64) {
        let rows = self.at_work(skip);
        let skip: Vec<Part> = rows.iter().filter(|row| row.state == Progress::Skipped).map(|row| row.id).collect();
        let access = self.about.as_ref().and_then(|about| about.access.as_ref());
        let off = grants::to_turn_off(access, &skip).into_iter().map(str::to_owned).collect();
        self.rows = rows;
        self.go_on(Wanted { skip, off, since });
    }

    /// Sets it to work on `wanted`.
    pub fn go_on(&mut self, wanted: Wanted) {
        self.asked = wanted.clone();
        self.kept.wanted = Some(wanted);
        self.waits = None;
        self.run = Run::Working;
    }

    /// Ends the work, or what is shown of it. Nothing starts again by itself after this.
    pub fn end(&mut self, run: Run) {
        self.kept.wanted = None;
        self.waits = None;
        self.stale = true;
        self.run = run;
    }

    fn name(&self) -> String {
        let said = self.about.as_ref().and_then(|about| about.name.clone());
        said.unwrap_or_else(|| if self.plugged.name == "phone" { "your phone".into() } else { self.plugged.name.clone() })
    }

    /// The language of the words on the phone: its own once it says it, else the one chosen, else this computer's.
    pub fn language(&self, computers: Language) -> Language {
        self.about.as_ref().and_then(|about| about.language).or(self.kept.language).unwrap_or(computers)
    }

    /// Takes what USB and adb say of it now.
    fn told(&mut self, plugged: Option<Plugged>, listed: Option<&Listed>, now: Instant) {
        let before = (self.gone.is_some(), self.plugged.debugging, self.plugged.driver, self.adb);
        match plugged {
            Some(plugged) => {
                self.plugged = plugged;
                self.gone = None;
            }
            None => _ = self.gone.get_or_insert(now),
        }
        // adb may take a moment longer to see that a phone is gone.
        let listed = listed.filter(|_| self.gone.is_none());
        let reached = self.adb == Some(adb::State::Ready);
        self.adb = listed.map(|listed| listed.state);
        if self.adb == Some(adb::State::Ready) {
            self.lost = None;
        } else if reached {
            self.lost = Some(now);
        }
        self.serial = listed.map(|listed| listed.serial.clone()).or(self.serial.take());
        if (self.gone.is_some(), self.plugged.debugging, self.plugged.driver, self.adb) != before {
            self.since = now;
        }
        if self.plugged.driver {
            self.searching = None;
        }
        if self.adb != Some(adb::State::Ready) {
            // It may come back with another app, or another answer.
            self.stale = true;
            self.waits = None;
            if matches!(self.run, Run::Done(_)) {
                self.run = Run::Idle;
            }
        }
    }

    fn at(&self, world: &World, now: Instant) -> (At, Option<Instant>) {
        if let Some(gone) = self.gone {
            let waits = gone + GONE_AFTER;
            return match &self.last {
                Some(last) if now < waits => (last.clone(), Some(waits)),
                _ => (At::Paused { rows: self.rows.clone() }, None),
            };
        }
        let within = |time: Duration, soon: At, later: At| {
            let ends = self.since + time;
            if now < ends { (soon, Some(ends)) } else { (later, None) }
        };
        // adb may also be the first to notice that the cable is out, and USB says so a moment later.
        if let (Some(lost), Some(last), true) = (self.lost, &self.last, self.plugged.debugging) {
            let ends = lost + GONE_AFTER;
            if now < ends && matches!(self.adb, None | Some(adb::State::Offline)) {
                return (last.clone(), Some(ends));
            }
        }
        match self.adb {
            Some(adb::State::Ready) => (self.allowed(), None),
            _ if !self.plugged.debugging => (self.steps(world.language), None),
            _ if !self.plugged.driver => self.driver(now),
            Some(adb::State::Unauthorized) => {
                let step = Box::new(steps::allow(self.language(world.language)));
                within(LONG_AFTER, At::Allow { step: step.clone(), long: false }, At::Allow { step, long: true })
            }
            Some(adb::State::Barred) => (At::Unready { detail: BARRED }, None),
            Some(adb::State::Offline) => within(FOUND_WITHIN, At::Connecting, At::Unready { detail: OFFLINE }),
            None if now < self.since + world.found_within => (At::Connecting, Some(self.since + world.found_within)),
            None => (At::Held { holders: (world.holders)() }, Some(now + LOOK_AGAIN)),
        }
    }

    fn steps(&self, computers: Language) -> At {
        let (steps, language) = steps::to_debugging(self.brand(), self.language(computers));
        let others = steps::languages(self.brand()).filter(|other| *other != language);
        let words = Words { language: language.id(), others: others.map(|other| Named { id: other.id(), name: other.name() }).collect() };
        At::Steps { steps, words }
    }

    fn driver(&self, now: Instant) -> (At, Option<Instant>) {
        let ends = self.searching.map(|since| since + SEARCH_WITHIN).filter(|ends| now < *ends);
        let detail = if ends.is_some() {
            "Windows opens its updates. Look for this phone’s maker there, usually under “Optional updates”, and install what it finds."
        } else {
            "Windows lacks the small program it needs to talk to this phone. It can look for one by itself."
        };
        (At::Driver { detail, searching: ends.is_some(), page: steps::driver_page(self.brand()) }, ends)
    }

    fn allowed(&self) -> At {
        let rows = self.rows.clone();
        match &self.run {
            // Orither has started again, and asks the phone before it goes on.
            Run::Working if rows.is_empty() => At::Connecting,
            Run::Working => At::Working { rows, waits: self.waits.clone() },
            Run::Stopped(stop) => At::Stopped { rows, stop: Box::new(stop.clone()) },
            Run::Done(left) => {
                // The restart is not among what the shell turns on.
                let refused = self.brand() == Brand::Xiaomi && left.iter().any(|one| one.id != "restarts");
                At::Done { rows, left: left.clone(), quicker: refused.then_some(XIAOMI_LETS), offline: self.offline }
            }
            Run::Idle => {
                let Some(about) = &self.about else { return At::Connecting };
                let rows = self.before(&[]);
                if rows.iter().all(|row| matches!(row.state, Progress::On | Progress::TurnedOff)) {
                    return At::Done { rows: self.at_work(&[]), left: Vec::new(), quicker: None, offline: self.offline };
                }
                At::Ready { rows, app: about.version.clone() }
            }
        }
    }
}

const XIAOMI_LETS: &str = "Turn on “USB debugging (Security settings)” in Developer options and restart the phone. Then go through the setup again, \
and Orither turns these on by itself. The phone may ask for a Mi account and a SIM card. Without them, use the buttons above.";
const BARRED: &str = "This computer does not let its programs use the phone yet. Install the package “android-udev” (Arch, Fedora) or \
“android-sdk-platform-tools-common” (Debian, Ubuntu), then plug the phone in again.";
const OFFLINE: &str = "The phone is plugged in, but does not answer. Unplug it and plug it in again.";

/// What a phone's place depends on besides itself.
pub struct World<'a> {
    /// The computer's language.
    pub language: Language,
    found_within: Duration,
    /// Who else may have a phone that adb cannot find. Asked only if there is one.
    pub holders: &'a dyn Fn() -> Vec<Holder>,
}

impl<'a> World<'a> {
    pub fn new(language: Language, listing: &Listing, holders: &'a dyn Fn() -> Vec<Holder>) -> Self {
        let found_within = match listing {
            Listing::Unknown => STARTS_WITHIN,
            Listing::Listed(_) => FOUND_WITHIN,
            Listing::Foreign => Duration::ZERO,
        };
        Self { language, found_within, holders }
    }
}

/// The phones that were plugged in since Orither started, the last one first.
#[derive(Default)]
pub struct Phones(Vec<Tracked>);

impl Phones {
    pub fn get(&mut self, id: &str) -> Option<&mut Tracked> {
        self.0.iter_mut().find(|phone| phone.id == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Tracked> {
        self.0.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Tracked> {
        self.0.iter_mut()
    }

    /// Whether some setup is on its way, or waits for its phone.
    pub fn any_wanted(&self) -> bool {
        self.0.iter().any(Tracked::wanted)
    }

    /// Somebody looks from now on: what takes a while is counted from here.
    pub fn looked_at(&mut self, now: Instant) {
        for phone in &mut self.0 {
            phone.since = now;
            phone.stale = true;
        }
    }

    /// Takes what USB and adb say now. `kept` gives what was remembered of a phone seen for the first time.
    pub fn told(&mut self, plugged: &[Plugged], listing: &Listing, kept: impl Fn(&str) -> Kept, now: Instant) {
        for phone in plugged {
            let id = id(phone);
            if self.get(&id).is_none() {
                let kept = kept(&id);
                self.0.insert(0, Tracked::new(id, phone.clone(), kept, now));
            }
        }
        let listed: &[Listed] = if let Listing::Listed(listed) = listing { listed } else { &[] };
        for phone in &mut self.0 {
            let now_plugged = plugged.iter().find(|plugged| id(plugged) == phone.id);
            let listed = now_plugged.and_then(|plugged| listed.iter().find(|listed| same(plugged, listed)));
            phone.told(now_plugged.cloned(), listed, now);
        }
    }

    /// What the screen shows, and when that changes by itself.
    pub fn shown(&mut self, world: &World, now: Instant) -> (Vec<Shown>, Option<Instant>) {
        let mut again: Option<Instant> = None;
        let mut shown = Vec::new();
        for phone in &mut self.0 {
            // One that left without a setup to go on with is only remembered.
            if phone.gone.is_some_and(|gone| now >= gone + GONE_AFTER) && !phone.wanted() {
                phone.last = None;
                continue;
            }
            let (at, until) = phone.at(world, now);
            phone.last = Some(at.clone());
            again = again.into_iter().chain(until).min();
            shown.push((phone.gone.is_some(), Shown { id: phone.id.clone(), name: phone.name(), brand: phone.brand(), peer: phone.peer, at }));
        }
        // One that is there comes before one that is waited for.
        shown.sort_by_key(|(gone, _)| *gone);
        (shown.into_iter().map(|(_, shown)| shown).collect(), again)
    }
}

/// Whether adb's phone is the one USB shows: it names the same port on Linux, and the same number elsewhere.
fn same(plugged: &Plugged, listed: &Listed) -> bool {
    match &listed.port {
        Some(port) => *port == plugged.port,
        None => plugged.serial.as_ref().is_some_and(|serial| serial.eq_ignore_ascii_case(&listed.serial)),
    }
}

/// What the screen and the preferences know a phone by. The phone's own number stays out of both.
fn id(plugged: &Plugged) -> String {
    let own = plugged.serial.as_ref().map_or_else(|| format!("port {}", plugged.port), |serial| serial.to_lowercase());
    let hash = Sha256::digest(own.as_bytes());
    format!("usb-{}", hash.iter().take(4).map(|byte| format!("{byte:02x}")).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::setup::grants::App;

    fn plugged(debugging: bool) -> Plugged {
        Plugged { port: "1-9".into(), serial: Some("8f1c2d3e".into()), brand: Brand::Xiaomi, name: "POCO F7".into(), debugging, driver: true }
    }

    fn listed(state: adb::State) -> Listing {
        Listing::Listed(vec![Listed { serial: "8f1c2d3e".into(), state, port: Some("1-9".into()) }])
    }

    fn about() -> About {
        About { sdk: 36, brand: Some(Brand::Xiaomi), app: App::Missing, ..Default::default() }
    }

    /// A phone on a table, with a clock of its own.
    struct Desk {
        phones: Phones,
        listing: Listing,
        now: Instant,
        again: Option<Instant>,
    }

    impl Desk {
        fn new() -> Self {
            Self { phones: Phones::default(), listing: Listing::Unknown, now: Instant::now(), again: None }
        }

        fn see(&mut self, plugged: &[Plugged], listing: &Listing) -> Option<At> {
            self.phones.told(plugged, listing, |_| Kept::default(), self.now);
            self.listing = listing.clone();
            self.look()
        }

        fn look(&mut self) -> Option<At> {
            let holders = || vec![Holder { pid: 1, name: "Android Studio".into(), folder: "~".into(), since: "for 3 hours".into(), stoppable: true }];
            let (shown, again) = self.phones.shown(&World::new(Language::It, &self.listing, &holders), self.now);
            self.again = again;
            shown.into_iter().next().map(|shown| shown.at)
        }

        /// Lets time pass until something is to change by itself.
        fn wait(&mut self) -> Option<At> {
            self.now = self.again.expect("something changes by itself");
            self.look()
        }

        fn phone(&mut self) -> &mut Tracked {
            &mut self.phones.0[0]
        }
    }

    #[test]
    fn a_phone_goes_from_plugged_in_to_the_button() {
        let mut desk = Desk::new();
        assert_eq!(desk.see(&[], &Listing::Unknown), None);
        assert!(matches!(desk.see(&[plugged(false)], &Listing::Unknown), Some(At::Steps { .. })));
        // The switch takes the phone off USB for a moment, which nobody needs to see.
        assert!(matches!(desk.see(&[], &Listing::Unknown), Some(At::Steps { .. })));
        assert_eq!(desk.see(&[plugged(true)], &Listing::Unknown), Some(At::Connecting));
        assert!(matches!(desk.see(&[plugged(true)], &listed(adb::State::Unauthorized)), Some(At::Allow { long: false, .. })));
        assert!(matches!(desk.wait(), Some(At::Allow { long: true, .. })));
        // Allowed, and asked what it is before the list is shown.
        assert_eq!(desk.see(&[plugged(true)], &listed(adb::State::Ready)), Some(At::Connecting));
        desk.phone().about = Some(about());
        assert!(matches!(desk.look(), Some(At::Ready { .. })));
    }

    #[test]
    fn what_stands_in_the_way_is_told_after_a_moment() {
        let mut desk = Desk::new();
        assert_eq!(desk.see(&[plugged(true)], &Listing::Listed(vec![])), Some(At::Connecting));
        assert!(matches!(desk.wait(), Some(At::Held { holders }) if holders[0].name == "Android Studio"));
        // While adb's server starts, it gets longer. One that Orither may not end is told of at once.
        assert_eq!(desk.see(&[plugged(true)], &Listing::Unknown), Some(At::Connecting));
        assert!(matches!(desk.see(&[plugged(true)], &Listing::Foreign), Some(At::Held { .. })));
        // It lets go by itself, or is told to.
        assert!(desk.again.is_some());
        assert_eq!(desk.see(&[plugged(true)], &listed(adb::State::Offline)), Some(At::Connecting));
        assert_eq!(desk.wait(), Some(At::Unready { detail: OFFLINE }));
        assert_eq!(desk.see(&[plugged(true)], &listed(adb::State::Barred)), Some(At::Unready { detail: BARRED }));
    }

    #[test]
    fn a_missing_driver_is_looked_for_and_forgotten_once_it_is_there() {
        let mut desk = Desk::new();
        let without = Plugged { driver: false, ..plugged(true) };
        assert!(matches!(desk.see(std::slice::from_ref(&without), &Listing::Unknown), Some(At::Driver { searching: false, .. })));
        desk.phone().searching = Some(desk.now);
        assert!(matches!(desk.look(), Some(At::Driver { searching: true, .. })));
        assert!(matches!(desk.wait(), Some(At::Driver { searching: false, .. })));
        assert_eq!(desk.see(&[plugged(true)], &Listing::Unknown), Some(At::Connecting));
        assert_eq!(desk.phone().searching, None);
    }

    #[test]
    fn a_setup_waits_for_its_phone_and_a_look_does_not() {
        let mut desk = Desk::new();
        desk.see(&[plugged(true)], &listed(adb::State::Ready));
        desk.phone().about = Some(about());
        desk.look();
        // Only looked at: gone after a moment.
        desk.see(&[], &Listing::Unknown);
        assert_eq!(desk.wait(), None);
        // Set up: waited for, and back where it was.
        desk.see(&[plugged(true)], &listed(adb::State::Ready));
        desk.phone().about = Some(about());
        desk.phone().start(&[Part::Control], 1);
        assert!(matches!(desk.look(), Some(At::Working { .. })));
        assert_eq!(desk.phone().asked.off, ["touch", "typing"]);
        assert!(desk.phone().is_at_work());
        desk.see(&[], &Listing::Unknown);
        assert!(matches!(desk.wait(), Some(At::Paused { .. })));
        assert!(!desk.phone().is_at_work());
        assert!(matches!(desk.see(&[plugged(true)], &listed(adb::State::Ready)), Some(At::Working { .. })));
        assert!(desk.phone().is_at_work());
        // Debugging was turned off meanwhile: the way to it, not a dead end.
        assert!(matches!(desk.see(&[plugged(false)], &Listing::Unknown), Some(At::Steps { .. })));
    }

    #[test]
    fn a_cable_pulled_out_changes_nothing_on_the_screen_whoever_notices_first() {
        for adb_says in [listed(adb::State::Offline), Listing::Listed(vec![])] {
            let mut desk = Desk::new();
            desk.see(&[plugged(true)], &listed(adb::State::Ready));
            desk.phone().about = Some(about());
            desk.phone().start(&[], 1);
            desk.phone().end(Run::Done(Vec::new()));
            assert!(matches!(desk.look(), Some(At::Done { .. })));
            // The person was told that the cable may go. "Connecting" would take the end off the screen for good.
            assert!(matches!(desk.see(&[plugged(true)], &adb_says), Some(At::Done { .. })));
            assert!(matches!(desk.see(&[], &adb_says), Some(At::Done { .. })));
            assert_eq!(desk.wait(), None);
            // One that stays plugged in, and that adb does not find again, is told of.
            desk.see(&[plugged(true)], &listed(adb::State::Ready));
            desk.look();
            desk.see(&[plugged(true)], &adb_says);
            assert!(!matches!(desk.wait(), Some(At::Done { .. })));
        }
    }

    #[test]
    fn a_no_on_the_phone_is_not_asked_again_after_an_unplug() {
        let mut desk = Desk::new();
        desk.see(&[plugged(true)], &listed(adb::State::Ready));
        desk.phone().about = Some(about());
        desk.phone().start(&[Part::Sound], 1);
        desk.phone().end(Run::Stopped(Stop::new("declined", "", "")));
        assert!(matches!(desk.look(), Some(At::Stopped { .. })));
        desk.see(&[], &Listing::Unknown);
        assert_eq!(desk.wait(), None);
        assert!(matches!(desk.see(&[plugged(true)], &listed(adb::State::Ready)), Some(At::Stopped { .. })));
        assert!(!desk.phone().wanted() && desk.phone().kept.wanted.is_none());
        // The click on "Try again" takes the ticks it had.
        let asked = desk.phone().asked.clone();
        desk.phone().go_on(asked);
        assert_eq!(desk.phone().kept.wanted.as_ref().unwrap().skip, [Part::Sound]);
    }

    #[test]
    fn a_xiaomi_that_refused_something_is_offered_its_switch() {
        let mut desk = Desk::new();
        desk.see(&[plugged(true)], &listed(adb::State::Ready));
        desk.phone().about = Some(about());
        desk.phone().start(&[], 1);
        let left = |id: &str| Left { id: id.into(), title: String::new(), detail: String::new() };
        for (ids, offered) in [(&[][..], false), (&["restarts"], false), (&["touch", "restarts"], true)] {
            desk.phone().end(Run::Done(ids.iter().map(|id| left(id)).collect()));
            assert!(matches!(desk.look(), Some(At::Done { quicker, .. }) if quicker.is_some() == offered), "{ids:?}");
        }
    }

    #[test]
    fn a_setup_goes_on_after_orither_started_again() {
        let mut desk = Desk::new();
        let kept = Kept { wanted: Some(Wanted { skip: vec![Part::Sound], ..Default::default() }), ..Default::default() };
        desk.phones.told(&[plugged(true)], &listed(adb::State::Ready), |_| kept.clone(), desk.now);
        assert!(desk.phone().wanted() && desk.phones.any_wanted());
        // It has not asked the phone what is on it yet.
        assert_eq!(desk.look(), Some(At::Connecting));
    }

    #[test]
    fn what_is_on_already_says_so_only_before_the_button() {
        let mut desk = Desk::new();
        desk.see(&[plugged(true)], &listed(adb::State::Ready));
        // A phone that lacks nothing.
        desk.phone().about = Some(About { access: Some(Default::default()), app: App::Ready, ..about() });
        let noted = |rows: Vec<Row>| rows.into_iter().filter(|row| row.state == Progress::On && row.note.is_some()).count();
        assert_eq!(noted(desk.phone().before(&[])), 6);
        assert_eq!(noted(desk.phone().at_work(&[])), 0);
    }

    #[test]
    fn a_phone_in_another_language_is_shown_in_one_language_as_a_whole() {
        let mut desk = Desk::new();
        // An Italian computer, but a brand whose Italian words are not all known.
        let Some(At::Steps { steps, words, .. }) = desk.see(&[plugged(false)], &Listing::Unknown) else { panic!() };
        assert_eq!((words.language, words.others.len()), ("en", 0));
        assert_eq!(steps[0].path, ["Settings"]);
        let pixel = Plugged { brand: Brand::Google, serial: Some("2".into()), ..plugged(false) };
        let Some(At::Steps { words, .. }) = desk.see(std::slice::from_ref(&pixel), &Listing::Unknown) else { panic!() };
        assert_eq!((words.language, words.others[0].id), ("it", "en"));
        desk.phone().kept.language = Some(Language::En);
        assert!(matches!(desk.look(), Some(At::Steps { words, .. }) if words.language == "en"));
    }

    #[test]
    fn a_phone_is_the_same_however_it_is_plugged_in_and_its_number_stays_out() {
        let elsewhere = Plugged { port: "3-1".into(), serial: Some("8F1C2D3E".into()), ..plugged(true) };
        assert_eq!(id(&plugged(false)), id(&elsewhere));
        assert!(!id(&elsewhere).contains("8f1c2d3e"));
        // adb on Windows names no port.
        assert!(same(&elsewhere, &Listed { serial: "8f1c2d3e".into(), state: adb::State::Ready, port: None }));
        assert!(!same(&elsewhere, &Listed { serial: "8f1c2d3e".into(), state: adb::State::Ready, port: Some("1-9".into()) }));
    }

    #[test]
    fn the_screen_gets_the_shape_it_was_promised() {
        let mut desk = Desk::new();
        desk.see(&[plugged(true)], &listed(adb::State::Unauthorized));
        let (phones, _) = desk.phones.shown(&World::new(Language::En, &desk.listing, &Vec::new), desk.now);
        let said = serde_json::to_value(State { phones, problem: None }).unwrap();
        let phone = &said["phones"][0];
        assert_eq!((phone["at"].as_str(), phone["brand"].as_str(), phone["long"].as_bool()), (Some("allow"), Some("xiaomi"), Some(false)));
        assert_eq!(phone["step"]["screen"]["as"], "button");
        assert!(phone["peer"].is_null() && said["problem"].is_null());
    }
}
