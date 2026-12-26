//! Which of a phone's calls sound here, as far as the calls themselves and the phone's connection
//! decide it. After the phone was away, a call's sound only comes back by itself if it was here
//! before, it is still the same call, and the phone was gone for no more than a moment: by then
//! somebody may be holding it to their ear. The others stay there until the person asks for them.
//!
//! The phone gives the sound of its calls only to the computer where the person asked for it in
//! this call, one at a time, and says with its calls where it is as this one sees it (`CallSound.kt`).

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{IN_CALL, Problem, Why};

/// How long the phone of a call may not have been heard for its sound to come back by itself.
const AWAY: Duration = Duration::from_secs(10);
/// A phone app that just started takes a while to notice the call the phone is in, and until then
/// says that there is none.
const SETTLES: Duration = Duration::from_secs(30);

const AWAY_TOO_LONG: &str = "Your phone was away for a while, so the call stayed on it. Choose Computer to hear it here again";
const GOING_ON: &str = "Your phone was already in this call when it connected. Choose Computer to hear it here";

const ELSEWHERE: &str = "This call's sound is on another computer. Choose Computer to hear it here";

/// Where the phone has the sound of its calls, as it tells this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum At {
    /// Here, as soon as this computer takes it.
    Here,
    Another,
    Phone,
}

fn at(calls: &Value) -> Option<At> {
    At::deserialize(&calls["sound"]).ok()
}

/// A call going on. Its id alone does not name it: a phone app that starts anew counts its calls
/// anew, and an app's next call may have the id of the one before.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Talk {
    id: String,
    since: i64,
}

fn talks(calls: &Value, states: &[&str]) -> Vec<Talk> {
    let calls = calls["calls"].as_array().map(Vec::as_slice).unwrap_or_default();
    calls
        .iter()
        .filter(|call| call["state"].as_str().is_some_and(|state| states.contains(&state)))
        .filter_map(|call| Some(Talk { id: call["id"].as_str()?.to_owned(), since: call["since"].as_i64().unwrap_or_default() }))
        .collect()
}

/// Those being talked on, whose sound should flow, or could any moment.
fn going_on(calls: &Value) -> Vec<Talk> {
    talks(calls, &["active", "held"])
}

/// A call whose sound was here and does not come back by itself, and why.
#[derive(Debug, PartialEq)]
pub struct Lost {
    pub call: String,
    pub why: &'static str,
}

/// One phone's calls.
#[derive(Default)]
pub struct Sounds {
    /// What the phone said it has, once it did over the connection it has now.
    calls: Option<Value>,
    /// The calls that stay on the phone until somebody asks for them here, by id, and why.
    staying: HashMap<String, String>,
    /// Those whose sound was here as the last connection ended, and when the phone was last heard.
    here: HashMap<Talk, Instant>,
    /// When the phone connected, unless the person chose since where the sound goes.
    connected: Option<Instant>,
}

impl Sounds {
    /// The connection is gone, or another took its place. `heard` has the calls whose sound was
    /// here, and when the phone was last heard.
    pub fn gone(&mut self, heard: &HashMap<String, Instant>) {
        let Some(calls) = self.calls.take() else { return };
        let was_here = |talk: Talk| {
            let at = *heard.get(&talk.id).filter(|_| !self.staying.contains_key(&talk.id))?;
            Some((talk, at))
        };
        // What was here before that connection still counts, should it have lasted only a moment.
        let now_gone: Vec<_> = going_on(&calls).into_iter().filter_map(was_here).collect();
        self.here.extend(now_gone);
    }

    pub fn connected(&mut self, now: Instant) {
        self.connected = Some(now);
    }

    /// Whether the phone said over this connection which calls it has.
    pub fn known(&self) -> bool {
        self.calls.is_some()
    }

    /// Whether the phone has a call, one that only rings included.
    pub fn any(&self) -> bool {
        self.calls.as_ref().and_then(|calls| calls["calls"].as_array()).is_some_and(|calls| !calls.is_empty())
    }

