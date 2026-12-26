//! What the phone stopped lending, as when somebody there tapped Stop or another app took it.
//! Wanted or not, it stays off until it is turned on again, here or there: a program may still
//! ask for it.
//!
//! The phone keeps a Stop that was tapped there too, over restarts of both sides, refuses the
//! device until then, and says so (`hardware/stopped`) each time it connects. Turning the device
//! on here lifts that with `hardware/again`, once the phone is there to hear it.

use std::collections::{HashMap, HashSet};

use orither_link::PeerId;

#[derive(Default)]
pub struct Stops {
    /// With the phone that said so, if one did.
    stopped: HashMap<String, Option<PeerId>>,
    /// Those of them that went to another computer. The phone keeps no Stop for these.
    taken: HashSet<String>,
    /// Turned on here since, which no phone has heard yet.
    again: HashSet<String>,
}

impl Stops {
    pub fn is_stopped(&self, id: &str) -> bool {
        self.stopped.contains_key(id)
    }

    /// The phone ended what it lent, and not a word of why. Returns whether that is news.
    pub fn ended(&mut self, id: &str) -> bool {
        self.again.remove(id);
        let known = self.is_stopped(id);
        if !known {
            self.taken.remove(id);
        }
        self.stopped.entry(id.to_owned()).or_default();
        !known
    }

    /// The phone says that it stopped this, `now` or some time before. Returns whether that is news.
    pub fn told(&mut self, id: &str, phone: PeerId, now: bool) -> bool {
        if now {
            self.again.remove(id);
        } else if self.again.contains(id) {
            // It says so before it has heard that this was turned on again.
            return false;
        }
        self.taken.remove(id);
        self.stopped.insert(id.to_owned(), Some(phone)).is_none()
    }

    /// The phone says that another computer has this now. Returns whether that is news.
    pub fn took(&mut self, id: &str, phone: PeerId) -> bool {
        let news = self.told(id, phone, true);
        self.taken.insert(id.to_owned());
        news
    }

    pub fn is_taken(&self, id: &str) -> bool {
        self.is_stopped(id) && self.taken.contains(id)
    }

    /// A phone that connects says anew what it keeps.
    pub fn connected(&mut self, phone: PeerId) {
        self.stopped.retain(|_, by| *by != Some(phone));
    }

    /// Somebody allowed it again on the phone.
    pub fn resumed(&mut self, id: &str) {
        self.stopped.remove(id);
    }

    pub fn turned(&mut self, id: &str, on: bool) {
        self.stopped.remove(id);
        if on {
            self.again.insert(id.to_owned());
        } else {
            self.again.remove(id);
        }
    }

    /// Whether the phone has yet to hear that this was turned on again.
    pub fn unheard(&self, id: &str) -> bool {
        self.again.contains(id)
    }

    pub fn heard(&mut self, id: &str) {
        self.again.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAMERA: &str = "camera";

    fn phones() -> [PeerId; 2] {
        [
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
        ]
        .map(|id| id.parse().unwrap())
    }

    #[test]
    fn what_was_stopped_is_told_once_in_any_order() {
        let [phone, _] = phones();
        let mut stops = Stops::default();
        assert!(stops.told(CAMERA, phone, true));
        assert!(!stops.ended(CAMERA));
        let mut stops = Stops::default();
        assert!(stops.ended(CAMERA));
        assert!(!stops.told(CAMERA, phone, true));
        assert!(stops.is_stopped(CAMERA) && !stops.is_stopped("microphone"));
    }

    #[test]
    fn what_another_computer_took_is_off_until_it_is_turned_on_here() {
        let [phone, _] = phones();
        let mut stops = Stops::default();
        assert!(stops.took(CAMERA, phone));
        assert!(!stops.ended(CAMERA), "its stream ends, too");
        assert!(stops.is_stopped(CAMERA) && stops.is_taken(CAMERA));
        stops.turned(CAMERA, true);
        assert!(!stops.is_stopped(CAMERA) && !stops.is_taken(CAMERA));
        // Then somebody stops it at the phone.
        assert!(stops.told(CAMERA, phone, true));
        assert!(!stops.is_taken(CAMERA));
        stops.turned(CAMERA, true);
        assert!(stops.took(CAMERA, phone));
        stops.connected(phone);
        assert!(stops.ended(CAMERA));
        assert!(!stops.is_taken(CAMERA));
    }

    #[test]
    fn a_phone_that_keeps_it_says_so_again_and_one_that_does_not_need_not() {
        let [phone, other] = phones();
        let mut stops = Stops::default();
        stops.told(CAMERA, phone, true);
        stops.ended("speaker");
        stops.connected(other);
        assert!(stops.is_stopped(CAMERA));
        stops.connected(phone);
        assert!(!stops.is_stopped(CAMERA) && stops.is_stopped("speaker"));
        assert!(stops.told(CAMERA, phone, false));
        assert!(stops.is_stopped(CAMERA));
        stops.resumed(CAMERA);
        assert!(!stops.is_stopped(CAMERA));
    }

    #[test]
    fn turned_on_while_the_phone_was_away_goes_before_what_it_still_keeps() {
        let [phone, _] = phones();
        let mut stops = Stops::default();
        stops.told(CAMERA, phone, true);
        stops.turned(CAMERA, true);
        stops.connected(phone);
        assert!(!stops.told(CAMERA, phone, false));
        assert!(!stops.is_stopped(CAMERA) && stops.unheard(CAMERA));
        stops.heard(CAMERA);
        assert!(!stops.unheard(CAMERA));
    }

    #[test]
    fn a_later_stop_is_not_lifted_by_an_earlier_switch() {
        let [phone, _] = phones();
        for stop in [|stops: &mut Stops, phone| stops.told(CAMERA, phone, true), |stops: &mut Stops, _| stops.ended(CAMERA)] {
            let mut stops = Stops::default();
            stops.turned(CAMERA, true);
            assert!(stop(&mut stops, phone));
            assert!(stops.is_stopped(CAMERA) && !stops.unheard(CAMERA));
        }
        let mut stops = Stops::default();
        stops.turned(CAMERA, true);
        stops.turned(CAMERA, false);
        assert!(!stops.unheard(CAMERA));
    }
}
