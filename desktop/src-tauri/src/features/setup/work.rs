//! What "Set up my phone" does, from the list to the last row. Each step looks at what the phone has
//! already, so a setup that was interrupted starts again from the top and is soon where it was. The
//! loop in [`super`] ends the work when the phone goes, and starts it again when it is back.

use std::{pin::pin, sync::Arc, time::Duration};

use anyhow::{Context, Result, anyhow};
use orither_link::{Linking, PeerId, Session};
use tokio::time::{Instant, sleep, timeout, timeout_at};

use super::{
    Setup,
    grants::{self, Access, App, Grant, Left, Part, Progress},
    install::{self, Edition, INSTALL_WITHIN, Stop},
    phones::{Run, Said, Tracked, Waits, Wanted},
    read::{self, About, Reply},
    steps::{self, Language, Step},
};
use crate::{
    features::{
        cable,
        helper::{self, Network},
    },
    usb::Brand,
};

/// Android versions older than this do not run Orither.
const OLDEST: u32 = 29;
/// adb tells of an unplugged phone only a moment after what ran on it failed.
const UNPLUG_SHOWS_WITHIN: Duration = Duration::from_secs(2);
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How long Android takes to start what was turned on, the accessibility service above all.
const ON_WITHIN: Duration = Duration::from_secs(5);
/// A phone that said no sooner than this said why. After more it has looked for this computer in vain.
const FAILED_AT_ONCE: Duration = Duration::from_secs(10);
const TRIES: usize = 3;
/// After this the screen says that the phone is asked once more. Most are linked sooner.
const QUIET_FOR: Duration = Duration::from_secs(5);
/// How many looks an app that was just opened gets to take the cable.
const TAKES_A_CABLE: usize = 8;
/// Between two rows that were turned on together, so that each is seen. The helper starts meanwhile.
const ROW_BY_ROW: Duration = Duration::from_millis(150);
/// How long a phone that linked may take to be there.
const THERE_WITHIN: Duration = Duration::from_secs(20);
const HELPER_WITHIN: Duration = Duration::from_secs(40);
/// How long Xiaomi's phones keep their question about an install open (seen with MIUI; reports of other times were not found).
const XIAOMI_WAITS: u32 = 10;
/// Xiaomi's own app that asks whether a computer may install.
const XIAOMI_ASKS: &str = "com.miui.securitycenter";
/// Google Play's app, which Play Protect asks from.
const PLAY_ASKS: &str = "com.android.vending";
/// How often the phone is asked about its network before the person decides whether it asks again.
const BY_ITSELF: usize = 2;
const OPEN_ORITHER: &str = "am start -n dev.orither/.MainActivity";

/// Why the work ended before it was done.
enum End {
    /// Something for the person to do or to know.
    Stop(Box<Stop>),
    /// Something that was not to be expected: the phone went, most often.
    Failed(anyhow::Error),
}

impl From<Stop> for End {
    fn from(stop: Stop) -> Self {
        Self::Stop(Box::new(stop))
    }
}

impl From<anyhow::Error> for End {
    fn from(err: anyhow::Error) -> Self {
        Self::Failed(err)
    }
}

/// Sets up the phone that the screen knows as `id` and adb as `serial`.
pub async fn run(setup: Arc<Setup>, id: String, serial: String) {
    let Ok(wanted) = setup.with(&id, |phone| Ok(phone.asked.clone())) else { return };
    let work = Work { setup, id, serial, wanted };
    let run = match work.set_up().await {
        Ok(left) => Run::Done(left),
        Err(End::Stop(stop)) => Run::Stopped(*stop),
        Err(End::Failed(err)) => {
            sleep(UNPLUG_SHOWS_WITHIN).await;
            tracing::warn!("setting up a phone over its cable: {err:#}");
            Run::Stopped(if err.is::<read::Silent>() {
                Stop::new("silent", "Your phone stopped answering", "Unplug the cable and plug it in again. If this comes back, try another cable or another port.")
            } else {
                Stop::new("failed", "Setting up did not finish", format!("Leave the cable in and try again. What went wrong: {err:#}"))
            })
        }
    };
    let _ = work.setup.with(&work.id, |phone| {
        work.setup.works.lock().unwrap().remove(&work.id);
        if let Run::Stopped(_) = run {
            // What was being done did not get done.
            for row in phone.rows.iter_mut().filter(|row| row.state == Progress::Now) {
                row.state = if row.id.optional() { Progress::Will } else { Progress::Failed };
                row.note = None;
            }
        }
        phone.end(run);
        Ok(())
    });
}

