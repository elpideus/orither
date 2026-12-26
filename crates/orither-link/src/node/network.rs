//! This device's endpoint on the network, and what keeps it working.
//!
//! An endpoint can stop hearing for good while everything looks fine from outside: when the
//! network changes it closes its sockets and opens them again, and a port that is still
//! taken at that moment is not tried a second time (iroh's issue 4656). So this device
//! listens to itself after every change, and makes the endpoint anew when it hears nothing.
//! Whatever else may go wrong with one ends the same way, after a longer wait.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use iroh::{
    Endpoint, SecretKey,
    endpoint::{QuicTransportConfig, VarInt, presets},
};
use iroh_mdns_address_lookup::MdnsAddressLookup;
use n0_future::{StreamExt, join_all};
use n0_watcher::Watcher;
use tokio::{
    runtime::Handle,
    sync::{Notify, watch},
    task::spawn_blocking,
    time::{Instant, sleep, timeout},
};

use super::{Node, PING_PATIENCE};
use crate::{
    nearby::Nearby,
    place::{self, Place},
    route::RoutePriority,
    session::Session,
    store::Store,
};

/// How many seconds neither a linked device nor a relay may be reached, with a network there,
/// before the endpoint is made anew. Many a Wi-Fi leads nowhere, so this soon becomes rare.
const PATIENCE: [u64; 4] = [60, 5 * 60, 30 * 60, 6 * 60 * 60];
/// How many seconds after the last time a change of network may lead to another endpoint. A
/// Wi-Fi that comes and goes all night must not cost one each time.
const AFTER_CHANGE: [u64; 6] = [0, 0, 0, 60, 5 * 60, 30 * 60];
/// The pauses while there is no endpoint, because it ended or could not be made.
const GONE_PATIENCE: [u64; 6] = [2, 10, 60, 5 * 60, 15 * 60, 30 * 60];
/// How often a deaf endpoint is looked at that still carries something another way.
const BUSY_PATIENCE: u64 = 30;
/// How long iroh takes to move a session to a new network, and somewhat more.
const MOVES: Duration = Duration::from_millis(1500);
/// After so long without any network a session has nowhere to move from.
const LONG_GONE: Duration = Duration::from_secs(10);
/// By then, after a change of network, the endpoint has opened its sockets again, a session
/// that can move there has moved, and a dial has reached whoever is there to be reached.
const SETTLES: Duration = Duration::from_secs(2);
/// For so long after it came to a network, what this device learns about its place there can
/// be what a dial was missing.
const ARRIVES: Duration = Duration::from_secs(30);
/// iroh changes from one relay to another in less. A relay that was away longer was out of
/// reach, and with it most likely everything else.
const RELAY_CHANGES: Duration = Duration::from_secs(2);
/// How often this device calls itself before it takes the silence for an answer, and how
/// long it listens each time.
const CALLS: usize = 5;
const CALL_PATIENCE: Duration = Duration::from_millis(100);
/// How often a phone asks for others on its network. It hears a computer sooner, which asks
/// every second and says where it is each time, and answers one at once.
const PHONE_ASKS: Duration = Duration::from_secs(60);
/// Time for an endpoint to say goodbye, and then for its port to be free again.
const CLOSE_PATIENCE: Duration = Duration::from_secs(1);
/// Time for everybody to let go of an endpoint that is being replaced, and for the goodbyes of
/// its sessions to leave.
const LAST_WORDS: Duration = Duration::from_millis(50);
const PORT_PATIENCE: Duration = Duration::from_millis(500);
/// Bringing up an endpoint takes a fraction of a second.
const BIND_PATIENCE: Duration = Duration::from_secs(5);

