//! Whether two links are to one and the same phone.
//!
//! Orither removed from a phone and put back has a new key, and to the link that is another phone. So
//! the computer keeps a mark of each phone that was linked while its cable was in, or has its cable in
//! later: a hash of its serial number together with the number Android makes up at a phone's first
//! start. Neither is enough alone, since some makers give a whole model one serial number. A phone
//! that was reset has another mark, and so has a second person's Orither on one phone none at all: a
//! link too many can be unlinked by hand, two phones made one cannot be told apart again.

use std::collections::HashMap;

use anyhow::Result;
use orither_link::{Peer, PeerId, PeerStatus};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::read::shell;
use crate::{
    features::{Phone, cable},
    preferences,
};

/// The marks of the linked phones, by the link's id for each.
const MARKS: &str = "phone-marks";
const ASK: &str = "settings get --user 0 secure android_id; dumpsys package dev.orither | grep installed=";

/// Which phone it is. Nothing of the phone can be read from it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(transparent)]
pub struct Mark(String);

impl Mark {
    fn of(serial: &str, android: &str) -> Option<Self> {
        let is_a_number = (8..=16).contains(&android.len()) && android.chars().all(|sign| sign.is_ascii_hexdigit());
        let made_up = android.trim_matches('0').is_empty();
        if serial.is_empty() || !is_a_number || made_up {
            return None;
        }
        let digest = Sha256::digest(format!("{}\n{}", serial.to_lowercase(), android.to_lowercase()));
        Some(Self(digest.iter().map(|byte| format!("{byte:02x}")).collect()))
    }
}

/// What a phone on a cable says of itself.
#[derive(Debug, PartialEq)]
struct Who {
    /// None where it cannot be told for certain whose Orither is meant.
    mark: Option<Mark>,
    has_orither: bool,
}

impl Who {
    async fn ask(serial: &str) -> Result<Self> {
        Ok(Self::from(serial, &shell(serial, ASK).await?))
    }

    /// `User 0: ceDataInode=… installed=true hidden=false … notLaunched=false …`, one line for each
    /// person the phone has a place for, a work profile among them.
    fn from(serial: &str, said: &str) -> Self {
        let android = said.lines().next().unwrap_or_default().trim();
        let users: Vec<(&str, bool, bool)> = said
            .lines()
            .filter_map(|line| line.trim().strip_prefix("User ")?.split_once(':'))
            .map(|(user, state)| (user, state.contains(" installed=true"), state.contains(" notLaunched=false")))
            .collect();
        // Each has a key of its own, and which of them took the cable is not known.
        let somebody_elses = users.iter().any(|(user, installed, launched)| *user != "0" && *installed && *launched);
        Self {
            mark: Mark::of(serial, android).filter(|_| !somebody_elses),
            has_orither: users.iter().any(|(user, installed, _)| *user == "0" && *installed),
        }
    }
}

/// The marks of the linked phones, and who was asked for one.
pub struct Marks {
    known: HashMap<String, Mark>,
    /// The phones on the cables that were asked, by serial, so that none is asked twice.
    asked: HashMap<String, PeerId>,
}

impl Marks {
    pub fn read(phone: &Phone) -> Self {
        Self { known: preferences::read(&phone.app, MARKS).unwrap_or_default(), asked: HashMap::new() }
    }

    /// The linked phones on the cables that have no mark yet and were not asked for one.
    pub fn take_unasked(&mut self, ends: &HashMap<String, PeerId>, peers: &[PeerStatus]) -> Vec<(String, PeerId)> {
        self.asked.retain(|serial, peer| ends.get(serial) == Some(peer));
        let lacks = |peer: &PeerId| peers.iter().any(|status| status.peer.id == *peer) && !self.known.contains_key(&peer.to_string());
        let new: Vec<(String, PeerId)> =
            ends.iter().filter(|(serial, peer)| lacks(peer) && !self.asked.contains_key(*serial)).map(|(serial, peer)| (serial.clone(), *peer)).collect();
        self.asked.extend(new.iter().cloned());
        new
    }

    /// Whoever could not answer is asked again.
    pub fn ask_again(&mut self, serial: &str) {
        self.asked.remove(serial);
    }

    pub fn learn(&mut self, phone: &Phone, peer: &PeerId, mark: Mark) {
        self.known.insert(peer.to_string(), mark);
        preferences::write(&phone.app, MARKS, &self.known);
    }

    pub fn forget(&mut self, phone: &Phone, peer: &PeerId) {
        if self.known.remove(&peer.to_string()).is_some() {
            preferences::write(&phone.app, MARKS, &self.known);
        }
    }