struct Work {
    setup: Arc<Setup>,
    id: String,
    serial: String,
    wanted: Wanted,
}

impl Work {
    async fn set_up(&self) -> Result<Vec<Left>, End> {
        let mut about = About::read(&self.serial, &self.setup.version()).await?;
        self.on(|phone| {
            phone.is(about.clone());
            phone.rows = phone.at_work(&self.wanted.skip);
        })?;
        if about.sdk < OLDEST {
            return Err(install::too_old().into());
        }
        if about.app != App::Ready {
            self.install(&about).await?;
        }
        self.rows(|part| part == Part::Link, Progress::Now)?;
        while !read::opened(&self.serial).await? {
            self.wait_for("unlock", steps::unlock(), None)?;
            sleep(LOOK_EVERY).await;
        }
        self.wait_for_nothing()?;
        if !self.wanted.off.is_empty() {
            self.turn_off().await?;
        }
        about.access = read::access(&self.serial).await?;

        let asked = self.turn_on(&about).await?;
        let session = self.link().await?;
        let (helper, ticked) = tokio::join!(timeout(HELPER_WITHIN, helper::ensure_engine(&self.setup.phone, &session)), self.tick(&asked));
        ticked?;
        let helper_runs = matches!(helper, Ok(Ok(())));
        match helper {
            Ok(Ok(())) => {}
            // The rows say what works without it.
            Ok(Err(err)) => tracing::warn!("the helper after setup: {err:#}"),
            Err(_) => tracing::warn!("the helper took too long to start after setup"),
        }
        let network = if helper_runs { self.allow_restarts(session).await? } else { Network::Unknown };
        let left = self.see_what_came_of_it(&asked, network).await?;
        let offline = read::offline(&self.serial).await?;
        self.on(|phone| phone.offline = offline)?;
        Ok(left)
    }

    /// Changes what the screen shows of the phone.
    fn on(&self, act: impl FnOnce(&mut Tracked)) -> Result<()> {
        self.setup.with(&self.id, |phone| {
            act(phone);
            Ok(())
        })
    }

    /// Moves the rows that `which` names to `state`, unless they are on, unticked or turned off. What
    /// they said of the state before goes with it.
    fn rows(&self, which: impl Fn(Part) -> bool, state: Progress) -> Result<()> {
        self.on(|phone| {
            for row in phone.rows.iter_mut().filter(|row| which(row.id) && matches!(row.state, Progress::Will | Progress::Now)) {
                row.state = state;
                row.note = None;
            }
        })
    }

    fn wait_for(&self, id: &'static str, step: Step, seconds: Option<u32>) -> Result<()> {
        self.on(|phone| phone.waits = Some(Box::new(Waits { id, step, seconds, skip: None, again: None })))
    }

    fn wait_for_nothing(&self) -> Result<()> {
        self.on(|phone| phone.waits = None)
    }

