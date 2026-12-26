//! Linking a phone that is plugged in: the keys this device makes for it, and who may use them.
//!
//! A key is for one phone, over a cable, once. The person has allowed this computer on that
//! phone's own screen before adb hands the key over, so nobody has to type or scan anything,
//! and nothing of it ever goes over a network.

use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::Duration,
};

use anyhow::{Result, ensure};
use iroh::endpoint::Connection;
use tokio::time::{Instant, sleep};

use super::Node;
use crate::{
    pairing::{self, Introduction, Mac, TurnedDown, Visit},
    place::Place,
    store::{Peer, PeerId},
};

/// How long a key works. Setup hands it over at once, and the phone links in a second.
const KEY_LIFETIME: Duration = Duration::from_secs(5 * 60);
/// What a cable gets to carry the answer to a wrong proof.
const LAST_WORDS: Duration = Duration::from_millis(200);

/// Every setup that runs, and what they made.
#[derive(Default)]
pub(super) struct Keys {
    setups: HashSet<u64>,
    last_setup: u64,
    /// At most one of a phone's keys works. Those before it are kept for as long as they would
    /// have, so that a phone that still tries one costs the next one nothing.
    made: HashMap<PeerId, Vec<Key>>,
}

struct Key {
    setup: u64,
    mac: Mac,
    ends: Instant,
    works: bool,
}

impl Keys {
    pub(super) fn are_made(&self) -> bool {
        !self.setups.is_empty()
    }

    /// Takes the place of the key that `phone` had.
    fn add(&mut self, phone: PeerId, setup: u64, mac: Mac) {
        let now = Instant::now();
        self.made.retain(|_, keys| {
            keys.retain(|key| key.ends > now);
            !keys.is_empty()
        });
        self.end(&phone);
        self.made.entry(phone).or_default().push(Key { setup, mac, ends: now + KEY_LIFETIME, works: true });
    }

    /// Ends the key of `phone`, and says whether there was one.
    fn end(&mut self, phone: &PeerId) -> bool {
        let key = self.made.get_mut(phone).and_then(|keys| keys.iter_mut().find(|key| key.works));
        key.is_some_and(|key| std::mem::take(&mut key.works))
    }

    /// Checks what the device at the end of a cable, `phone`, claims to know. This happens for
    /// one at a time, so a key that a wrong proof ended is no use to a right one beside it.
    fn judge(&mut self, phone: &PeerId, joiner: &Introduction) -> Result<Mac, TurnedDown> {
        let now = Instant::now();
        let keys = self.made.get(phone).map_or(&[][..], Vec::as_slice);
        // Both ends of a cable use their real identity, so this one can say only who it is.
        let proved = keys.iter().find(|key| joiner.id == *phone && joiner.proves(&key.mac));
        match proved {
            Some(key) if key.works && key.ends > now => Ok(key.mac),
            Some(_) => Err(TurnedDown::NoKey),
            None if keys.iter().any(|key| key.works && key.ends > now) => {
                self.end(phone);
                Err(TurnedDown::WrongKey)
            }
            None => Err(TurnedDown::NoKey),
        }
    }
}

/// When devices were linked. One that turns this one down may have said so before that, or in the
/// middle of it, when only this one had saved the other: such a word means nothing.
#[derive(Default)]
pub(super) struct Links {
    times: HashMap<PeerId, u64>,
    underway: Vec<PeerId>,
}

impl Links {
    /// How often this device was linked with `peer`.
    pub(super) fn with(&self, peer: &PeerId) -> u64 {
        self.times.get(peer).copied().unwrap_or_default()
    }

    pub(super) fn is_underway(&self, peer: &PeerId) -> bool {
        self.underway.contains(peer)
    }

    pub(super) fn saves(&mut self, peer: PeerId) {
        *self.times.entry(peer).or_default() += 1;
    }
}

/// Links this device with another for as long as it lives. The other may save this one at any time until then.
struct Underway<'a>(&'a Mutex<Links>, PeerId);

impl<'a> Underway<'a> {
    fn new(links: &'a Mutex<Links>, peer: PeerId) -> Self {
        links.lock().unwrap().underway.push(peer);
        Self(links, peer)
    }
}

impl Drop for Underway<'_> {
    fn drop(&mut self) {
        let mut links = self.0.lock().unwrap();
        links.saves(self.1);
        // One of them: a device can visit twice at once.
        if let Some(at) = links.underway.iter().position(|peer| *peer == self.1) {
            links.underway.swap_remove(at);
        }
    }
}