    /// Nothing is kept of a phone that was unlinked. Returns whether there was anything.
    fn keep_only(&mut self, peers: &[PeerStatus]) -> bool {
        let before = self.known.len();
        self.known.retain(|id, _| peers.iter().any(|status| status.peer.id.to_string() == *id));
        self.known.len() < before
    }

    pub fn forget_unlinked(&mut self, phone: &Phone, peers: &[PeerStatus]) {
        if self.keep_only(peers) {
            preferences::write(&phone.app, MARKS, &self.known);
        }
    }

    /// The links that a newer one to the same phone has taken the place of, each with that one. The
    /// newer one is connected and the older one is not: of two links, that alone tells which is alive
    /// also when this computer's clock was set back between them.
    pub fn replaced(&self, peers: &[PeerStatus]) -> Vec<(PeerId, Peer)> {
        let mark = |status: &PeerStatus| self.known.get(&status.peer.id.to_string());
        let newer = |old: &PeerStatus| {
            let same = |new: &&PeerStatus| new.online && new.peer.paired_at > old.peer.paired_at && mark(new) == mark(old);
            peers.iter().filter(same).max_by_key(|new| new.peer.paired_at)
        };
        peers.iter().filter(|old| !old.online && mark(old).is_some()).filter_map(|old| Some((old.peer.id, newer(old)?.peer.clone()))).collect()
    }
}

/// Asks the phone that adb knows as `serial`, at whose end of the cable is `peer`, for its mark.
pub async fn mark(serial: &str, peer: &PeerId) -> Result<Option<Mark>> {
    let who = Who::ask(serial).await?;
    // Another phone may have been plugged in while this one was asked.
    let still = cable::ends().borrow().get(serial) == Some(peer);
    Ok(who.mark.filter(|_| still && who.has_orither))
}