    async fn install(&self, about: &About) -> Result<(), End> {
        self.rows(|part| part == Part::App, Progress::Now)?;
        let apk = install::apk(&self.setup.phone.app, Edition::Full).await;
        let apk = apk.map_err(|err| Stop::new("download", "Orither’s app for the phone did not download", format!("{err:#}")))?;
        let xiaomi = about.brand == Some(Brand::Xiaomi);
        // Its question goes away unanswered, and nobody sees it on a locked phone.
        while xiaomi && read::locked(&self.serial).await? {
            self.wait_for("unlock", steps::unlock(), None)?;
            sleep(LOOK_EVERY).await;
        }
        self.wait_for_nothing()?;

        let mut installing = Box::pin(install::adb_install(&self.serial, &apk, INSTALL_WITHIN));
        let said = loop {
            tokio::select! {
                said = &mut installing => break said?,
                front = async { sleep(LOOK_EVERY).await; read::in_front(&self.serial).await } => match front?.as_deref() {
                    Some(XIAOMI_ASKS) if xiaomi => self.wait_for("install", steps::install(), Some(XIAOMI_WAITS))?,
                    Some(PLAY_ASKS) => self.wait_for("install", steps::play_protect(), None)?,
                    _ => self.wait_for_nothing()?,
                },
            }
        };
        self.wait_for_nothing()?;
        if !said.lines().any(|line| line.trim() == "Success") {
            tracing::info!("the phone did not install Orither: {}", said.trim());
            if !said.contains("INSTALL_") {
                sleep(UNPLUG_SHOWS_WITHIN).await;
            }
            return Err(install::refused(&said, about.brand.unwrap_or(Brand::Other), about.may_install).into());
        }
        Ok(self.rows(|part| part == Part::App, Progress::On)?)
    }

    /// Turns off on the phone what the person unticked, before anything could do it. A phone that does
    /// not take that is not set up any further.
    async fn turn_off(&self) -> Result<(), End> {
        match read::call(&self.serial, "turn-off", Some(&self.wanted.off.join(","))).await? {
            Reply::Answer(_) => Ok(()),
            Reply::Error(error) => Err(anyhow!("the phone did not turn off what you left out: {error}").into()),
            Reply::Nobody => Err(anyhow!("Orither on the phone did not answer").into()),
        }
    }

    /// Turns on everything the rows stand for that is not on, and says what it tried.
    async fn turn_on(&self, about: &About) -> Result<Vec<Grant>> {
        let mut wanted = Vec::new();
        self.on(|phone| wanted.extend(phone.rows.iter().filter(|row| !matches!(row.state, Progress::Skipped | Progress::TurnedOff)).map(|row| row.id)))?;
        let grants = grants::grants(about.sdk, about.brand == Some(Brand::Xiaomi), &wanted);
        let is_on = |grant: &Grant| about.access.as_ref().zip(grant.need.as_ref()).is_some_and(|(access, need)| access.has(need));
        for grant in grants.iter().filter(|grant| !is_on(grant)) {
            let said = read::shell(&self.serial, &grant.command).await?;
            if !said.trim().is_empty() {
                tracing::debug!("{}: {}", grant.command, said.trim());
            }
        }
        Ok(grants)
    }

    /// Links the phone over the cable, unless it is linked, and returns it once it is there.
    async fn link(&self) -> Result<Session, End> {
        // First, since without it the link takes no cable to a phone it does not know.
        let linking = self.setup.phone.node.start_linking();
        // Offered also to a linked phone, whose app may have just been replaced and have no cable yet.
        let _offer = cable::offer(&self.serial);
        // Its window brings the link up, and keeps Android from freezing the app before the link has its service.
        read::shell(&self.serial, OPEN_ORITHER).await?;
        let mut known = false;
        self.on(|phone| known = phone.peer.is_some())?;
        if known && let Some(session) = self.there().await {
            return Ok(session);
        }

        let (mut tries, began) = (0, Instant::now());
        loop {
            let mut asking = pin!(self.ask_to_link(&linking));
            let (reply, took) = match timeout_at(began + QUIET_FOR, &mut asking).await {
                Ok(said) => said?,
                Err(_) => {
                    if tries > 0 {
                        self.on(|phone| phone.rows.iter_mut().filter(|row| row.id == Part::Link).for_each(|row| row.note = Some("Trying again…".into())))?;
                    }
                    asking.await?
                }
            };
            let (error, give_up) = match after_link(reply, took, tries) {
                Next::Linked => break,
                Next::Unlock => {
                    self.wait_for("unlock", steps::unlock(), None)?;
                    sleep(LOOK_EVERY).await;
                    continue;
                }
                Next::AnotherKey(error) => (error, false),
                Next::GiveUp(error) => (error, true),
            };
            self.wait_for_nothing()?;
            // The answer may have been lost, and the link not.
            if self.is_linked() {
                break;
            }
            if give_up {
                return Err(not_linked(&error).into());
            }
            tracing::info!("the phone did not link: {error}. Trying again with another key");
            tries += 1;
            sleep(LOOK_EVERY).await;
            read::shell(&self.serial, OPEN_ORITHER).await?;
        }
        self.wait_for_nothing()?;
        self.there().await.ok_or_else(|| not_linked("it did not come back after linking").into())
    }