/// A setup that links phones over their cables, for as long as this is held. Meanwhile
/// [`Node::add_cable`] also takes a cable to a phone that is not linked.
pub struct Linking {
    node: Node,
    setup: u64,
}

impl Linking {
    /// A key that links `phone`, which has to be at the end of a cable: for [`Node::join`] on
    /// that phone, over a cable, once, within 5 minutes. The one it had before works no longer,
    /// nor does this one after a wrong proof, which also ends the cable. A cable that is pulled
    /// out does not end it.
    ///
    /// Whoever holds it can have that phone link with this computer, so it belongs in no log and
    /// on no command line.
    pub fn key(&self, phone: &PeerId) -> Result<String> {
        ensure!(self.node.has_cable(phone), "this phone is on no cable");
        let key = pairing::random_key();
        self.node.inner.keys.lock().unwrap().add(*phone, self.setup, pairing::mac_of(&key));
        Ok(key)
    }
}

impl Drop for Linking {
    fn drop(&mut self) {
        let mut keys = self.node.inner.keys.lock().unwrap();
        keys.setups.remove(&self.setup);
        for key in keys.made.values_mut().flatten().filter(|key| key.setup == self.setup) {
            key.works = false;
        }
        drop(keys);
        self.node.drop_strangers();
    }
}

impl Node {
    /// Begins to link phones over their cables.
    pub fn start_linking(&self) -> Linking {
        let mut keys = self.inner.keys.lock().unwrap();
        keys.last_setup += 1;
        let setup = keys.last_setup;
        keys.setups.insert(setup);
        Linking { node: self.clone(), setup }
    }

    /// Answers a device on the cable that wants to link.
    pub(super) async fn visit_on_cable(&self, conn: Connection) -> Result<()> {
        let phone = conn.remote_id();
        let (reply, joiner) = pairing::introduced(&conn).await?;
        let judged = self.inner.keys.lock().unwrap().judge(&phone, &joiner);
        let mac = match judged {
            Ok(mac) => mac,
            Err(why) => {
                let ended = if why == TurnedDown::WrongKey { ". Its key ended with that, and it needs another" } else { "" };
                tracing::info!("{} on a cable did not link: {why}{ended}", phone.fmt_short());
                why.hang_up(&conn);
                if why == TurnedDown::WrongKey && self.inner.store.get(&phone).is_none() {
                    sleep(LAST_WORDS).await;
                    self.inner.cable.detach(&phone);
                }
                return Ok(());
            }
        };
        let underway = Underway::new(&self.inner.links, phone);
        // One that is linked already stays so, whatever becomes of this.
        if self.inner.store.get(&phone).is_none() {
            self.inner.unsure.lock().unwrap().insert(phone);
        }
        (self.saver())(phone, joiner.device, Place::default());
        let mut me = Introduction::new(self.id(), &self.inner.device, &mac);
        me.at = self.place();
        let visit = pairing::reply(&conn, reply, me).await;
        drop(underway);
        match visit {
            Visit::Paired => {
                let ended = self.inner.keys.lock().unwrap().end(&phone);
                // Of two visits at once only the first is told of.
                if self.inner.unsure.lock().unwrap().contains(&phone) || ended {
                    self.joined_by(phone)?;
                }
            }
            // It may have saved this device or not, and that shows when the two next meet: it
            // takes the session, or turns it down. Its key works until then, for it to try again.
            Visit::Unsure => {
                self.watch(phone);
                if self.inner.cable.has_link(&phone) {
                    self.use_cable(phone);
                }
            }
        }
        Ok(())
    }

    /// `phone` has used its key, and saved this device.
    pub(super) fn joined_by(&self, phone: PeerId) -> Result<Peer> {
        self.inner.unsure.lock().unwrap().remove(&phone);
        self.inner.keys.lock().unwrap().end(&phone);
        self.welcome(phone)
    }