/// What the endpoint is made from, and the one there is now.
pub(super) struct Network {
    secret: SecretKey,
    alpns: Vec<Vec<u8>>,
    transport: QuicTransportConfig,
    pub(super) nearby: Arc<Nearby>,
    store: Arc<Store>,
    pub(super) offline: bool,
    /// Lives on a battery, and is reached by the others rather than looking for them.
    pub(super) phone: bool,
    /// None while it is made anew.
    endpoint: Mutex<Option<Endpoint>>,
    /// Held while the endpoint is replaced or closed.
    replacing: tokio::sync::Mutex<()>,
    /// Whoever holds on to the endpoint there was has to let go of it. See [`until`].
    replaced: watch::Sender<()>,
    /// When a relay or a dial of this device last answered the endpoint, or a dial came to it.
    got_through: Mutex<Option<Instant>>,
    /// The address that led out of here last, and since when it does, to tell a new network
    /// from a new endpoint.
    way_out: Mutex<(Option<IpAddr>, Instant)>,
    /// This device can be reached in another way than before, so dials start over.
    pub(super) moved: watch::Sender<()>,
    /// It is on another network, or on none.
    elsewhere: Notify,
    /// The endpoint ended by itself.
    ended: Notify,
}

impl Network {
    pub(super) fn new(
        secret: SecretKey,
        alpns: Vec<Vec<u8>>,
        transport: QuicTransportConfig,
        nearby: Arc<Nearby>,
        store: Arc<Store>,
        offline: bool,
        phone: bool,
    ) -> Self {
        Self {
            secret,
            alpns,
            transport,
            nearby,
            store,
            offline,
            phone,
            endpoint: Mutex::default(),
            replacing: tokio::sync::Mutex::default(),
            replaced: watch::Sender::default(),
            got_through: Mutex::default(),
            way_out: Mutex::new((way_out(), Instant::now())),
            moved: watch::Sender::default(),
            elsewhere: Notify::new(),
            ended: Notify::new(),
        }
    }

    pub(super) fn endpoint(&self) -> Option<Endpoint> {
        self.endpoint.lock().unwrap().clone()
    }

    /// Brings the endpoint online, at the port it had last time: linked devices look for it
    /// there. Another port will do where something else has that one.
    async fn bind(&self) -> Result<Endpoint> {
        let builder = || {
            let builder = Endpoint::builder(presets::N0)
                .secret_key(self.secret.clone())
                .alpns(self.alpns.clone())
                .transport_config(self.transport.clone())
                .add_custom_transport(self.nearby.clone())
                .path_selector(Arc::new(RoutePriority));
            #[cfg(feature = "lab")]
            let builder = crate::lab::trust(builder);
            builder
        };
        let endpoint = if self.offline {
            builder().clear_ip_transports().clear_relay_transports().bind().await
        } else {
            match place::listen_on(builder(), place::free_port(self.store.port()))?.bind().await {
                Ok(endpoint) => Ok(endpoint),
                // Something took it just now.
                Err(_) => builder().bind().await,
            }
        }
        .context("starting network endpoint")?;
        if let Some(port) = port(&endpoint)
            && self.store.port() != Some(port)
            && let Err(err) = self.store.put_port(port)
        {
            tracing::warn!("keeping the port: {err:#}");
        }
        // Local discovery is a bonus that some networks forbid.
        if !self.offline {
            let discovery = MdnsAddressLookup::builder();
            let discovery = if self.phone { discovery.discovery_cadence(PHONE_ASKS) } else { discovery };
            match discovery.build(self.secret.public()) {
                Ok(mdns) => endpoint.address_lookup()?.add(mdns),
                Err(err) => tracing::warn!("local discovery unavailable: {err}"),
            }
        }
        Ok(endpoint)
    }

    /// Leaves none. Its port is free again once nobody holds on to it.
    async fn close(&self) {
        let endpoint = self.endpoint.lock().unwrap().take();
        if let Some(endpoint) = endpoint {
            let _ = timeout(CLOSE_PATIENCE, endpoint.close()).await;
        }
    }

    pub(super) fn replaced(&self) -> watch::Receiver<()> {
        self.replaced.subscribe()
    }

    pub(super) fn note_got_through(&self) {
        *self.got_through.lock().unwrap() = Some(Instant::now());
    }

    fn got_through_since(&self, then: Instant) -> bool {
        self.got_through.lock().unwrap().is_some_and(|last| last >= then)
    }

    /// Whether the endpoint is connected to its relay, which iroh asks every 15 seconds.
    pub(super) fn has_relay(&self) -> bool {
        let relays = self.endpoint().map(|endpoint| endpoint.home_relay_status().get());
        relays.is_some_and(|relays| relays.iter().any(|relay| relay.is_connected()))
    }