    /// Has the phone link with a key of its own, and says how long it took to answer that.
    async fn ask_to_link(&self, linking: &Linking) -> Result<(Reply, Duration)> {
        // Anew each time: an app that was removed and installed again meanwhile is another phone.
        let key = self.who_took_the_cable().await?.map(|phone| linking.key(&phone));
        let asked = Instant::now();
        let reply = match key {
            None => Reply::Error("Orither on the phone did not take the cable".into()),
            // It was pulled out this moment.
            Some(Err(err)) => Reply::Error(format!("{err:#}")),
            Some(Ok(key)) => read::call(&self.serial, "link", Some(&key)).await?,
        };
        Ok((reply, asked.elapsed()))
    }

    /// Who is at the end of this cable, linked or not, or nobody if the app does not take it in time.
    /// On a phone that was not unlocked since it started there is no app to take it, so that is asked
    /// for meanwhile.
    async fn who_took_the_cable(&self) -> Result<Option<PeerId>> {
        let mut waited = 0;
        loop {
            let end = cable::ends().borrow().get(&self.serial).copied();
            if let Some(phone) = end.filter(|phone| self.setup.phone.node.has_cable(phone)) {
                return Ok(Some(phone));
            }
            if read::locked(&self.serial).await? {
                self.wait_for("unlock", steps::unlock(), None)?;
            } else {
                self.wait_for_nothing()?;
                waited += 1;
            }
            if waited == TAKES_A_CABLE {
                return Ok(None);
            }
            sleep(LOOK_EVERY).await;
        }
    }

    /// The phone at the end of this cable, once its link is up.
    async fn there(&self) -> Option<Session> {
        let deadline = Instant::now() + THERE_WITHIN;
        while Instant::now() < deadline {
            if let Some(session) = self.session() {
                let _ = self.rows(|part| part == Part::Link, Progress::On);
                return Some(session);
            }
            sleep(LOOK_EVERY / 4).await;
        }
        None
    }

    /// The same after a while, in which its app may have ended or been updated and the link with it.
    /// Its window brings both back.
    async fn there_again(&self) -> Result<Option<Session>> {
        if let Some(session) = self.session() {
            return Ok(Some(session));
        }
        let _offer = cable::offer(&self.serial);
        read::shell(&self.serial, OPEN_ORITHER).await?;
        Ok(self.there().await)
    }

    fn session(&self) -> Option<Session> {
        let end = cable::ends().borrow().get(&self.serial).copied();
        end.filter(|_| self.is_linked()).and_then(|peer| self.setup.phone.node.session(&peer))
    }

    /// Whether the phone at the end of this cable is linked.
    fn is_linked(&self) -> bool {
        let end = cable::ends().borrow().get(&self.serial).copied();
        end.is_some_and(|peer| self.setup.is_linked(&peer))
    }