    /// While nothing links phones, a cable to a device that is not linked leads nowhere.
    fn drop_strangers(&self) {
        if self.inner.keys.lock().unwrap().are_made() {
            return;
        }
        for id in self.inner.cable.linked() {
            if self.inner.store.get(&id).is_none() {
                self.inner.cable.detach(&id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use iroh::{Endpoint, EndpointAddr, TransportAddr, endpoint::presets};
    use tempfile::TempDir;
    use tokio::{
        io::{AsyncReadExt, AsyncWrite, AsyncWriteExt, duplex},
        sync::mpsc,
        time::timeout,
    };

    use super::{super::tests::{introduce, offline_node, until_route}, *};
    use crate::{
        Event, Route, frame,
        nearby::{self, Nearby},
        pairing::Joiner,
        store::{Device, DeviceKind},
    };

    type Events = mpsc::UnboundedReceiver<Event>;

    async fn pair_of(dir: &TempDir) -> ((Node, Events), (Node, Events)) {
        (offline_node("computer", dir).await, offline_node("phone", dir).await)
    }

    async fn end(nodes: impl IntoIterator<Item = Node>) {
        for node in nodes {
            node.shutdown().await;
        }
    }

    /// Plugs a cable in, which breaks as soon as `broken` says so. It is asked before anything
    /// is passed on, with how much the phone has sent by then.
    async fn plug(computer: &Node, phone: &Node, broken: impl Fn(usize) -> bool + Send + Sync + 'static) {
        let (near, inner) = duplex(1 << 16);
        let (far, outer) = duplex(1 << 16);
        tokio::spawn(async move {
            let ((mut from_computer, mut to_computer), (mut from_phone, mut to_phone)) = (tokio::io::split(inner), tokio::io::split(outer));
            let (mut down, mut up, mut sent) = ([0; 4096], [0; 4096], 0);
            loop {
                let (data, to): (&[u8], &mut (dyn AsyncWrite + Send + Unpin)) = tokio::select! {
                    size = from_computer.read(&mut down) => (&down[..size.unwrap_or(0)], &mut to_phone),
                    size = from_phone.read(&mut up) => {
                        sent += size.as_ref().unwrap_or(&0);
                        (&up[..size.unwrap_or(0)], &mut to_computer)
                    }
                };
                if data.is_empty() || broken(sent) || to.write_all(data).await.is_err() {
                    return;
                }
            }
        });
        let (at_computer, at_phone) = tokio::join!(computer.add_cable(near), phone.add_cable(far));
        assert_eq!(at_computer.unwrap(), phone.id());
        assert_eq!(at_phone.unwrap(), computer.id());
    }

    async fn plug_in(computer: &Node, phone: &Node) {
        plug(computer, phone, |_| false).await;
    }

    fn knows(node: &Node, other: &Node) -> bool {
        node.peers().iter().any(|status| status.peer.id == other.id() && status.peer.device == *other.device())
    }

    /// Joins, and waits until the two talk over the cable.
    async fn link_over_cable(computer: &Node, phone: &Node, key: &str) {
        let joined = timeout(Duration::from_secs(20), phone.join(key)).await.expect("joined in time").unwrap();
        assert_eq!(joined.id, computer.id());
        assert!(until_route(computer, &phone.id(), Route::Cable, Duration::from_secs(10)).await, "a session over the cable");
        assert!(until_route(phone, &computer.id(), Route::Cable, Duration::from_secs(10)).await);
        assert!(knows(computer, phone) && knows(phone, computer));
    }

    /// Tries `key` once over the cable of `phone`, and returns what the computer says to it.
    async fn try_key(phone: &Node, computer: &Node, key: &str) -> Result<()> {
        let joiner = Joiner::new(key, phone.device().clone(), phone.saver()).unwrap();
        timeout(Duration::from_secs(5), joiner.redeem(&phone.inner.cable_endpoint, &phone.inner.cable, computer.id())).await?
    }

    async fn turned_down(phone: &Node, computer: &Node, key: &str) -> TurnedDown {
        *try_key(phone, computer, key).await.unwrap_err().downcast_ref().expect("an answer")
    }

    async fn until(what: &str, is: impl Fn() -> bool) {
        let waited = timeout(Duration::from_secs(10), async {
            while !is() {
                sleep(Duration::from_millis(20)).await;
            }
        });
        waited.await.unwrap_or_else(|_| panic!("{what}"));
    }

    fn paired(events: &mut Events) -> usize {
        std::iter::from_fn(|| events.try_recv().ok()).filter(|event| matches!(event, Event::Paired(_))).count()
    }

    #[tokio::test]
    async fn two_devices_link_over_a_cable_with_no_network() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, mut events), (phone, mut phone_events)) = pair_of(&dir).await;
        let linking = computer.start_linking();
        plug_in(&computer, &phone).await;
        let key = linking.key(&phone.id()).unwrap();
        link_over_cable(&computer, &phone, &key).await;
        assert_eq!((paired(&mut events), paired(&mut phone_events)), (1, 1));

        // Linked is linked: the setup may end, and the key is used up.
        drop(linking);
        assert!(computer.has_cable(&phone.id()));
        assert_eq!(turned_down(&phone, &computer, &key).await, TurnedDown::NoKey);
        end([computer, phone]).await;
    }

    /// Links over a cable that breaks when `broken` says so, given what the phone has sent and
    /// whether each of the two, computer and phone, has saved the other. Then over a sound one.
    async fn link_over_a_broken_cable(broken: fn(usize, bool, bool) -> bool) {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, mut events), (phone, _phone_events)) = pair_of(&dir).await;
        let linking = computer.start_linking();
        let (one, two) = (computer.clone(), phone.clone());
        plug(&computer, &phone, move |sent| broken(sent, knows(&one, &two), knows(&two, &one))).await;
        let key = linking.key(&phone.id()).unwrap();
        let again = async {
            until("the first cable broke", || !phone.has_cable(&computer.id()) && !computer.has_cable(&phone.id())).await;
            plug_in(&computer, &phone).await;
        };
        tokio::join!(again, link_over_cable(&computer, &phone, &key));