    /// Waits a moment until the port that this device had last can be taken again.
    async fn port_is_free(&self) {
        let port = self.store.port();
        let _ = timeout(PORT_PATIENCE, async {
            while port.is_some_and(|port| place::free_port(Some(port)) != port) {
                sleep(PORT_PATIENCE / 20).await;
            }
        })
        .await;
    }

    /// Whether another address leads out of here than when this was asked last.
    fn has_new_way_out(&self) -> bool {
        let now = way_out();
        let mut last = self.way_out.lock().unwrap();
        let new = last.0 != now;
        if new {
            *last = (now, Instant::now());
        }
        new
    }

    /// When this device came to the network that it is on.
    fn came(&self) -> Instant {
        self.way_out.lock().unwrap().1
    }
}

/// Why `keep_hearing` looks at the endpoint.
#[derive(PartialEq)]
enum Woken {
    /// The network changed.
    Elsewhere,
    /// A session ended.
    Parted,
    /// Nothing happened for a while.
    Waited,
}

/// The endpoints made anew since a linked device was last here.
#[derive(Default)]
struct Renewals {
    fruitless: usize,
    last: Option<Instant>,
}

impl Renewals {
    fn add(&mut self) {
        self.fruitless += 1;
        self.last = Some(Instant::now());
    }

    /// The step of `pauses` that this has come to.
    fn step(&self, pauses: &[u64]) -> Duration {
        Duration::from_secs(pauses[self.fruitless.min(pauses.len() - 1)])
    }

    fn may_follow_a_change(&self) -> bool {
        self.last.is_none_or(|last| last.elapsed() >= self.step(&AFTER_CHANGE))
    }
}

/// Tells what is news for the dials to absent devices from what iroh reports all the time: its
/// choice among the relays, and the port that a router gives this device on the outside.
/// Neither says anything about the others, and to start over for it costs a phone hundreds of
/// packets, each time.
struct News {
    /// When the endpoint was made.
    begun: Instant,
    /// Since when it has no relay.
    relayless: Option<Instant>,
}

impl News {
    fn new() -> Self {
        let now = Instant::now();
        Self { begun: now, relayless: Some(now) }
    }

    /// Whether another place is news on a network that this device came to at `came`.
    fn is_place(&self, came: Instant) -> bool {
        came.max(self.begun).elapsed() < ARRIVES
    }

    /// Whether it is that the endpoint now has a relay or none.
    fn is_relay(&mut self, connected: bool, came: Instant) -> bool {
        if !connected {
            self.relayless.get_or_insert_with(Instant::now);
            return false;
        }
        let gone = self.relayless.take();
        gone.is_some_and(|since| since.elapsed() >= RELAY_CHANGES || self.is_place(came))
    }
}

impl Node {
    /// Call after the network changed so that peers reconnect right away.
    pub async fn network_changed(&self) {
        if let Some(endpoint) = self.inner.network.endpoint() {
            endpoint.network_change().await;
        }
        // What there is now, for `follow_moves` not to take it for one more change.
        self.inner.network.has_new_way_out();
        self.inner.network.elsewhere.notify_one();
        self.reach_again();
    }

    /// Reaches for absent devices at once, since what failed before may work now.
    pub(super) fn reach_again(&self) {
        self.inner.network.moved.send_replace(());
        self.inner.wake.notify_waiters();
    }

    /// Where this device is now.
    pub(super) fn place(&self) -> Place {
        match self.inner.network.endpoint() {
            Some(endpoint) if !self.inner.network.offline => Place::of(&endpoint),
            _ => Place::default(),
        }
    }

    /// Takes connections at `endpoint`, and follows where it can be reached, until it closes.
    fn serve(&self, endpoint: Endpoint) {
        let node = self.clone();
        let mut replaced = self.inner.network.replaced();
        tokio::spawn(async move {
            tokio::select! {
                () = node.follow_moves(&endpoint), if !node.inner.network.offline => {}
                () = node.accept_loop(endpoint.clone(), false) => {}
                _ = replaced.changed() => return,
            }
            let closed = endpoint.closed();
            // Whoever is replacing it needs its port.
            drop(endpoint);
            let network = &node.inner.network;
            let _alone = network.replacing.lock().await;
            if timeout(Duration::ZERO, closed).await.is_ok() {
                return;
            }
            // Nobody closed it: it gave up by itself, as it does when all its sockets fail.
            tracing::warn!("the network endpoint ended");
            network.close().await;
            network.ended.notify_one();
        });
    }