    /// Ticks the rows one after the other, each once the phone says that it is on. What is not on after
    /// a while is left to the end.
    async fn tick(&self, asked: &[Grant]) -> Result<()> {
        let deadline = Instant::now() + ON_WITHIN;
        let mut access: Option<Access> = None;
        while Instant::now() < deadline {
            loop {
                let (mut ticked, mut waiting) = (false, false);
                self.on(|phone| {
                    let mut rows = phone.rows.clone();
                    if let Some(access) = &access {
                        grants::outcome(&mut rows, access, asked);
                    }
                    let mut open: Vec<usize> = (0..rows.len())
                        // The last one waits for the person.
                        .filter(|at| rows[*at].id != Part::Background && matches!(phone.rows[*at].state, Progress::Will | Progress::Now))
                        .collect();
                    if let Some(on) = open.iter().position(|at| rows[*at].state == Progress::On) {
                        let at = open.remove(on);
                        phone.rows[at] = rows[at].clone();
                        ticked = true;
                    }
                    if let Some(next) = open.first() {
                        phone.rows[*next].state = Progress::Now;
                        waiting = true;
                    }
                })?;
                if !waiting {
                    return Ok(());
                }
                if !ticked {
                    break;
                }
                sleep(ROW_BY_ROW).await;
            }
            if access.is_some() {
                sleep(LOOK_EVERY / 2).await;
            }
            access = read::access(&self.serial).await?;
        }
        Ok(())
    }

    /// Has the person allow Wireless debugging on the phone's Wi-Fi, which is how the helper comes back
    /// after a restart without a cable. They may leave it out, and nothing here answers for them.
    async fn allow_restarts(&self, session: Session) -> Result<Network> {
        let mut wanted = false;
        self.on(|phone| wanted = phone.rows.iter().any(|row| row.id == Part::Background && !matches!(row.state, Progress::Skipped | Progress::TurnedOff)))?;
        if !wanted {
            return Ok(Network::Unknown);
        }
        self.rows(|part| part == Part::Background, Progress::Now)?;
        let mut language = Language::En;
        self.on(|phone| {
            language = phone.language(self.setup.language);
            phone.said = None;
        })?;
        let question = helper::Question::of(session.peer());
        match helper::network(&session, false).await {
            Ok(Network::Unknown | Network::Once) => {}
            Ok(network) => return Ok(network),
            Err(err) => {
                tracing::warn!("asking the phone about its network: {err:#}");
                return Ok(Network::Unknown);
            }
        }
        let mut questions = Questions::default();
        let network = loop {
            let step = match questions.after(self.ask_about_network(&question, language, questions.once_more).await?) {
                Then::Settled(network) => break network,
                Then::Ask => continue,
                Then::Theirs { answers: true } => steps::network_again(language),
                Then::Theirs { answers: false } => steps::no_answer(),
            };
            if self.asks_again(step).await? == Said::Skip {
                break questions.last;
            }
        };
        self.wait_for_nothing()?;
        Ok(network)
    }

    /// Has the phone ask about its network. `once_more` is for the tick that was missing.
    async fn ask_about_network(&self, question: &helper::Question, language: Language, once_more: bool) -> Result<Asked> {
        if once_more {
            self.wait_or_skip(steps::network(language, true), None)?;
        }
        let Some(session) = self.there_again().await? else { return Ok(Asked::Nobody) };
        let mut shown = false;
        let answered = async {
            let mut asking = pin!(helper::network(&session, true));
            loop {
                tokio::select! {
                    said = &mut asking => return said,
                    // Only now is there something to see on the phone.
                    () = question.asked() => {
                        shown = true;
                        self.wait_or_skip(steps::network(language, once_more), None)?;
                    }
                }
            }
        };
        let network = tokio::select! {
            said = answered => said.inspect_err(|err| tracing::warn!("allowing debugging on the phone's network: {err:#}")).unwrap_or(Network::Unanswered),
            said = self.said() => return Ok(Asked::Pressed(said?)),
        };
        Ok(Asked::Answered { network, shown })
    }