        // However it went, the computer says once that a phone was linked, and the key is used up.
        assert_eq!(paired(&mut events), 1);
        assert!(!computer.inner.keys.lock().unwrap().end(&phone.id()));
        end([computer, phone]).await;
    }

    #[tokio::test]
    async fn a_cable_pulled_out_in_the_middle_of_linking_loses_nothing() {
        // In the handshake, early and late.
        link_over_a_broken_cable(|sent, _, _| sent > 1300).await;
        link_over_a_broken_cable(|sent, _, _| sent > 3000).await;
        // The computer saved the phone, which never hears of it.
        link_over_a_broken_cable(|_, computer, _| computer).await;
        // Both saved the other, and the phone's goodbye is lost.
        link_over_a_broken_cable(|_, _, phone| phone).await;
    }

    #[tokio::test]
    async fn a_phone_whose_app_restarts_while_linking_uses_the_same_key() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, _events), (phone, phone_events)) = pair_of(&dir).await;
        let linking = computer.start_linking();
        plug(&computer, &phone, |sent| sent > 1300).await;
        let key = linking.key(&phone.id()).unwrap();
        assert!(timeout(Duration::from_secs(1), phone.join(&key)).await.is_err());
        phone.shutdown().await;
        drop((phone, phone_events));

        let (phone, _phone_events) = offline_node("phone", &dir).await;
        plug_in(&computer, &phone).await;
        link_over_cable(&computer, &phone, &key).await;
        end([computer, phone]).await;
    }

    #[tokio::test]
    async fn a_phone_that_vanishes_after_its_proof_is_not_shown_and_can_finish() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, mut events), (phone, _phone_events)) = pair_of(&dir).await;
        let linking = computer.start_linking();
        plug_in(&computer, &phone).await;
        let key = linking.key(&phone.id()).unwrap();
        // It proves the key and is gone before it hears the answer.
        let address = EndpointAddr::new(computer.id()).with_addrs([TransportAddr::Custom(phone.inner.cable.address(&computer.id()))]);
        let conn = phone.inner.cable_endpoint.connect(address, pairing::ALPN).await.unwrap();
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        frame::write(&mut send, &Introduction::new(phone.id(), phone.device(), &pairing::mac_of(&key))).await.unwrap();
        recv.read_u32().await.unwrap();
        assert!(computer.peers().is_empty(), "not shown as linked");
        conn.close(0u32.into(), b"");

        link_over_cable(&computer, &phone, &key).await;
        assert_eq!(paired(&mut events), 1);
        end([computer, phone]).await;
    }

    #[tokio::test]
    async fn a_phone_that_turns_the_computer_down_while_the_two_link_is_not_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, _events), (phone, _phone_events)) = pair_of(&dir).await;
        let id = phone.id();
        let linking = computer.start_linking();
        plug_in(&computer, &phone).await;
        let key = linking.key(&id).unwrap();
        let address = EndpointAddr::new(computer.id()).with_addrs([TransportAddr::Custom(phone.inner.cable.address(&computer.id()))]);
        let conn = phone.inner.cable_endpoint.connect(address, pairing::ALPN).await.unwrap();
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        frame::write(&mut send, &Introduction::new(id, phone.device(), &pairing::mac_of(&key))).await.unwrap();
        recv.read_u32().await.unwrap();

        // The computer has saved the phone, and the phone is slow to save the computer.
        assert!(!computer.forget(id, computer.links_with(&id)));
        assert!(computer.dial_cable(id).await.unwrap_err().is::<super::super::Refused>());
        computer.watch(id);
        sleep(Duration::from_millis(500)).await;
        assert!(knows(&computer, &phone) || computer.inner.unsure.lock().unwrap().contains(&id), "forgotten");
        let since = computer.links_with(&id);
        (phone.saver())(computer.id(), computer.device().clone(), Place::default());
        conn.close(0u32.into(), pairing::PAIRED);
        phone.welcome(computer.id()).unwrap();

        assert!(until_route(&computer, &id, Route::Cable, Duration::from_secs(5)).await, "a session over the cable");
        assert!(knows(&computer, &phone) && knows(&phone, &computer));
        // A word from before that means nothing, and a later one does.
        assert!(!computer.forget(id, since));
        assert!(computer.forget(id, computer.links_with(&id)) && !knows(&computer, &phone));
        end([computer, phone]).await;
    }

    #[tokio::test]
    async fn a_joiner_that_says_nothing_holds_up_nobody() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, _events), (phone, _phone_events)) = pair_of(&dir).await;
        let linking = computer.start_linking();
        plug_in(&computer, &phone).await;
        let key = linking.key(&phone.id()).unwrap();
        let address = || EndpointAddr::new(computer.id()).with_addrs([TransportAddr::Custom(phone.inner.cable.address(&computer.id()))]);
        let quiet = phone.inner.cable_endpoint.connect(address(), pairing::ALPN).await.unwrap();
        let half = phone.inner.cable_endpoint.connect(address(), pairing::ALPN).await.unwrap();
        let (mut send, _recv) = half.open_bi().await.unwrap();
        send.write_all(&[0, 0]).await.unwrap();
        // Nor does one that says nonsense: only a proof read to its end counts.
        let nonsense = phone.inner.cable_endpoint.connect(address(), pairing::ALPN).await.unwrap();
        let (mut send, _recv) = nonsense.open_bi().await.unwrap();
        send.write_all(&[0, 0, 0, 4, b'j', b'u', b'n', b'k']).await.unwrap();

        link_over_cable(&computer, &phone, &key).await;
        assert!(quiet.close_reason().is_none());
        end([computer, phone]).await;
    }

    /// Whatever knocks and does not try the key is no wrong attempt.
    #[tokio::test]
    async fn no_failed_handshake_ends_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, _events), (phone, _phone_events)) = pair_of(&dir).await;
        let linking = computer.start_linking();
        plug_in(&computer, &phone).await;
        let key = linking.key(&phone.id()).unwrap();
        let address = || EndpointAddr::new(computer.id()).with_addrs([TransportAddr::Custom(phone.inner.cable.address(&computer.id()))]);
        for _ in 0..8 {
            // In words that nobody here speaks.
            assert!(phone.inner.cable_endpoint.connect(address(), b"orither/pair/1").await.is_err());
            // Given up in the middle of the handshake.
            let _ = timeout(Duration::from_micros(300), phone.inner.cable_endpoint.connect(address(), pairing::ALPN)).await;
            // Through it, and gone without a word.
            phone.inner.cable_endpoint.connect(address(), pairing::ALPN).await.unwrap().close(0u32.into(), b"");
        }
        link_over_cable(&computer, &phone, &key).await;
        end([computer, phone]).await;
    }

    #[tokio::test]
    async fn a_phone_that_is_turned_down_says_so_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, _events), (phone, _phone_events)) = pair_of(&dir).await;
        let linking = computer.start_linking();
        plug_in(&computer, &phone).await;
        let key = linking.key(&phone.id()).unwrap();
        // The cable ends with that, and setup plugs it in again.
        let again = async {
            until("the cable is let go", || !computer.has_cable(&phone.id()) && !phone.has_cable(&computer.id())).await;
            plug_in(&computer, &phone).await;
        };
        let wrong = pairing::random_key();
        let (refused, ()) = tokio::join!(timeout(Duration::from_secs(5), phone.join(&wrong)), again);
        assert_eq!(refused.expect("long before it would stop looking").unwrap_err().downcast_ref(), Some(&TurnedDown::WrongKey));

        assert_eq!(turned_down(&phone, &computer, &key).await, TurnedDown::NoKey);
        link_over_cable(&computer, &phone, &linking.key(&phone.id()).unwrap()).await;
        end([computer, phone]).await;
    }

    #[tokio::test]
    async fn a_wrong_proof_ends_the_key_and_the_cable_and_another_key_works() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, _events), (phone, _phone_events)) = pair_of(&dir).await;
        let linking = computer.start_linking();
        plug_in(&computer, &phone).await;
        let key = linking.key(&phone.id()).unwrap();
        assert_eq!(turned_down(&phone, &computer, &pairing::random_key()).await, TurnedDown::WrongKey);
        until("the cable is let go", || !computer.has_cable(&phone.id())).await;
        assert!(linking.key(&phone.id()).is_err(), "a key needs a cable");

        until("the phone noticed", || !phone.has_cable(&computer.id())).await;
        plug_in(&computer, &phone).await;
        assert_eq!(turned_down(&phone, &computer, &key).await, TurnedDown::NoKey);
        let key = linking.key(&phone.id()).unwrap();
        link_over_cable(&computer, &phone, &key).await;
        end([computer, phone]).await;
    }

    /// As when the cable was out for a moment, and setup began again while the app still tried
    /// what it had been given before.
    #[tokio::test]
    async fn a_phone_that_still_tries_its_last_key_does_not_spend_the_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, _events), (phone, _phone_events)) = pair_of(&dir).await;
        let first = computer.start_linking();
        plug_in(&computer, &phone).await;
        let old = first.key(&phone.id()).unwrap();
        let newer = first.key(&phone.id()).unwrap();
        assert_ne!(old, newer);
        let second = computer.start_linking();
        drop(first);
        let newest = second.key(&phone.id()).unwrap();
        for key in [&old, &newer] {
            assert_eq!(turned_down(&phone, &computer, key).await, TurnedDown::NoKey);
        }
        link_over_cable(&computer, &phone, &newest).await;
        end([computer, phone]).await;
    }

    #[tokio::test]
    async fn a_key_is_for_the_phone_it_was_made_for() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, _events), (phone, _phone_events)) = pair_of(&dir).await;
        let (other, _other_events) = offline_node("phone on another cable", &dir).await;
        let linking = computer.start_linking();
        plug_in(&computer, &phone).await;
        plug_in(&computer, &other).await;
        let key = linking.key(&phone.id()).unwrap();
        assert_eq!(turned_down(&other, &computer, &key).await, TurnedDown::NoKey);
        // With a key of its own, somebody else's is as wrong as any.
        let its_own = linking.key(&other.id()).unwrap();
        assert_eq!(turned_down(&other, &computer, &key).await, TurnedDown::WrongKey);
        assert!(computer.peers().is_empty() && other.peers().is_empty());

        // None of that touched the phone's.
        link_over_cable(&computer, &phone, &key).await;
        until("the other's cable is let go", || !computer.has_cable(&other.id()) && !other.has_cable(&computer.id())).await;
        plug_in(&computer, &other).await;
        assert_eq!(turned_down(&other, &computer, &its_own).await, TurnedDown::NoKey);
        link_over_cable(&computer, &other, &linking.key(&other.id()).unwrap()).await;
        assert!(computer.session(&phone.id()).is_some());
        end([computer, phone, other]).await;
    }

    #[tokio::test]
    async fn a_joiner_can_speak_only_for_itself() {
        let dir = tempfile::tempdir().unwrap();
        let (computer, _events) = offline_node("computer", &dir).await;
        let id = || iroh::SecretKey::generate().public();
        let (phone, other) = (id(), id());
        let device = Device { name: "phone".into(), kind: DeviceKind::Phone };
        let mut keys = Keys::default();
        let made = |keys: &mut Keys| {
            let mac = pairing::mac_of(&pairing::random_key());
            keys.add(phone, 1, mac);
            mac
        };
        for speaker in [other, computer.id()] {
            let mac = made(&mut keys);
            assert_eq!(keys.judge(&phone, &Introduction::new(speaker, &device, &mac)), Err(TurnedDown::WrongKey));
            // One wrong proof is enough, also for a right one that came at the same time.
            assert_eq!(keys.judge(&phone, &Introduction::new(phone, &device, &mac)), Err(TurnedDown::NoKey));
        }
        let mac = made(&mut keys);
        assert_eq!(keys.judge(&phone, &Introduction::new(phone, &device, &mac)), Ok(mac));
        end([computer]).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_key_ends_after_five_minutes() {
        let phone = iroh::SecretKey::generate().public();
        let device = Device { name: "phone".into(), kind: DeviceKind::Phone };
        let mac = pairing::mac_of(&pairing::random_key());
        let joiner = Introduction::new(phone, &device, &mac);
        let mut keys = Keys::default();
        keys.add(phone, 1, mac);
        tokio::time::advance(KEY_LIFETIME - Duration::from_secs(1)).await;
        assert_eq!(keys.judge(&phone, &joiner), Ok(mac));
        tokio::time::advance(Duration::from_secs(1)).await;
        assert_eq!(keys.judge(&phone, &joiner), Err(TurnedDown::NoKey));
        // It is not kept any longer than that.
        keys.add(iroh::SecretKey::generate().public(), 1, mac);
        assert!(!keys.made.contains_key(&phone));
    }

    #[tokio::test]
    async fn nothing_links_once_the_setup_ended() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, _events), (phone, _phone_events)) = pair_of(&dir).await;
        let (first, second) = (computer.start_linking(), computer.start_linking());
        plug_in(&computer, &phone).await;
        let key = first.key(&phone.id()).unwrap();
        // Another setup goes on, but the key was this one's.
        drop(first);
        assert!(computer.has_cable(&phone.id()));
        assert_eq!(turned_down(&phone, &computer, &key).await, TurnedDown::NoKey);
        assert!(!matches!(timeout(Duration::from_secs(1), phone.join(&key)).await, Ok(Ok(_))));
        assert!(computer.peers().is_empty() && phone.peers().is_empty());

        // Without any, the computer lets go of the stranger and takes no other.
        drop(second);
        assert!(!computer.has_cable(&phone.id()));
        let (near, far) = duplex(1 << 16);
        let (at_computer, _) = tokio::join!(computer.add_cable(near), phone.add_cable(far));
        assert!(at_computer.unwrap_err().to_string().contains("not paired"));
        end([computer, phone]).await;
    }

    #[tokio::test]
    async fn a_key_used_twice_at_once_links_once() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, mut events), (phone, _phone_events)) = pair_of(&dir).await;
        let linking = computer.start_linking();
        plug_in(&computer, &phone).await;
        let key = linking.key(&phone.id()).unwrap();
        let (one, two) = tokio::join!(try_key(&phone, &computer, &key), try_key(&phone, &computer, &key));
        assert!(one.is_ok() || two.is_ok(), "{one:?} {two:?}");
        until("the phone is linked", || knows(&computer, &phone)).await;
        sleep(Duration::from_millis(300)).await;
        assert_eq!((paired(&mut events), computer.peers().len()), (1, 1));
        assert_eq!(turned_down(&phone, &computer, &key).await, TurnedDown::NoKey);
        end([computer, phone]).await;
    }

    #[tokio::test]
    async fn a_phone_that_is_linked_stays_so_whatever_comes_of_linking_it_again() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, mut events), (phone, _phone_events)) = pair_of(&dir).await;
        introduce(&computer, &phone);
        introduce(&phone, &computer);
        plug_in(&computer, &phone).await;
        assert!(until_route(&computer, &phone.id(), Route::Cable, Duration::from_secs(10)).await);
        let session = computer.session(&phone.id()).unwrap();
        paired(&mut events);

        let linking = computer.start_linking();
        linking.key(&phone.id()).unwrap();
        assert_eq!(turned_down(&phone, &computer, &pairing::random_key()).await, TurnedDown::WrongKey);
        sleep(LAST_WORDS * 2).await;
        let key = linking.key(&phone.id()).unwrap();
        try_key(&phone, &computer, &key).await.unwrap();
        until("it is told of", || !computer.inner.keys.lock().unwrap().made.values().flatten().any(|key| key.works)).await;
        drop(linking);

        // The same session all along, and nothing said that would have features forget the phone.
        session.ping().await.unwrap();
        assert!(knows(&computer, &phone) && computer.has_cable(&phone.id()));
        let said: Vec<Event> = std::iter::from_fn(|| events.try_recv().ok()).collect();
        assert!(!said.iter().any(|event| matches!(event, Event::Unpaired(_) | Event::Disconnected(_))));
        end([computer, phone]).await;
    }

    #[tokio::test]
    async fn a_device_that_only_one_of_the_two_forgot_links_again() {
        let dir = tempfile::tempdir().unwrap();
        for forgotten_by_phone in [true, false] {
            let dir = tempfile::tempdir_in(&dir).unwrap();
            let ((computer, _events), (phone, _phone_events)) = pair_of(&dir).await;
            if forgotten_by_phone { introduce(&computer, &phone) } else { introduce(&phone, &computer) }
            let linking = computer.start_linking();
            plug_in(&computer, &phone).await;
            link_over_cable(&computer, &phone, &linking.key(&phone.id()).unwrap()).await;
            end([computer, phone]).await;
        }
    }

    #[tokio::test]
    async fn a_phone_linked_to_one_computer_links_to_another() {
        let dir = tempfile::tempdir().unwrap();
        let ((first, _events), (phone, _phone_events)) = pair_of(&dir).await;
        let (second, _second_events) = offline_node("second computer", &dir).await;
        for computer in [&first, &second] {
            let linking = computer.start_linking();
            plug_in(computer, &phone).await;
            link_over_cable(computer, &phone, &linking.key(&phone.id()).unwrap()).await;
        }
        assert!(phone.session(&first.id()).is_some_and(|session| session.on_cable()));
        assert_eq!(phone.peers().len(), 2);
        end([first, second, phone]).await;
    }

    /// The network's endpoint is one for every way: the own network, the internet, relays and
    /// Bluetooth. It does not know the words that link two devices, so a key leads nowhere there.
    #[tokio::test]
    async fn a_key_is_worth_nothing_off_the_cable() {
        let dir = tempfile::tempdir().unwrap();
        let ((computer, _events), (phone, _phone_events)) = pair_of(&dir).await;
        introduce(&computer, &phone);
        introduce(&phone, &computer);
        let linking = computer.start_linking();
        plug_in(&computer, &phone).await;
        let key = linking.key(&phone.id()).unwrap();
        let (near, far) = duplex(1 << 16);
        let (joined, _) = tokio::join!(computer.add_nearby(near), phone.add_nearby(far));
        joined.unwrap();

        let joiner = Joiner::new(&key, phone.device().clone(), phone.saver()).unwrap();
        let network = phone.endpoint().unwrap();
        let refused = timeout(Duration::from_secs(5), joiner.redeem(&network, &phone.inner.network.nearby, computer.id())).await;
        let error = format!("{:#}", refused.expect("an answer").unwrap_err());
        assert!(error.contains("any known protocol"), "{error}");
        assert!(computer.inner.keys.lock().unwrap().end(&phone.id()), "the key was not even heard");
        end([computer, phone]).await;
    }

    /// Something on the phone's port that knows no key and says back what the phone says.
    #[tokio::test]
    async fn a_phone_does_not_link_to_its_own_words() {
        let dir = tempfile::tempdir().unwrap();
        let (phone, _phone_events) = offline_node("phone", &dir).await;
        let secret = iroh::SecretKey::generate();
        let id = secret.public();
        let cable = std::sync::Arc::new(Nearby::new(&id, nearby::Kind::Cable));
        let mirror = Endpoint::builder(presets::Minimal)
            .secret_key(secret)
            .alpns(vec![pairing::ALPN.to_vec()])
            .clear_ip_transports()
            .clear_relay_transports()
            .add_custom_transport(cable.clone())
            .bind()
            .await
            .unwrap();
        let (mut near, far) = duplex(1 << 16);
        let (_, taken) = tokio::join!(nearby::introduce(&mut near, id), phone.add_cable(far));
        cable.attach(&taken.map(|_| phone.id()).unwrap(), near);

        let joiner = Joiner::new(&pairing::random_key(), phone.device().clone(), phone.saver()).unwrap();
        let mirroring = async {
            let conn = mirror.accept().await.unwrap().await.unwrap();
            let (mut send, mut recv) = conn.accept_bi().await.unwrap();
            let mut words = vec![0; 4096];
            let size = recv.read(&mut words).await.unwrap().unwrap();
            send.write_all(&words[..size]).await.unwrap();
            conn.closed().await;
        };
        let (joined, ()) = timeout(Duration::from_secs(5), async {
            tokio::join!(joiner.redeem(&phone.inner.cable_endpoint, &phone.inner.cable, id), mirroring)
        })
        .await
        .unwrap();
        assert!(joined.unwrap_err().is::<TurnedDown>());
        assert!(phone.peers().is_empty());
        mirror.close().await;
        end([phone]).await;
    }
}