    /// The phone says which calls it has.
    pub fn told(&mut self, calls: Value, now: Instant) -> Option<Lost> {
        let going = going_on(&calls);
        let place = at(&calls);
        let comes = place == Some(At::Here);
        let known = self.calls.replace(calls).map(|before| talks(&before, &IN_CALL)).unwrap_or_default();
        self.staying.retain(|id, _| going.iter().any(|talk| talk.id == *id));
        if self.connected.is_none_or(|connected| now.duration_since(connected) > SETTLES) {
            self.here.clear();
            return None;
        }
        let mut lost = None;
        // Calls it was in when it connected, and not those that ring or are dialled since.
        for talk in going.into_iter().filter(|talk| !known.iter().any(|known| known.id == talk.id)) {
            let heard = self.here.get(&talk);
            if place == Some(At::Another) || self.staying.contains_key(&talk.id) {
                continue;
            }
            if comes && heard.is_some_and(|heard| now.duration_since(*heard) <= AWAY) {
                continue;
            }
            let why = if heard.is_some() { AWAY_TOO_LONG } else { GOING_ON };
            if !self.here.is_empty() {
                lost.get_or_insert(Lost { call: talk.id.clone(), why });
            }
            if comes {
                self.staying.insert(talk.id, why.to_owned());
            }
        }
        lost
    }

    /// Whether the phone gives this computer the sound of the calls it has.
    pub fn comes(&self) -> bool {
        self.calls.as_ref().and_then(at) == Some(At::Here)
    }

    /// The calls whose sound should flow here now.
    pub fn wanted(&self) -> Vec<String> {
        let Some(calls) = self.calls.as_ref().filter(|_| self.comes()) else { return Vec::new() };
        talks(calls, &["active"]).into_iter().map(|talk| talk.id).filter(|id| !self.staying.contains_key(id)).collect()
    }

    /// A call's sound should have come and did not, or it stopped while the call goes on.
    pub fn failed(&mut self, call: &str, why: &str) {
        self.staying.insert(call.to_owned(), why.to_owned());
    }

    /// The person chose for these calls whether their sound comes here, which the phone knows by now,
    /// so nothing else keeps one there any more. Returns the calls that something did keep there.
    pub fn asked(&mut self, here: bool) -> Vec<String> {
        self.connected = None;
        if let Some(calls) = &mut self.calls {
            calls["sound"] = json!(if here { "here" } else { "phone" });
        }
        if !here {
            self.here.clear();
        }
        self.staying.drain().map(|(id, _)| id).collect()
    }