    /// Whenever this device can be reached in another way, tells the linked devices. Reaches
    /// for those that are absent when it came to another network or has its relay back. Nothing
    /// else says when a network that was gone works again: the system reports only its own end
    /// of it.
    async fn follow_moves(&self, endpoint: &Endpoint) {
        let network = &self.inner.network;
        let (mut addresses, mut relays) = (endpoint.watch_addr().stream(), endpoint.home_relay_status().stream());
        let (mut told, mut news) = (Place::default(), News::new());
        loop {
            tokio::select! {
                Some(_) = addresses.next() => {
                    let place = Place::of(endpoint);
                    if place != told {
                        if network.has_new_way_out() {
                            network.elsewhere.notify_one();
                        }
                        let news = news.is_place(network.came());
                        tracing::debug!("now at {place:?}{}", if news { ", reaching for the others" } else { "" });
                        if news {
                            self.reach_again();
                        }
                        for session in self.inner.sessions.lock().unwrap().values() {
                            session.tell_place(&place);
                        }
                        told = place;
                    }
                }
                Some(relay) = relays.next() => {
                    let connected = relay.iter().any(|relay| relay.is_connected());
                    if connected && news.relayless.is_some() {
                        network.note_got_through();
                    }
                    if news.is_relay(connected, network.came()) {
                        tracing::debug!("the relay is back, reaching for the others");
                        self.reach_again();
                    }
                }
                else => return,
            }
        }
    }

    /// Makes the endpoint anew when it is of no use any more, for as long as the node runs.
    pub(super) async fn keep_hearing(self) {
        let network = &self.inner.network;
        let mut renewals = Renewals::default();
        // Where a device cannot call itself at all, silence says nothing.
        let mut hears = self.hears_itself().await;
        let mut deaf = false;
        let mut lost: Option<Instant> = None;
        while !self.is_shut_down() {
            // Not when one arrives, which can happen while this is at work further down.
            if self.reaches_somebody() {
                renewals = Renewals::default();
            }
            let gone = network.endpoint().is_none();
            let patience = match (gone, deaf) {
                (true, _) => renewals.step(&GONE_PATIENCE),
                (false, true) => Duration::from_secs(BUSY_PATIENCE),
                (false, false) => renewals.step(&PATIENCE),
            };
            let woken = tokio::select! {
                () = network.elsewhere.notified() => Woken::Elsewhere,
                () = self.inner.arrived.notified() => continue,
                () = self.inner.parted.notified() => Woken::Parted,
                () = network.ended.notified() => continue,
                () = sleep(patience) => Woken::Waited,
            };
            // Without a network there is nothing to mend, and it says so when it comes back.
            if !gone && (network.offline || way_out().is_none()) {
                lost.get_or_insert_with(Instant::now);
                continue;
            }
            let nothing_moves = lost.take().is_some_and(|lost| lost.elapsed() > LONG_GONE);
            let since = Instant::now();
            if woken == Woken::Elsewhere {
                let moves = if nothing_moves { Duration::ZERO } else { MOVES };
                let (dropped, ()) = tokio::join!(self.drop_silent_sessions(moves), sleep(SETTLES));
                if dropped {
                    sleep(SETTLES).await;
                }
            }
            deaf = !gone && hears && !self.hears_itself().await;
            // That no linked device is here says nothing: most likely they are off.
            let of_no_use = self.is_cut_off()
                && match woken {
                    Woken::Elsewhere => !network.got_through_since(since) && renewals.may_follow_a_change(),
                    Woken::Parted => false,
                    Woken::Waited => !network.has_relay(),
                };
            // Asked twice, as a device under load or just woken can be slow to hear itself.
            if gone || of_no_use || deaf && !self.is_carrying().await && !self.hears_itself().await {
                tracing::info!("the network endpoint {}, making it anew", if deaf { "hears nothing" } else { "reaches nobody" });
                renewals.add();
                self.renew_endpoint().await;
                hears = self.hears_itself().await;
                deaf = false;
            }
        }
    }

