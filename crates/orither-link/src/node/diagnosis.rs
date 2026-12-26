//! Why a linked device does not answer, as far as this one can tell.
//!
//! Every reason is given only when it is certain. What this device cannot know, such as
//! whether the other one is asleep or on no network, it does not guess at.

use std::{io, time::Duration};

use iroh::TransportAddr;
use n0_future::{FuturesUnordered, StreamExt, join_all};
use serde::Serialize;
use tokio::{
    net::{TcpStream, lookup_host},
    time::{Instant, sleep, timeout, timeout_at},
};

use super::{Node, network::way_out};
use crate::{
    adapters::{adapters, shared_addresses},
    frame::PROTOCOL,
    place,
    route::Route,
    session::Session,
    store::PeerId,
};

/// The person waits for the answer. Whoever is there answers in less, over a slow relay too.
const ANSWERS_WITHIN: Duration = Duration::from_millis(2500);
const LOOK_EVERY: Duration = Duration::from_millis(50);
/// The service that iroh asks where a device is, which runs apart from the relays.
const LOOKUP: &str = "dns.iroh.link";

/// The ids go to the apps' screens, which word them, so they stay as they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// Connected without a server between the two.
    Fine,
    /// Connected over a server although both are on one network, whose router or a firewall
    /// keeps them apart.
    KeptApart,
    /// Connected over a server, for whatever reason.
    Indirect,
    /// This device is on no network.
    NoNetwork,
    /// It is on one, and nothing beyond that answers.
    NoInternet,
    /// The internet answers, and none of the relays does.
    NoServers,
    /// The other device answered, and the two versions of Orither cannot talk.
    Versions,
    /// This device is online and its relay answers. The other one does not.
    NoAnswer,
    NotKnown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Diagnosis {
    pub reason: Reason,
    /// Whether the two are connected.
    pub ok: bool,
    /// With [`Reason::Versions`], whose Orither is the older one and has to be updated.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub older: Option<Side>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    This,
    Other,
}

impl From<Reason> for Diagnosis {
    fn from(reason: Reason) -> Self {
        Self { reason, ok: matches!(reason, Reason::Fine | Reason::KeptApart | Reason::Indirect), older: None }
    }
}

/// What a server on the internet said to a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Heard {
    Answer,
    /// Its name was found, which a router can still know while its line is dead.
    Silence,
    /// Not even its name was found, or the system knows no way there.
    NoWay,
}

/// What this device sees of the internet when the other one does not answer.
#[derive(Clone, Debug)]
struct Outside {
    on_a_network: bool,
    /// The endpoint is connected to its relay, which proved who it is.
    has_relay: bool,
    relays: Vec<Heard>,
    lookup: Heard,
}

impl Outside {
    fn reason(&self) -> Reason {
        let nothing = |heard: &Heard| *heard == Heard::NoWay;
        match self {
            // A page to sign in at answers in everybody's place, so an answer alone says little. And
            // the relay alone may have been lost a moment ago.
            Self { relays, has_relay, .. } if relays.contains(&Heard::Answer) => {
                if *has_relay { Reason::NoAnswer } else { Reason::NotKnown }
            }
            Self { on_a_network: false, .. } => Reason::NoNetwork,
            Self { lookup: Heard::Answer, .. } => Reason::NoServers,
            Self { relays, lookup, .. } if relays.iter().all(nothing) && nothing(lookup) => Reason::NoInternet,
            _ => Reason::NotKnown,
        }
    }
}

impl Node {
    /// Tries once more to reach `peer`, and says what stands in the way. Takes 3 seconds at most.
    pub async fn diagnose(&self, peer: &PeerId) -> Diagnosis {
        let node = self.clone();
        // Beside the wait for the device, which seldom needs it.
        let outside = tokio::spawn(async move { node.outside().await });
        // What it said before may be long ago.
        self.inner.other_versions.lock().unwrap().remove(peer);
        if let Ok(session) = timeout(ANSWERS_WITHIN, self.hears_from(peer)).await {
            outside.abort();
            return self.on_its_way(&session).into();
        }
        let spoken = self.inner.other_versions.lock().unwrap().get(peer).copied();
        if let Some(theirs) = spoken {
            outside.abort();
            let older = if theirs > PROTOCOL { Side::This } else { Side::Other };
            return Diagnosis { older: Some(older), ..Reason::Versions.into() };
        }
        let has_relay = self.inner.network.has_relay();
        outside.await.map_or(Reason::NotKnown, |outside| Outside { has_relay, ..outside }.reason()).into()
    }