    /// Why the call the phone is on does not sound here though it should, or that another computer has it.
    pub fn why(&self) -> Option<Problem> {
        let calls = self.calls.as_ref()?;
        let going = going_on(calls);
        if !going.is_empty() && at(calls) == Some(At::Another) {
            return Some(Problem::new(Why::Another, ELSEWHERE));
        }
        let why = going.iter().find_map(|talk| self.staying.get(&talk.id))?;
        Some(Problem::new(Why::Failed, why.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALL: &str = "cellular:1";
    const MOMENT: Duration = Duration::from_millis(1);

    fn calls(id: &str, state: &str, since: i64) -> Value {
        calls_at("here", id, state, since)
    }

    fn calls_at(sound: &str, id: &str, state: &str, since: i64) -> Value {
        json!({ "calls": [{ "id": id, "state": state, "since": since }], "sound": sound })
    }

    fn words(sounds: &Sounds) -> Option<String> {
        sounds.why().map(|problem| problem.words)
    }

    #[test]
    fn a_phone_has_a_call_from_its_first_ring_until_it_says_otherwise_or_is_gone() {
        let (mut sounds, now) = (Sounds::default(), Instant::now());
        assert!(!sounds.any());
        sounds.told(calls(CALL, "ringing", 50), now);
        assert!(sounds.any());
        sounds.told(json!({ "calls": [] }), now);
        assert!(!sounds.any());
        sounds.told(calls(CALL, "active", 100), now);
        sounds.gone(&HashMap::new());
        assert!(!sounds.any());
    }

    /// A phone with a call that began at 100 and is talked on here, until its connection went at
    /// the moment given back.
    fn talking_here() -> (Sounds, Instant) {
        let (mut sounds, start) = (Sounds::default(), Instant::now());
        sounds.connected(start);
        for (state, since) in [("ringing", 50), ("active", 100)] {
            assert!(sounds.wanted().is_empty());
            assert_eq!(sounds.told(calls(CALL, state, since), start), None);
        }
        assert_eq!(sounds.wanted(), [CALL]);
        let went = start + Duration::from_secs(600);
        sounds.gone(&HashMap::from([(CALL.to_owned(), went)]));
        assert!(sounds.wanted().is_empty());
        (sounds, went)
    }

    /// The phone connects at `now` and has this call.
    fn back(sounds: &mut Sounds, call: Value, now: Instant) -> Option<Lost> {
        // Its loss may have been noticed, or only shows now. Nothing is carried any more either way.
        sounds.gone(&HashMap::new());
        sounds.connected(now);
        sounds.told(call, now)
    }

    #[test]
    fn a_call_sounds_here_only_once_asked_for_here() {
        // Taken on the phone, or answered at another computer, whatever was here before.
        let (mut sounds, went) = talking_here();
        let now = went + SETTLES;
        sounds.gone(&HashMap::new());
        for at in ["phone", "another", "phone"] {
            for state in ["ringing", "active"] {
                assert_eq!(sounds.told(calls_at(at, "cellular:7", state, 100), now), None);
                assert!(sounds.wanted().is_empty(), "{at}");
                assert!(!sounds.comes());
            }
            let why = sounds.why().map(|problem| problem.why);
            assert_eq!(why, (at == "another").then_some(Why::Another));
        }
        // Chosen here, before the phone says so itself.
        assert!(sounds.asked(true).is_empty());
        assert_eq!(sounds.wanted(), ["cellular:7"]);
        sounds.told(calls_at("here", "cellular:7", "active", 100), now);
        assert_eq!(sounds.wanted(), ["cellular:7"]);
        // And then at the other.
        sounds.told(calls_at("another", "cellular:7", "active", 100), now);
        assert!(sounds.wanted().is_empty());
        // Nothing is said of a call that is over.
        sounds.told(calls_at("another", "cellular:7", "ended", 200), now);
        assert_eq!(sounds.why(), None);
    }

    #[test]
    fn a_phone_that_comes_back_without_the_choice_keeps_the_call() {
        // Its app started anew meanwhile, or the person moved the call at another computer.
        let (mut sounds, went) = talking_here();
        let lost = Lost { call: CALL.into(), why: AWAY_TOO_LONG };
        assert_eq!(back(&mut sounds, calls_at("phone", CALL, "active", 100), went + MOMENT), Some(lost));
        assert!(sounds.wanted().is_empty());
        // An app that started anew knows the call only from then on.
        let (mut sounds, went) = talking_here();
        let lost = Lost { call: CALL.into(), why: GOING_ON };
        assert_eq!(back(&mut sounds, calls_at("phone", CALL, "active", 900), went + MOMENT), Some(lost));
        let (mut sounds, went) = talking_here();
        assert_eq!(back(&mut sounds, calls_at("another", CALL, "active", 100), went + MOMENT), None);
        assert!(sounds.wanted().is_empty());
    }

    #[test]
    fn the_sound_comes_back_within_ten_seconds() {
        let (mut sounds, went) = talking_here();
        assert_eq!(back(&mut sounds, calls(CALL, "active", 100), went + AWAY), None);
        assert_eq!(sounds.wanted(), [CALL]);
        assert_eq!(words(&sounds), None);
    }

    #[test]
    fn after_longer_it_stays_on_the_phone_until_asked_for() {
        let (mut sounds, went) = talking_here();
        let now = went + AWAY + MOMENT;
        let lost = Lost { call: CALL.into(), why: AWAY_TOO_LONG };
        assert_eq!(back(&mut sounds, calls(CALL, "active", 100), now), Some(lost));
        assert!(sounds.wanted().is_empty());
        assert_eq!(words(&sounds).as_deref(), Some(AWAY_TOO_LONG));
        // Whatever the phone says of the call, and through another connection.
        for (state, since) in [("held", 200), ("active", 300)] {
            assert_eq!(sounds.told(calls(CALL, state, since), now), None);
            assert!(sounds.wanted().is_empty());
        }
        assert_eq!(back(&mut sounds, calls(CALL, "active", 300), now + MOMENT), None);
        assert!(sounds.wanted().is_empty());

        assert_eq!(sounds.asked(true), [CALL]);
        assert_eq!(sounds.wanted(), [CALL]);
        assert_eq!(words(&sounds), None);
    }

    #[test]
    fn only_the_same_call_comes_back() {
        // A phone app that starts anew gives another call the same id, and an app's calls all have one.
        for (id, since) in [(CALL, 101), ("cellular:2", 100)] {
            let (mut sounds, went) = talking_here();
            let now = went + MOMENT;
            let lost = Lost { call: id.into(), why: GOING_ON };
            assert_eq!(back(&mut sounds, calls(id, "active", since), now), Some(lost));
            assert!(sounds.wanted().is_empty(), "{id} since {since}");
            // The call after that one sounds here as ever.
            for (state, since) in [("ended", 400), ("ringing", 450), ("active", 500)] {
                assert_eq!(sounds.told(calls(id, state, since), now), None);
            }
            assert_eq!(sounds.wanted(), [id]);
        }
    }

    #[test]
    fn a_call_moved_to_the_phone_stays_there() {
        let (mut sounds, went) = talking_here();
        assert!(sounds.asked(false).is_empty());
        // Before the connection went or while it was gone, and then through another one.
        for now in [went + MOMENT, went + 2 * MOMENT] {
            assert_eq!(back(&mut sounds, calls_at("phone", CALL, "active", 100), now), None);
            assert!(sounds.wanted().is_empty());
            assert_eq!(words(&sounds), None);
        }
        assert!(sounds.asked(true).is_empty());
        assert_eq!(sounds.wanted(), [CALL]);
    }

    #[test]
    fn a_call_whose_sound_was_not_here_stays_on_the_phone() {
        // It stopped before the connection went.
        let (mut sounds, went) = talking_here();
        assert_eq!(back(&mut sounds, calls(CALL, "active", 100), went), None);
        sounds.failed(CALL, "it did not come");
        sounds.gone(&HashMap::from([(CALL.to_owned(), went)]));
        assert_eq!(back(&mut sounds, calls(CALL, "active", 100), went + MOMENT), None);
        assert!(sounds.wanted().is_empty());
        assert_eq!(words(&sounds).as_deref(), Some("it did not come"));

        // It was going on before this computer knew of it, so nobody is told of a loss.
        let mut sounds = Sounds::default();
        assert_eq!(back(&mut sounds, calls(CALL, "active", 100), went), None);
        assert!(sounds.wanted().is_empty());
        assert_eq!(words(&sounds).as_deref(), Some(GOING_ON));
    }

    #[test]
    fn a_phone_app_that_just_started_says_later_what_it_has() {
        let none = || json!({ "calls": [] });
        let (mut sounds, went) = talking_here();
        let now = went + Duration::from_secs(2);
        assert_eq!(back(&mut sounds, none(), now), None);
        assert_eq!(sounds.told(calls(CALL, "active", 100), now + Duration::from_secs(3)), None);
        assert_eq!(sounds.wanted(), [CALL], "the same call, and soon enough");

        let (mut sounds, went) = talking_here();
        assert_eq!(back(&mut sounds, none(), went + MOMENT), None);
        let lost = sounds.told(calls(CALL, "active", 100), went + AWAY + MOMENT);
        assert_eq!(lost, Some(Lost { call: CALL.into(), why: AWAY_TOO_LONG }));

        // One dialled from here a moment after the phone connected shows as active from the start.
        let (mut sounds, went) = talking_here();
        assert_eq!(back(&mut sounds, none(), went + MOMENT), None);
        assert!(sounds.asked(true).is_empty());
        assert_eq!(sounds.told(calls("cellular:2", "active", 700), went + 2 * MOMENT), None);
        assert_eq!(sounds.wanted(), ["cellular:2"]);

        // And so does one much later, from here or from the phone.
        let (mut sounds, went) = talking_here();
        assert_eq!(back(&mut sounds, none(), went), None);
        assert_eq!(sounds.told(calls("cellular:2", "active", 700), went + SETTLES + MOMENT), None);
        assert_eq!(sounds.wanted(), ["cellular:2"]);
    }
}