/// Whether a linked phone is on a cable now and Orither is not on it any more. Without its cable, or
/// where it cannot be told for certain which phone it is, that is not known, and this is false.
pub async fn is_gone(phone: &Phone, peer: &PeerId) -> bool {
    if phone.node.session(peer).is_some() {
        return false;
    }
    let marks: HashMap<String, Mark> = preferences::read(&phone.app, MARKS).unwrap_or_default();
    let Some(mark) = marks.get(&peer.to_string()) else { return false };
    let ends = cable::ends().borrow().clone();
    for serial in cable::plugged().into_iter().filter(|serial| !ends.contains_key(serial)) {
        match Who::ask(&serial).await {
            Ok(who) if who.mark.as_ref() == Some(mark) => return !who.has_orither,
            Ok(_) => {}
            Err(err) => tracing::debug!("asking a phone on the cable whether it has Orither: {err:#}"),
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use orither_link::{Device, DeviceKind};

    use super::*;

    const ANDROID: &str = "3f1c9a5be2d47086";

    fn mark(serial: &str, android: &str) -> Mark {
        Mark::of(serial, android).unwrap()
    }

    fn id(number: u8) -> PeerId {
        let ids = [
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
            "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025",
        ];
        ids[usize::from(number)].parse().unwrap()
    }

    fn link(number: u8, paired_at: u64, online: bool) -> PeerStatus {
        let device = Device { name: "Google phone".into(), kind: DeviceKind::Phone };
        PeerStatus { peer: Peer { id: id(number), device, paired_at }, online, route: None }
    }

    fn marks(known: &[(u8, Mark)]) -> Marks {
        Marks { known: known.iter().map(|(number, mark)| (id(*number).to_string(), mark.clone())).collect(), asked: HashMap::new() }
    }

    fn replaced(marks: &Marks, peers: &[PeerStatus]) -> Vec<(PeerId, PeerId)> {
        marks.replaced(peers).into_iter().map(|(old, new)| (old, new.id)).collect()
    }

    #[test]
    fn a_new_link_to_the_same_phone_takes_the_old_ones_place() {
        let same = mark("18a0c3f2", ANDROID);
        let marks = marks(&[(0, same.clone()), (1, same)]);
        assert_eq!(replaced(&marks, &[link(0, 100, false), link(1, 200, true)]), [(id(0), id(1))]);
        // Whichever comes first in the list.
        assert_eq!(replaced(&marks, &[link(1, 200, true), link(0, 100, false)]), [(id(0), id(1))]);
    }

    #[test]
    fn two_phones_of_one_model_stay_two() {
        // Some makers give a whole model one serial number, and a copied system one number of Android's.
        for (one, other) in [
            (mark("18a0c3f2", ANDROID), mark("4b1e9e01", "90ab12cd34ef5678")),
            (mark("0123456789ABCDEF", ANDROID), mark("0123456789ABCDEF", "90ab12cd34ef5678")),
            (mark("18a0c3f2", ANDROID), mark("4b1e9e01", ANDROID)),
        ] {
            assert_eq!(replaced(&marks(&[(0, one), (1, other)]), &[link(0, 100, false), link(1, 200, true)]), []);
        }
    }

    #[test]
    fn a_link_from_before_the_marks_stays() {
        let peers = [link(0, 100, false), link(1, 200, true)];
        assert_eq!(replaced(&marks(&[(1, mark("18a0c3f2", ANDROID))]), &peers), []);
        assert_eq!(replaced(&marks(&[(0, mark("18a0c3f2", ANDROID))]), &peers), []);
        // Two unknown ones are not the same either.
        assert_eq!(replaced(&marks(&[]), &peers), []);
    }

    #[test]
    fn only_a_link_that_is_dead_goes_and_only_for_a_newer_one() {
        let same = mark("18a0c3f2", ANDROID);
        let marks = marks(&[(0, same.clone()), (1, same.clone()), (2, same)]);
        // The old one's connection takes a moment to end.
        assert_eq!(replaced(&marks, &[link(0, 100, true), link(1, 200, true)]), []);
        // Its cable was pulled right after linking: the old one still seems to be there.
        assert_eq!(replaced(&marks, &[link(0, 100, true), link(1, 200, false)]), []);
        assert_eq!(replaced(&marks, &[link(0, 100, false), link(1, 200, false)]), []);
        assert_eq!(replaced(&marks, &[link(0, 100, false), link(1, 200, false), link(2, 300, true)]), [(id(0), id(2)), (id(1), id(2))]);
    }

    #[test]
    fn a_phone_says_who_it_is_and_whether_it_has_orither() {
        let user = |number: u32, installed: bool, not_launched: bool| {
            format!("    User {number}: ceDataInode=131 installed={installed} hidden=false suspended=false stopped=false notLaunched={not_launched} enabled=0 instant=false\n")
        };
        let who = |users: &str| Who::from("18a0c3f2", &format!("{ANDROID}\n{users}"));
        let known = Some(mark("18A0C3F2", ANDROID));
        assert_eq!(who(&user(0, true, false)), Who { mark: known.clone(), has_orither: true });
        // Removed: Android knows nothing of it, or keeps its data.
        assert_eq!(who(""), Who { mark: known.clone(), has_orither: false });
        assert_eq!(who(&user(0, false, true)), Who { mark: known.clone(), has_orither: false });
        // adb installs for everybody on the phone. Only one that was opened has a key.
        assert_eq!(who(&(user(0, true, false) + &user(10, true, true))).mark, known);
        assert_eq!(who(&(user(0, true, false) + &user(10, true, false))).mark, None);
        assert_eq!(who(&(user(0, false, true) + &user(10, true, true))), Who { mark: known, has_orither: false });
    }

    #[test]
    fn a_phone_that_does_not_say_its_number_has_no_mark() {
        for said in ["", "null", "0000000000000000", "Error: no such user", "3f1c9a5be2d47086ff"] {
            assert_eq!(Mark::of("18a0c3f2", said), None, "{said}");
        }
        assert_eq!(Mark::of("", ANDROID), None);
        let mark = mark("18a0c3f2", ANDROID);
        assert!(!mark.0.contains("18a0c3f2") && !mark.0.contains(ANDROID));
    }

    #[test]
    fn an_unlinked_phone_leaves_no_mark() {
        let mut marks = marks(&[(0, mark("18a0c3f2", ANDROID)), (1, mark("4b1e9e01", ANDROID))]);
        assert!(!marks.keep_only(&[link(0, 100, false), link(1, 200, true)]));
        assert!(marks.keep_only(&[link(1, 200, true)]));
        assert_eq!(marks.known.into_keys().collect::<Vec<_>>(), [id(1).to_string()]);
    }

    #[test]
    fn a_phone_is_asked_once_for_each_time_its_cable_is_in() {
        let peers = [link(0, 100, true)];
        let on = |peer: u8| HashMap::from([("18a0c3f2".to_owned(), id(peer))]);
        let mut marks = marks(&[]);
        // Somebody who is not linked is not asked.
        assert_eq!(marks.take_unasked(&on(1), &peers), []);
        assert_eq!(marks.take_unasked(&on(0), &peers), [("18a0c3f2".to_owned(), id(0))]);
        assert_eq!(marks.take_unasked(&on(0), &peers), []);
        assert_eq!(marks.take_unasked(&HashMap::new(), &peers), []);
        assert_eq!(marks.take_unasked(&on(0), &peers).len(), 1);
        marks.ask_again("18a0c3f2");
        assert_eq!(marks.take_unasked(&on(0), &peers).len(), 1);
        marks.ask_again("18a0c3f2");
        marks.known.insert(id(0).to_string(), mark("18a0c3f2", ANDROID));
        assert_eq!(marks.take_unasked(&on(0), &peers), []);
    }
}