    /// Waits for an answer of `peer`, over the session there is or another.
    async fn hears_from(&self, peer: &PeerId) -> Session {
        if self.session(peer).is_none() {
            self.reach_again();
        }
        loop {
            if let Some(session) = self.session(peer)
                && session.ping().await.is_ok()
            {
                return session;
            }
            sleep(LOOK_EVERY).await;
        }
    }

    fn on_its_way(&self, session: &Session) -> Reason {
        if session.route() != Route::Relay {
            return Reason::Fine;
        }
        let theirs = self.inner.store.place(&session.peer());
        if self.place().is_on_one_network_with(&theirs) { Reason::KeptApart } else { Reason::Indirect }
    }

    async fn outside(&self) -> Outside {
        let unasked = Outside { on_a_network: true, has_relay: false, relays: Vec::new(), lookup: Heard::Silence };
        if self.inner.network.offline {
            return unasked;
        }
        let hosts: Vec<String> = place::every_relay()
            .filter_map(|relay| match relay {
                TransportAddr::Relay(url) => url.host_str().map(|host| host.trim_end_matches('.').to_owned()),
                _ => None,
            })
            .collect();
        let asked = join_all(hosts.iter().map(|host| hears(host)));
        let (relays, lookup) = tokio::join!(asked, hears(LOOKUP));
        let on_a_network = way_out().is_some() || !shared_addresses(&adapters()).is_empty();
        Outside { on_a_network, relays, lookup, ..unasked }
    }
}