    fn wait_or_skip(&self, step: Step, again: Option<&'static str>) -> Result<()> {
        self.on(|phone| phone.waits = Some(Box::new(Waits { id: "network", step, seconds: None, skip: Some("Not now"), again })))
    }

    /// Leaves it to the person whether the phone asks once more.
    async fn asks_again(&self, step: Step) -> Result<Said> {
        self.wait_or_skip(step, Some("Ask again"))?;
        let said = self.said().await?;
        self.wait_for_nothing()?;
        Ok(said)
    }

    /// What the person presses on the computer next, while something waits for them.
    async fn said(&self) -> Result<Said> {
        loop {
            let mut said = None;
            self.setup.phones.lock().unwrap().get(&self.id).map(|phone| said = phone.said.take()).context("that phone is no longer plugged in")?;
            if let Some(said) = said {
                return Ok(said);
            }
            sleep(LOOK_EVERY / 4).await;
        }
    }

    /// Asks the phone what is on, until everything is or no more is to be expected.
    async fn see_what_came_of_it(&self, asked: &[Grant], network: Network) -> Result<Vec<Left>, End> {
        let deadline = Instant::now() + ON_WITHIN;
        loop {
            let access: Option<Access> = read::access(&self.serial).await?;
            let enough = Instant::now() >= deadline;
            if access.is_none() && enough {
                return Err(anyhow!("Orither on the phone did not say what is on").into());
            }
            if let Some(access) = access {
                let mut left = Vec::new();
                let mut on = false;
                self.on(|phone| {
                    let mut rows = phone.rows.clone();
                    left = grants::outcome(&mut rows, &access, asked);
                    let restarts = grants::after_restart(&mut rows, &access, network);
                    on = left.is_empty() && !rows.iter().any(|row| row.state == Progress::Failed);
                    left.extend(restarts);
                    if on || enough {
                        phone.rows = rows;
                    }
                })?;
                if on || enough {
                    return Ok(left);
                }
            }
            sleep(LOOK_EVERY / 2).await;
        }
    }
}

/// What came of having the phone ask about its network.
enum Asked {
    /// `shown` is whether the phone showed Android's question.
    Answered { network: Network, shown: bool },
    /// The person pressed something on the computer meanwhile.
    Pressed(Said),
    /// Orither on the phone is not there.
    Nobody,
}

/// What to do after that.
#[derive(Debug, PartialEq)]
enum Then {
    Settled(Network),
    Ask,
    /// The person decides whether the phone asks again. `answers` is whether it answers at all.
    Theirs { answers: bool },
}

/// What the phone was asked about its network so far. By itself the computer asks once more at most,
/// where the person allowed it and forgot the tick. Anything else that settles nothing is left to
/// them: a phone that shows no question would be asked for ever.
struct Questions {
    last: Network,
    once_more: bool,
    shown: usize,
}

impl Default for Questions {
    fn default() -> Self {
        Self { last: Network::Unknown, once_more: false, shown: 0 }
    }
}

impl Questions {
    fn after(&mut self, asked: Asked) -> Then {
        let (network, shown) = match asked {
            Asked::Answered { network, shown } => (network, shown),
            Asked::Pressed(Said::Skip) => return Then::Settled(self.last),
            Asked::Pressed(Said::Again) => return Then::Ask,
            Asked::Nobody => return Then::Theirs { answers: false },
        };
        self.last = network;
        self.once_more = network == Network::Once && shown;
        self.shown += usize::from(shown);
        match network {
            Network::Once if shown && self.shown < BY_ITSELF => Then::Ask,
            Network::Once | Network::Unknown | Network::Refused | Network::Unanswered => Then::Theirs { answers: true },
            _ => Then::Settled(network),
        }
    }
}

fn not_linked(error: &str) -> Stop {
    Stop::new("not-linked", "The phone did not link", format!("Unlock it, leave the cable in and try again. What went wrong: {error}."))
}