    /// Whether a session over the network endpoint is at work, over a relay or Bluetooth when
    /// the endpoint hears nothing itself.
    async fn is_carrying(&self) -> bool {
        let sessions = self.network_sessions();
        let busy = sessions.iter().map(|session| session.is_busy(Duration::from_secs(1)));
        join_all(busy).await.contains(&true)
    }

    fn network_sessions(&self) -> Vec<Session> {
        let sessions = self.inner.sessions.lock().unwrap();
        sessions.values().filter(|session| session.is_alive() && !session.on_cable()).cloned().collect()
    }

    /// Ends the sessions over the network that no longer answer, so that another one is
    /// dialled at once: by itself a lost one lasts for up to 30 seconds. Returns whether
    /// there were any.
    async fn drop_silent_sessions(&self, moves: Duration) -> bool {
        let asked = self.network_sessions().into_iter().map(|session| async move {
            // Asked any sooner, one that moves would answer later: the question goes the old way.
            sleep(moves).await;
            // That something arrives is no answer. The connection may have recovered while what
            // was sent on the lost way still holds up everything behind it. But behind a file
            // on a slow link an answer can wait for longer than this.
            let answer = timeout(PING_PATIENCE, session.ping());
            let (answer, busy) = tokio::join!(answer, session.is_busy(PING_PATIENCE));
            let lost = !matches!(answer, Ok(Ok(()))) && !busy;
            if lost {
                session.close(VarInt::from_u32(0), "stale");
            }
            lost
        });
        join_all(asked).await.contains(&true)
    }

    /// Whether there are linked devices and none of them is here.
    fn is_cut_off(&self) -> bool {
        !self.reaches_somebody() && !self.inner.store.peers().is_empty()
    }

    fn reaches_somebody(&self) -> bool {
        self.inner.sessions.lock().unwrap().values().any(|session| session.is_alive())
    }

    /// Whether the endpoint gets what is sent to its port, from this device itself. What is
    /// sent is no packet of any kind, and the endpoint drops it once it has counted it.
    async fn hears_itself(&self) -> bool {
        let Some(endpoint) = self.inner.network.endpoint() else { return false };
        let Some(port) = port(&endpoint) else { return false };
        let Ok(caller) = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)) else { return false };
        let heard = || endpoint.metrics().socket.recv_data_ipv4.get();
        let before = heard();
        for _ in 0..CALLS {
            let _ = caller.send_to(&[0], (Ipv4Addr::LOCALHOST, port));
            sleep(CALL_PATIENCE).await;
            if heard() > before {
                return true;
            }
        }
        false
    }

    /// Replaces the endpoint. Linked devices stay linked, cables and streams stay up, and a
    /// session over the network ends and comes back.
    async fn renew_endpoint(&self) {
        let network = &self.inner.network;
        let _alone = network.replacing.lock().await;
        self.abandon_endpoint().await;
        if self.is_shut_down() {
            return;
        }
        network.port_is_free().await;
        self.go_online().await;
    }

    /// Ends the endpoint at once, by everybody letting go of it. Closing it can take iroh
    /// several seconds. Cut off in that, it stays connected to the relays for as long, and they
    /// hand it what is meant for the next one, which has the same id.
    async fn abandon_endpoint(&self) {
        let network = &self.inner.network;
        let Some(endpoint) = network.endpoint.lock().unwrap().take() else { return };
        // First, or the other device is back on it before its last session has ended.
        network.replaced.send_replace(());
        self.end_network_sessions();
        sleep(LAST_WORDS).await;
        let closed = endpoint.closed();
        drop(endpoint);
        if timeout(CLOSE_PATIENCE, closed).await.is_err() {
            tracing::warn!("something still holds on to the old network endpoint");
        }
        // One may have begun just as everybody let go.
        self.end_network_sessions();
    }

    /// Without the endpoint nothing drives them any more, not even to their end.
    fn end_network_sessions(&self) {
        for session in self.network_sessions() {
            session.close(VarInt::from_u32(0), "stale");
        }
    }

    /// Without success there is no endpoint for now, and [`Self::keep_hearing`] tries again.
    pub(super) async fn go_online(&self) {
        let node = self.clone();
        match bind_apart(async move { node.inner.network.bind().await }).await {
            Ok(endpoint) => {
                *self.inner.network.endpoint.lock().unwrap() = Some(endpoint.clone());
                self.serve(endpoint);
                self.reach_again();
            }
            Err(err) => tracing::warn!("no network endpoint: {err:#}"),
        }
    }

    pub async fn shutdown(&self) {
        self.inner.cable_endpoint.close().await;
        let _alone = self.inner.network.replacing.lock().await;
        self.inner.network.close().await;
    }

    pub(super) fn is_shut_down(&self) -> bool {
        self.inner.cable_endpoint.is_closed()
    }
}