/// Whether the server called `host` takes a connection, at any of its addresses.
async fn hears(host: &str) -> Heard {
    let until = Instant::now() + ANSWERS_WITHIN;
    let Ok(Ok(addresses)) = timeout_at(until, lookup_host((host, 443))).await else { return Heard::NoWay };
    // All at once: a network can promise IPv6 and drop it without a word.
    let mut tries: FuturesUnordered<_> = addresses.map(TcpStream::connect).collect();
    let mut heard = Heard::NoWay;
    loop {
        match timeout_at(until, tries.next()).await {
            Ok(Some(Ok(_))) => return Heard::Answer,
            Ok(Some(Err(err))) if matches!(err.kind(), io::ErrorKind::NetworkUnreachable | io::ErrorKind::HostUnreachable) => {}
            Ok(Some(Err(_))) => heard = Heard::Silence,
            Ok(None) => return heard,
            Err(_) => return Heard::Silence,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use iroh::{Endpoint, SecretKey, endpoint::presets};
    use serde_json::json;
    use tokio::io::duplex;

    use super::{
        super::{
            ALPN,
            tests::{introduce, offline_node, until_route},
        },
        *,
    };
    use crate::{
        frame::{self, Frame},
        nearby::{self, Kind, Nearby},
        store::{Device, DeviceKind, Peer},
    };

    fn online() -> Outside {
        Outside { on_a_network: true, has_relay: true, relays: vec![Heard::Answer; 4], lookup: Heard::Answer }
    }

    #[test]
    fn only_what_is_certain_is_said() {
        use Heard::*;
        let away = Outside { has_relay: false, relays: vec![Silence; 4], ..online() };
        let cases = [
            (online(), Reason::NoAnswer),
            // The relay answers over what some computers do not count as a network, such as a VPN alone.
            (Outside { on_a_network: false, ..online() }, Reason::NoAnswer),
            (away.clone(), Reason::NoServers),
            (Outside { relays: vec![NoWay; 4], ..away.clone() }, Reason::NoServers),
            (Outside { relays: vec![NoWay; 4], lookup: NoWay, ..away.clone() }, Reason::NoInternet),
            (Outside { on_a_network: false, relays: vec![NoWay; 4], lookup: NoWay, ..away.clone() }, Reason::NoNetwork),
            // The Wi-Fi went a moment ago, and the endpoint has not noticed.
            (Outside { on_a_network: false, relays: vec![NoWay; 4], lookup: NoWay, ..online() }, Reason::NoNetwork),
            (Outside { relays: vec![Silence; 4], lookup: Silence, ..online() }, Reason::NotKnown),
            // A firewall that lets nothing out but a proxy, or a dead line behind a router that
            // remembers names.
            (Outside { lookup: Silence, ..away.clone() }, Reason::NotKnown),
            (Outside { relays: vec![NoWay, NoWay, NoWay, Silence], lookup: NoWay, ..away.clone() }, Reason::NotKnown),
            // A page to sign in at, or an endpoint that is only starting.
            (Outside { relays: vec![Answer; 4], ..away }, Reason::NotKnown),
        ];
        for (outside, reason) in cases {
            assert_eq!(outside.reason(), reason, "{outside:?}");
        }
    }

    #[test]
    fn reasons_go_to_the_screens_by_their_ids() {
        let ids = [
            (Reason::Fine, "fine", true),
            (Reason::KeptApart, "kept_apart", true),
            (Reason::Indirect, "indirect", true),
            (Reason::NoNetwork, "no_network", false),
            (Reason::NoInternet, "no_internet", false),
            (Reason::NoServers, "no_servers", false),
            (Reason::Versions, "versions", false),
            (Reason::NoAnswer, "no_answer", false),
            (Reason::NotKnown, "not_known", false),
        ];
        for (reason, id, ok) in ids {
            assert_eq!(serde_json::to_value(Diagnosis::from(reason)).unwrap(), json!({ "reason": id, "ok": ok }));
        }
        for (side, id) in [(Side::This, "this"), (Side::Other, "other")] {
            let found = Diagnosis { older: Some(side), ..Reason::Versions.into() };
            assert_eq!(serde_json::to_value(found).unwrap(), json!({ "reason": "versions", "ok": false, "older": id }));
        }
    }

    #[tokio::test]
    async fn a_device_that_answers_is_fine_and_one_that_is_gone_is_not_guessed_at() {
        let dir = tempfile::tempdir().unwrap();
        let (computer, _events) = offline_node("computer", &dir).await;
        let (phone, _phone_events) = offline_node("phone", &dir).await;
        introduce(&computer, &phone);
        introduce(&phone, &computer);
        let (near, far) = duplex(1 << 16);
        let (one, two) = tokio::join!(computer.add_cable(near), phone.add_cable(far));
        one.and(two).unwrap();
        assert!(until_route(&computer, &phone.id(), Route::Cable, Duration::from_secs(10)).await);
        assert_eq!(computer.diagnose(&phone.id()).await, Reason::Fine.into());

        phone.shutdown().await;
        let began = std::time::Instant::now();
        assert_eq!(computer.diagnose(&phone.id()).await, Reason::NotKnown.into());
        assert!(began.elapsed() < Duration::from_secs(3));
        computer.shutdown().await;
    }

    #[tokio::test]
    async fn a_device_of_another_time_says_so_itself_and_which_of_the_two_is_behind() {
        for (speaks, older) in [(PROTOCOL + 1, Side::This), (PROTOCOL - 1, Side::Other)] {
            a_device_that_speaks(speaks, older).await;
        }
    }

    async fn a_device_that_speaks(version: u32, older: Side) {
        let dir = tempfile::tempdir().unwrap();
        let (computer, _events) = offline_node("computer", &dir).await;
        // One that the computer dials, which the smaller id does.
        let secret = std::iter::repeat_with(SecretKey::generate).find(|secret| computer.id() < secret.public()).unwrap();
        let id = secret.public();
        let device = Device { name: "phone".into(), kind: DeviceKind::Phone };
        computer.inner.store.put(Peer { id, device: device.clone(), paired_at: 0 }).unwrap();
        computer.watch(id);
        let cable = Arc::new(Nearby::new(&id, Kind::Cable));
        let device_of_then = Endpoint::builder(presets::Minimal)
            .secret_key(secret)
            .alpns(vec![ALPN.to_vec()])
            .clear_ip_transports()
            .clear_relay_transports()
            .add_custom_transport(cable.clone())
            .bind()
            .await
            .unwrap();
        let (mut near, far) = duplex(1 << 16);
        let (introduced, taken) = tokio::join!(nearby::introduce(&mut near, id), computer.add_cable(far));
        introduced.unwrap();
        taken.unwrap();
        cable.attach(&computer.id(), near);
        let answering = tokio::spawn(async move {
            while let Some(incoming) = device_of_then.accept().await {
                let conn = incoming.await.unwrap();
                let (mut send, mut recv) = conn.accept_bi().await.unwrap();
                frame::read::<Frame>(&mut recv).await.unwrap();
                let hello = Frame::Hello { v: version, device: device.clone(), at: Default::default() };
                frame::write(&mut send, &hello).await.unwrap();
                conn.closed().await;
            }
        });

        assert_eq!(computer.diagnose(&id).await, Diagnosis { older: Some(older), ..Reason::Versions.into() });
        // Once it is gone nobody knows any more, since it may have been updated.
        answering.abort();
        computer.inner.cable.detach(&id);
        sleep(Duration::from_millis(100)).await;
        assert_eq!(computer.diagnose(&id).await, Reason::NotKnown.into());
        computer.shutdown().await;
    }
}