/// What setup does once the phone was asked to link.
#[derive(Debug, PartialEq)]
enum Next {
    Linked,
    /// The phone is locked, so nobody may be looking. That is no try.
    Unlock,
    /// Whatever became of the key, the next try has one of its own.
    AnotherKey(String),
    GiveUp(String),
}

/// `tries` is how many failed before this one, which took `took`.
fn after_link(reply: Reply, took: Duration, tries: usize) -> Next {
    let error = match reply {
        Reply::Answer(_) => return Next::Linked,
        Reply::Error(error) if error == "locked" => return Next::Unlock,
        Reply::Error(error) => error,
        Reply::Nobody => "Orither on the phone did not answer".into(),
    };
    if tries + 1 == TRIES || took > FAILED_AT_ONCE { Next::GiveUp(error) } else { Next::AnotherKey(error) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_that_ended_is_followed_by_another_and_the_last_one_says_why() {
        let quick = Duration::from_secs(3);
        let ended = || Reply::Error("the computer turned the key down".into());
        let why = || "the computer turned the key down".to_owned();
        assert_eq!(after_link(ended(), quick, 0), Next::AnotherKey(why()));
        assert_eq!(after_link(ended(), quick, TRIES - 2), Next::AnotherKey(why()));
        assert_eq!(after_link(ended(), quick, TRIES - 1), Next::GiveUp(why()));
        assert!(serde_json::to_string(&not_linked(&why())).unwrap().contains(&why()));

        // It looked for this computer all the time it had.
        assert!(matches!(after_link(ended(), Duration::from_secs(30), 0), Next::GiveUp(_)));
        assert_eq!(after_link(Reply::Error("locked".into()), quick, TRIES - 1), Next::Unlock);
        assert!(matches!(after_link(Reply::Nobody, quick, 0), Next::AnotherKey(_)));
    }

    /// Asks a phone that gives `answers` one after the other, and the last one for ever, for a person who
    /// presses "Ask again" `presses` times and then "Not now". Says how often it had been asked at each
    /// press, and what came of it.
    fn asked(answers: &[(Network, bool)], presses: usize) -> (Vec<usize>, Network) {
        let (mut questions, mut pressed) = (Questions::default(), Vec::new());
        for asks in 1..50 {
            let (network, shown) = answers[(asks - 1).min(answers.len() - 1)];
            match questions.after(Asked::Answered { network, shown }) {
                Then::Settled(network) => return (pressed, network),
                Then::Ask => {}
                Then::Theirs { answers } => {
                    assert!(answers);
                    pressed.push(asks);
                    if pressed.len() > presses {
                        return (pressed, questions.last);
                    }
                }
            }
        }
        panic!("the phone is asked for ever");
    }

    #[test]
    fn a_phone_that_says_once_at_once_is_not_asked_again_by_itself() {
        // Without a question on the phone, each time after the first is the person's own.
        assert_eq!(asked(&[(Network::Once, false)], 0), (vec![1], Network::Once));
        assert_eq!(asked(&[(Network::Once, false)], 3), (vec![1, 2, 3, 4], Network::Once));
        assert_eq!(asked(&[(Network::Unknown, false)], 1), (vec![1, 2], Network::Unknown));
        assert_eq!(Questions::default().after(Asked::Nobody), Then::Theirs { answers: false });
    }

    #[test]
    fn a_forgotten_tick_is_asked_for_once_more() {
        assert_eq!(asked(&[(Network::Once, true), (Network::Allowed, true)], 0), (vec![], Network::Allowed));
        assert_eq!(asked(&[(Network::Once, true)], 1), (vec![2, 3], Network::Once));
        assert_eq!(asked(&[(Network::Refused, true)], 1), (vec![1, 2], Network::Refused));
        assert_eq!(asked(&[(Network::NoWifi, false)], 0), (vec![], Network::NoWifi));
    }
}