fn port(endpoint: &Endpoint) -> Option<u16> {
    endpoint.bound_sockets().iter().find(|socket| socket.is_ipv4()).map(SocketAddr::port)
}

/// Does `work`, which holds on to the network endpoint, unless that one is being replaced.
/// Everything of the kind goes through here, or the old endpoint would live on beside the new.
pub(super) async fn until<T>(mut replaced: watch::Receiver<()>, work: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::select! {
        done = work => done,
        _ = replaced.changed() => bail!("the network endpoint is being replaced"),
    }
}

/// Makes an endpoint on a thread of its own, with a limit. Doing so starts a process on
/// Android, and should that ever block its thread, a limit around it in the same task would
/// never end, and one of the few threads that everything runs on would be gone.
pub(super) async fn bind_apart(bind: impl Future<Output = Result<Endpoint>> + Send + 'static) -> Result<Endpoint> {
    let runtime = Handle::current();
    let made = spawn_blocking(move || runtime.block_on(bind));
    timeout(BIND_PATIENCE, made).await.context("timed out")?.context("making an endpoint")?
}

/// The address of this device that leads out of here, if the system knows one. Asking sends
/// nothing.
pub(super) fn way_out() -> Option<IpAddr> {
    let leading_to = |from: IpAddr, to: IpAddr| {
        let socket = UdpSocket::bind((from, 0)).ok()?;
        socket.connect((to, 443)).ok()?;
        Some(socket.local_addr().ok()?.ip())
    };
    leading_to(Ipv4Addr::UNSPECIFIED.into(), Ipv4Addr::new(1, 1, 1, 1).into())
        .or_else(|| leading_to(Ipv6Addr::UNSPECIFIED.into(), Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111).into()))
}

#[cfg(test)]
mod tests {
    use iroh::endpoint::transports::CustomTransport;
    use tokio::io::duplex;

    use super::super::tests::{introduce, next_session, offline_node};

    use super::*;

    /// Without the network, which leaves the stream between the two as their only way.
    #[tokio::test]
    async fn an_endpoint_made_anew_keeps_linked_devices_and_streams() {
        let dir = tempfile::tempdir().unwrap();
        let (one, mut one_events) = offline_node("one", &dir).await;
        let (two, mut two_events) = offline_node("two", &dir).await;
        introduce(&one, &two);
        introduce(&two, &one);
        let (near, far) = duplex(1 << 16);
        let (joined, _) = tokio::join!(one.add_nearby(near), two.add_nearby(far));
        joined.unwrap();
        next_session(&one, &mut one_events).await;
        next_session(&two, &mut two_events).await;

        // Whichever of the two dials.
        for node in [&one, &two] {
            node.renew_endpoint().await;
            let (session, _) = timeout(Duration::from_secs(10), async {
                tokio::join!(next_session(&one, &mut one_events), next_session(&two, &mut two_events))
            })
            .await
            .expect("another session over the same stream");
            session.ping().await.unwrap();
        }
        assert!(one.has_nearby(&two.id()));
        assert_eq!(one.peers().len(), 1);
    }

