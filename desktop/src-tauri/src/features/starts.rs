//! What phones asked this computer to start, a second screen or its own screens, and took back.
//!
//! The desktop may ask the person for two minutes, and a phone that leaves meanwhile has no session
//! to name. So each start carries a number that the phone makes anew (`request`), and its stop names
//! that as well. The stop may even come before the start, as a notice and a call go their own ways.

use std::collections::{HashMap, VecDeque};

use orither_link::PeerId;
use serde_json::Value;

/// How many starts of each phone are remembered.
const KEPT: usize = 16;

/// Each phone's starts, the newest last, and whether it took them back.
#[derive(Default)]
pub struct Starts(HashMap<PeerId, VecDeque<(u64, bool)>>);

/// The number of a start, or of the start that a stop is about.
pub fn request(body: &Value) -> Option<u64> {
    body["request"].as_u64()
}

impl Starts {
    /// A phone asks for a start. Says whether it still wants it.
    pub fn ask(&mut self, peer: &PeerId, request: Option<u64>) -> bool {
        let Some(request) = request else { return true };
        if self.at(peer, request).is_none() {
            self.push(peer, (request, false));
        }
        self.wants(peer, Some(request))
    }

    /// Whether the phone waits for this start: it neither took it back nor asked again since.
    pub fn wants(&self, peer: &PeerId, request: Option<u64>) -> bool {
        let newest = self.0.get(peer).and_then(|starts| starts.iter().rev().find(|(_, back)| !back));
        request.is_none_or(|request| newest.is_some_and(|(newest, _)| *newest == request))
    }

    /// A phone's `stop`: the start it names is wanted no more.
    pub fn take_back(&mut self, peer: &PeerId, stop: &Value) {
        let Some(request) = request(stop) else { return };
        match self.at(peer, request) {
            Some(at) => {
                if let Some(starts) = self.0.get_mut(peer) {
                    starts[at].1 = true;
                }
            }
            None => self.push(peer, (request, true)),
        }
    }

    /// Whether `stop` ends the phone's session `id`, which it asked for last with `asked`: it names either
    /// of them. One for an earlier start than that comes late, and the phone is back in the session since.
    pub fn ends(&self, peer: &PeerId, stop: &Value, id: u64, asked: Option<u64>) -> bool {
        let named = stop["session"].as_u64() == Some(id);
        match (request(stop), asked) {
            (Some(stopped), Some(asked)) if stopped != asked => {
                named && !matches!((self.at(peer, stopped), self.at(peer, asked)), (Some(stopped), Some(asked)) if stopped < asked)
            }
            (Some(_), Some(_)) => true,
            _ => named,
        }
    }

    fn at(&self, peer: &PeerId, request: u64) -> Option<usize> {
        self.0.get(peer)?.iter().position(|(kept, _)| *kept == request)
    }

    fn push(&mut self, peer: &PeerId, start: (u64, bool)) {
        let starts = self.0.entry(*peer).or_default();
        starts.push_back(start);
        starts.drain(..starts.len().saturating_sub(KEPT));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const PHONE: &str = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
    const OTHER: &str = "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c";

    fn asked() -> (Starts, PeerId) {
        (Starts::default(), PHONE.parse().unwrap())
    }

    #[test]
    fn a_start_taken_back_while_the_desktop_asks_is_not_wanted_when_it_answers() {
        let (mut starts, phone) = asked();
        assert!(starts.ask(&phone, Some(7)));
        starts.take_back(&phone, &json!({ "request": 7 }));
        assert!(!starts.wants(&phone, Some(7)));
    }

    #[test]
    fn a_stop_that_overtakes_its_start_counts() {
        let (mut starts, phone) = asked();
        starts.take_back(&phone, &json!({ "request": 7 }));
        assert!(!starts.ask(&phone, Some(7)));
        assert!(starts.ask(&phone, Some(8)));
    }

    #[test]
    fn left_and_opened_again_at_once_only_the_newer_start_is_wanted() {
        let (mut starts, phone) = asked();
        starts.ask(&phone, Some(7));
        assert!(starts.ask(&phone, Some(8)));
        // The first one's stop comes last of all.
        starts.take_back(&phone, &json!({ "request": 7 }));
        assert!(!starts.wants(&phone, Some(7)));
        assert!(starts.wants(&phone, Some(8)));
    }

    #[test]
    fn a_late_stop_does_not_end_the_session_that_a_newer_start_got_back() {
        let (mut starts, phone) = asked();
        starts.ask(&phone, Some(7));
        starts.ask(&phone, Some(8));
        let late = json!({ "session": 3, "request": 7 });
        starts.take_back(&phone, &late);
        assert!(!starts.ends(&phone, &late, 3, Some(8)));
        for stop in [json!({ "session": 3, "request": 8 }), json!({ "request": 8 }), json!({ "session": 3 })] {
            assert!(starts.ends(&phone, &stop, 3, Some(8)), "{stop}");
        }
        // The phone leaves as it asks once more, and that start is still on its way.
        assert!(starts.ends(&phone, &json!({ "session": 3, "request": 9 }), 3, Some(8)));
    }

    #[test]
    fn a_phone_without_numbers_stops_a_session_by_its_name_alone() {
        let (mut starts, phone) = asked();
        assert!(starts.ask(&phone, None) && starts.wants(&phone, None));
        starts.take_back(&phone, &json!({ "session": 3 }));
        assert!(starts.wants(&phone, None));
        assert!(starts.ends(&phone, &json!({ "session": 3 }), 3, None));
        assert!(!starts.ends(&phone, &json!({ "session": 4 }), 3, None));
        assert!(!starts.ends(&phone, &json!({}), 3, None));
    }

    #[test]
    fn one_phone_takes_nothing_back_for_another_and_only_the_newest_are_kept() {
        let ((mut starts, phone), other) = (asked(), OTHER.parse().unwrap());
        starts.ask(&other, Some(7));
        for request in 0..100 {
            starts.take_back(&phone, &json!({ "request": request }));
        }
        assert!(starts.wants(&other, Some(7)));
        assert_eq!(starts.0[&phone].len(), KEPT);
        assert!(!starts.ask(&phone, Some(99)));
    }
}