    /// It does so without a word when none of its ways brings anything but errors.
    #[tokio::test]
    async fn an_endpoint_that_ended_by_itself_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let (node, _events) = offline_node("one", &dir).await;
        let first = node.endpoint().unwrap();
        // Whoever binds a transport anew takes it from the endpoint that had it.
        drop(CustomTransport::bind(&*node.inner.network.nearby).unwrap());
        timeout(Duration::from_secs(10), first.closed()).await.expect("the old endpoint closed");
        let another = async {
            while node.endpoint().is_err() {
                sleep(Duration::from_millis(50)).await;
            }
        };
        timeout(Duration::from_secs(10), another).await.expect("another endpoint");
    }

    /// How many endpoints ten hours cost in which neither a device nor a relay is there to be
    /// reached, on a network that changes so often.
    async fn made_overnight(network_changes: Duration) -> usize {
        let mut renewals = Renewals::default();
        let night = async {
            loop {
                let elsewhere = tokio::select! {
                    () = sleep(network_changes) => true,
                    () = sleep(renewals.step(&PATIENCE)) => false,
                };
                if !elsewhere || renewals.may_follow_a_change() {
                    renewals.add();
                }
            }
        };
        let _ = timeout(Duration::from_secs(10 * 60 * 60), night).await;
        renewals.fruitless
    }

    #[tokio::test(start_paused = true)]
    async fn a_night_alone_costs_a_few_endpoints() {
        assert_eq!(made_overnight(Duration::MAX).await, 4);
        for minutes in [1, 7, 45] {
            let made = made_overnight(Duration::from_secs(minutes * 60)).await;
            assert!(made <= 25, "{made} with a change every {minutes} minutes");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn another_relay_or_outside_port_is_no_new_network() {
        let after = async |seconds| tokio::time::advance(Duration::from_secs_f32(seconds)).await;
        let (mut came, mut news) = (Instant::now(), News::new());
        // Whatever turns up while the endpoint is coming up can be what a dial was missing.
        assert!(news.is_place(came));
        after(1.0).await;
        assert!(news.is_relay(true, came));
        assert!(!news.is_relay(true, came), "said again");

        // iroh takes another relay, and the router gives this device another port.
        after(300.0).await;
        assert!(!news.is_relay(false, came));
        after(0.5).await;
        assert!(!news.is_relay(true, came));
        assert!(!news.is_place(came));

        // The internet was gone and is back, on the same network.
        assert!(!news.is_relay(false, came));
        after(20.0).await;
        assert!(news.is_relay(true, came));

        // Another network, where iroh is as quick with its relay.
        after(300.0).await;
        came = Instant::now();
        assert!(news.is_place(came));
        assert!(!news.is_relay(false, came));
        after(0.5).await;
        assert!(news.is_relay(true, came));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn an_endpoint_whose_making_blocks_its_thread_is_given_up() {
        let (release, blocked) = std::sync::mpsc::channel::<()>();
        let made = bind_apart(async move {
            let _ = blocked.recv();
            Err(anyhow::anyhow!("never came"))
        });
        let made = tokio::spawn(made);
        // Everything else goes on meanwhile, also where there is but one thread for it.
        let other = async { tokio::spawn(sleep(Duration::from_millis(100))).await.unwrap() };
        timeout(Duration::from_secs(1), other).await.unwrap();
        assert_eq!(made.await.unwrap().unwrap_err().to_string(), "timed out");
        drop(release);
    }

    /// iroh gives a dial that nobody answers seconds to end, in which the old endpoint would
    /// take from the relays what is meant for the new one.
    #[tokio::test]
    async fn a_dial_under_way_does_not_keep_the_old_endpoint() {
        let dir = tempfile::tempdir().unwrap();
        let (one, _one_events) = offline_node("one", &dir).await;
        let (two, _two_events) = offline_node("two", &dir).await;
        introduce(&one, &two);
        // A stream to the other device that nobody reads at its end.
        let (near, mut far) = duplex(1 << 16);
        let (joined, _) = tokio::join!(one.add_nearby(near), crate::nearby::introduce(&mut far, two.id()));
        joined.unwrap();
        sleep(Duration::from_millis(300)).await;

        let (old, begun) = (one.endpoint().unwrap().closed(), Instant::now());
        one.renew_endpoint().await;
        assert!(begun.elapsed() < CLOSE_PATIENCE, "took {:?}", begun.elapsed());
        timeout(Duration::ZERO, old).await.expect("the old endpoint is gone");
        assert!(one.endpoint().is_ok());
    }

    #[tokio::test]
    async fn nothing_brings_the_endpoint_back_after_the_node_shut_down() {
        let dir = tempfile::tempdir().unwrap();
        let (node, _events) = offline_node("one", &dir).await;
        node.shutdown().await;
        node.renew_endpoint().await;
        assert!(node.inner.network.endpoint().is_none());
    }
}
