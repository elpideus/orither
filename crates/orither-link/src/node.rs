//! This device on the network: keeps one session open to every paired peer.
//!
//! Within a pair, the device with the smaller id always opens the session, which
//! rules out two sessions racing each other. The other device can still bring
//! the pair back together: it rings, a throwaway connection that only asks to
//! be dialed.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use iroh::{
    Endpoint, EndpointAddr, TransportAddr,
    endpoint::{
        Connection, ConnectionError, Incoming, QuicTransportConfig, RecvStream, SendStream, VarInt,
        presets,
    },
};
use iroh_mdns_address_lookup::MdnsAddressLookup;
use serde::Serialize;
use serde_json::Value;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::{Notify, mpsc, oneshot},
    task::AbortHandle,
    time::{sleep, timeout},
};

use crate::{
    frame::{self, Frame, PROTOCOL},
    nearby::{self, Kind, Nearby},
    pairing::{self, Invite},
    route::{Route, RoutePriority},
    session::{Duplex, Session},
    store::{Device, Peer, PeerId, Store},
};

const ALPN: &[u8] = b"orither/link/1";
const RING_ALPN: &[u8] = b"orither/ring/1";
/// A connection that only exists to add a path, which new connections do by
/// themselves. Once selected, the path spreads to the session.
const PATH_ALPN: &[u8] = b"orither/path/1";
const KEEP_ALIVE: Duration = Duration::from_secs(10);
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const DIAL_TIMEOUT: Duration = Duration::from_secs(20);
const RING_PATIENCE: Duration = Duration::from_secs(5);
const PING_PATIENCE: Duration = Duration::from_secs(2);
const PATH_PATIENCE: Duration = Duration::from_secs(3);
const NEARBY_CHECK: Duration = Duration::from_secs(10);
/// How often a cable is looked at, to move the session onto it and off it again.
const CABLE_CHECK: Duration = Duration::from_secs(1);
/// A session over a cable comes up in milliseconds, or not at all.
const CABLE_DIAL_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY_STEPS: [u64; 6] = [1, 2, 5, 10, 30, 60];
const MAX_STREAMS: u32 = 4096;
/// Sent when closing a connection from a device we are not paired with. Only the
/// real peer can send it, so hearing it means the pairing ended on their side,
/// even if that happened while we were offline.
const CLOSE_NOT_PAIRED: VarInt = VarInt::from_u32(1);

#[derive(Debug)]
struct Refused;

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the other device is no longer paired with this one")
    }
}

impl std::error::Error for Refused {}

fn is_refusal(error: &ConnectionError) -> bool {
    matches!(error, ConnectionError::ApplicationClosed(close) if close.error_code == CLOSE_NOT_PAIRED)
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs())
}

pub struct NodeConfig {
    /// Holds the device key and the paired device list.
    pub data_dir: PathBuf,
    pub device: Device,
    /// Stays off every network, leaving only links from [`Node::add_nearby`] and
    /// [`Node::add_cable`].
    pub offline: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PeerStatus {
    #[serde(flatten)]
    pub peer: Peer,
    pub online: bool,
    pub route: Option<Route>,
}

/// Everything a host app reacts to.
pub enum Event {
    Paired(Peer),
    Unpaired(PeerId),
    Connected(Peer),
    Disconnected(PeerId),
    Route { peer: PeerId, route: Route },
    Call(IncomingCall),
    Notice { peer: PeerId, feature: String, method: String, body: Value },
    Stream(IncomingStream),
}

pub struct IncomingCall {
    pub peer: PeerId,
    pub feature: String,
    pub method: String,
    pub body: Value,
    pub responder: Responder,
}

pub struct IncomingStream {
    pub peer: PeerId,
    pub feature: String,
    pub method: String,
    pub body: Value,
    pub stream: Duplex,
}

/// The one-time reply to an [`IncomingCall`].
pub struct Responder {
    id: u64,
    outbox: mpsc::UnboundedSender<Frame>,
}

impl Responder {
    pub(crate) fn new(id: u64, outbox: mpsc::UnboundedSender<Frame>) -> Self {
        Self { id, outbox }
    }

    pub fn ok(self, body: Value) {
        let _ = self.outbox.send(Frame::Res { id: self.id, b: body });
    }

    pub fn err(self, error: impl ToString) {
        let _ = self.outbox.send(Frame::Err { id: self.id, e: error.to_string() });
    }
}

#[derive(Clone)]
pub struct Node {
    inner: Arc<Inner>,
}

struct Inner {
    endpoint: Endpoint,
    /// The same device, on cables only. A session over a cable is a connection of its own,
    /// which replaces the session over the network while the cable lasts: a connection with a
    /// path already chosen never tries an address it learns later, so the network's session
    /// could not move onto the cable.
    cable_endpoint: Endpoint,
    nearby: Arc<Nearby>,
    cable: Arc<Nearby>,
    store: Store,
    device: Device,
    events: mpsc::UnboundedSender<Event>,
    sessions: Mutex<HashMap<PeerId, Session>>,
    dialers: Mutex<HashMap<PeerId, AbortHandle>>,
    /// Dropping this withdraws the invite that is out.
    invite: Mutex<Option<oneshot::Sender<()>>>,
    /// Interrupts retry delays.
    wake: Notify,
    /// Tells a ringing device that its session arrived.
    arrived: Notify,
}

impl Node {
    /// Brings the device online and starts reaching for every paired peer.
    pub async fn start(config: NodeConfig) -> Result<(Self, mpsc::UnboundedReceiver<Event>)> {
        let store = Store::open(&config.data_dir)?;
        let secret = store.secret_key()?;
        let id = secret.public();
        let transport = QuicTransportConfig::builder()
            .keep_alive_interval(KEEP_ALIVE)
            .max_idle_timeout(Some(IDLE_TIMEOUT.try_into().context("idle timeout")?))
            .max_concurrent_bidi_streams(VarInt::from_u32(MAX_STREAMS))
            .build();
        let nearby = Arc::new(Nearby::new(&id, Kind::Nearby));
        let cable = Arc::new(Nearby::new(&id, Kind::Cable));
        let alpns = vec![ALPN.to_vec(), RING_ALPN.to_vec(), PATH_ALPN.to_vec()];
        // Nothing on the network, and nothing published: the main endpoint publishes this
        // device's addresses under the same key.
        let cable_endpoint = Endpoint::builder(presets::Minimal)
            .secret_key(secret.clone())
            .alpns(alpns.clone())
            .transport_config(transport.clone())
            .clear_ip_transports()
            .clear_relay_transports()
            .add_custom_transport(cable.clone())
            .bind()
            .await
            .context("starting the cable endpoint")?;
        let mut builder = Endpoint::builder(presets::N0)
            .secret_key(secret)
            .alpns(alpns)
            .transport_config(transport)
            .add_custom_transport(nearby.clone())
            .path_selector(Arc::new(RoutePriority));
        if config.offline {
            builder = builder.clear_ip_transports().clear_relay_transports();
        }
        let endpoint = builder.bind().await.context("starting network endpoint")?;
        // Local discovery is a bonus that some networks forbid.
        if !config.offline {
            match MdnsAddressLookup::builder().build(id) {
                Ok(mdns) => endpoint.address_lookup()?.add(mdns),
                Err(err) => tracing::warn!("local discovery unavailable: {err}"),
            }
        }

        let (events, receiver) = mpsc::unbounded_channel();
        let node = Self {
            inner: Arc::new(Inner {
                endpoint,
                cable_endpoint,
                nearby,
                cable,
                store,
                device: config.device,
                events,
                sessions: Mutex::new(HashMap::new()),
                dialers: Mutex::new(HashMap::new()),
                invite: Mutex::new(None),
                wake: Notify::new(),
                arrived: Notify::new(),
            }),
        };

        let acceptor = node.clone();
        tokio::spawn(async move { acceptor.accept_loop(false).await });
        let acceptor = node.clone();
        tokio::spawn(async move { acceptor.accept_loop(true).await });
        for peer in node.inner.store.peers() {
            node.watch(peer.id);
        }
        Ok((node, receiver))
    }

    pub fn id(&self) -> PeerId {
        self.inner.endpoint.id()
    }

    pub fn device(&self) -> &Device {
        &self.inner.device
    }

    pub fn peers(&self) -> Vec<PeerStatus> {
        self.inner
            .store
            .peers()
            .into_iter()
            .map(|peer| {
                let session = self.session(&peer.id);
                PeerStatus { online: session.is_some(), route: session.map(|s| s.route()), peer }
            })
            .collect()
    }

    pub fn session(&self, peer: &PeerId) -> Option<Session> {
        self.inner.sessions.lock().unwrap().get(peer).filter(|s| s.is_alive()).cloned()
    }

    /// The only connected peer, which is nearly every install.
    pub fn any_session(&self) -> Option<Session> {
        self.inner.sessions.lock().unwrap().values().find(|s| s.is_alive()).cloned()
    }

    /// Shows up for the next `expires_in_secs` as a device that can be joined.
    pub fn invite(&self) -> Invite {
        let invite = Invite::generate();
        let tokens = invite.tokens();
        let (keep, cancelled) = oneshot::channel();
        *self.inner.invite.lock().unwrap() = Some(keep);
        let node = self.clone();
        tokio::spawn(async move {
            match pairing::host(&tokens, node.id(), &node.inner.device, node.saver(), cancelled).await {
                Ok(id) => drop(node.welcome(id)),
                Err(err) => tracing::info!("invite ended: {err:#}"),
            }
        });
        invite
    }

    pub fn cancel_invite(&self) {
        self.inner.invite.lock().unwrap().take();
    }

    /// Redeems a code or QR payload from another device.
    pub async fn join(&self, token: &str) -> Result<Peer> {
        let id = pairing::join(&self.inner.endpoint, token, &self.inner.device, self.saver()).await?;
        self.welcome(id)
    }

    /// Forgets a peer. It learns about this the next time the two connect.
    pub fn unpair(&self, peer: &PeerId) -> Result<()> {
        self.remove_peer(peer)
    }

    /// Adds a byte stream to a nearby device as another route to it, for as long
    /// as the stream lasts. Returns who is at the other end.
    pub async fn add_nearby(&self, stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static) -> Result<PeerId> {
        self.add_link(Kind::Nearby, stream).await
    }

    /// Adds a byte stream over a USB cable (adb's forwarding) as the best route to the
    /// device at the other end, for as long as the stream lasts. Returns who that is.
    pub async fn add_cable(&self, stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static) -> Result<PeerId> {
        self.add_link(Kind::Cable, stream).await
    }

    async fn add_link(&self, kind: Kind, mut stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static) -> Result<PeerId> {
        let peer = timeout(DIAL_TIMEOUT, nearby::introduce(&mut stream, self.id())).await.context("timed out")??;
        ensure!(self.inner.store.get(&peer).is_some(), "not paired with this device");
        let fresh = !self.link(kind).has_link(&peer);
        self.link(kind).attach(&peer, stream);
        self.inner.wake.notify_waiters();
        match kind {
            Kind::Nearby if self.id() < peer => {
                let node = self.clone();
                tokio::spawn(async move { node.keep_using_nearby(peer).await });
            }
            Kind::Cable if fresh => {
                let node = self.clone();
                tokio::spawn(async move { node.keep_using_cable(peer).await });
            }
            _ => {}
        }
        Ok(peer)
    }

    fn link(&self, kind: Kind) -> &Nearby {
        match kind {
            Kind::Nearby => &self.inner.nearby,
            Kind::Cable => &self.inner.cable,
        }
    }

    /// Whether a stream from [`Self::add_nearby`] still reaches `peer`.
    pub fn has_nearby(&self, peer: &PeerId) -> bool {
        self.inner.nearby.has_link(peer)
    }

    /// Whether a stream from [`Self::add_cable`] still reaches `peer`.
    pub fn has_cable(&self, peer: &PeerId) -> bool {
        self.inner.cable.has_link(peer)
    }

    /// Takes cables on `address`, a loopback port that adb's forwarding reaches from the
    /// computer, until the node shuts down. Anything on this device can connect to it as
    /// well, and gains nothing: the link on top proves who is at the other end.
    pub async fn serve_cables(&self, address: std::net::SocketAddr) -> Result<()> {
        let listener = tokio::net::TcpListener::bind(address).await.with_context(|| format!("listening on {address}"))?;
        let node = self.clone();
        tokio::spawn(async move {
            while !node.inner.endpoint.is_closed() {
                let Ok((stream, _)) = listener.accept().await else { continue };
                let _ = stream.set_nodelay(true);
                let node = node.clone();
                tokio::spawn(async move {
                    match node.add_cable(stream).await {
                        Ok(peer) => tracing::info!("cable to {}", peer.fmt_short()),
                        Err(err) => tracing::debug!("a cable that led nowhere: {err:#}"),
                    }
                });
            }
        });
        Ok(())
    }

    /// Call after the network changed so that peers reconnect right away.
    pub async fn network_changed(&self) {
        self.inner.endpoint.network_change().await;
        self.inner.wake.notify_waiters();
    }

    pub async fn shutdown(&self) {
        self.inner.cable_endpoint.close().await;
        self.inner.endpoint.close().await;
    }

    fn saver(&self) -> pairing::Save {
        let node = self.clone();
        Arc::new(move |id, device| {
            let peer = Peer { id, device, paired_at: now_secs() };
            if let Err(err) = node.inner.store.put(peer) {
                tracing::error!("saving paired device: {err:#}");
            }
        })
    }

    /// Starts using a device that both sides have finished saving.
    fn welcome(&self, id: PeerId) -> Result<Peer> {
        let peer = self.inner.store.get(&id).context("paired device was not saved")?;
        self.watch(id);
        let _ = self.inner.events.send(Event::Paired(peer.clone()));
        Ok(peer)
    }

    fn remove_peer(&self, peer: &PeerId) -> Result<()> {
        if let Some(dialer) = self.inner.dialers.lock().unwrap().remove(peer) {
            dialer.abort();
        }
        if let Some(session) = self.inner.sessions.lock().unwrap().remove(peer) {
            session.close(CLOSE_NOT_PAIRED, "unpaired");
        }
        if self.inner.store.remove(peer)? {
            let _ = self.inner.events.send(Event::Unpaired(*peer));
        }
        Ok(())
    }

    /// Starts the task that keeps `peer` connected for as long as it is paired.
    fn watch(&self, peer: PeerId) {
        let mut dialers = self.inner.dialers.lock().unwrap();
        if dialers.contains_key(&peer) {
            return;
        }
        let node = self.clone();
        let task = tokio::spawn(async move { node.keep_connected(peer).await });
        dialers.insert(peer, task.abort_handle());
    }

    async fn keep_connected(self, peer: PeerId) {
        let mut failures = 0;
        while !self.inner.endpoint.is_closed() {
            if let Some(session) = self.session(&peer) {
                failures = 0;
                if is_refusal(&session.closed().await) {
                    self.forget(peer);
                    return;
                }
                continue;
            }
            tracing::debug!("reaching {}: {}", peer.fmt_short(), if self.id() < peer { "dialing" } else { "ringing" });
            let attempt = if self.id() < peer { self.dial(peer).await } else { self.ring(peer).await };
            match attempt {
                Ok(()) => failures = 0,
                Err(err) if err.is::<Refused>() => {
                    self.forget(peer);
                    return;
                }
                Err(err) => {
                    tracing::debug!("reaching {}: {err:#}", peer.fmt_short());
                    let delay = RETRY_STEPS[failures.min(RETRY_STEPS.len() - 1)];
                    failures += 1;
                    tokio::select! {
                        () = sleep(Duration::from_secs(delay)) => {}
                        () = self.inner.wake.notified() => failures = 0,
                    }
                }
            }
        }
    }

    /// Moves the session onto a nearby link whenever that beats its route. Only the side
    /// that opened a connection can add paths to it, and only while it has chosen none.
    async fn keep_using_nearby(self, peer: PeerId) {
        while self.inner.nearby.has_link(&peer) && !self.inner.endpoint.is_closed() {
            if self.session(&peer).is_some_and(|session| session.route() > Route::Nearby)
                && let Err(err) = self.open_link_path(peer).await
            {
                tracing::debug!("nearby path to {}: {err:#}", peer.fmt_short());
            }
            sleep(NEARBY_CHECK).await;
        }
    }

    /// While the cable lasts, the session runs over it: the device that dials sessions opens
    /// one on the cable endpoint, which replaces the session over the network. When the cable
    /// ends, so does its session, at once rather than when it times out, and the network's
    /// comes back.
    async fn keep_using_cable(self, peer: PeerId) {
        let dials = self.id() < peer;
        while self.inner.cable.has_link(&peer) && !self.inner.endpoint.is_closed() {
            // With no session at all, `keep_connected` dials, over the cable first.
            let elsewhere = self.session(&peer).is_some_and(|session| !session.on_cable());
            if dials && elsewhere {
                match self.dial_cable(peer).await {
                    Ok(()) => tracing::info!("the session to {} is on the cable", peer.fmt_short()),
                    Err(err) if err.is::<Refused>() => return self.forget(peer),
                    Err(err) => tracing::debug!("session over the cable to {}: {err:#}", peer.fmt_short()),
                }
            }
            sleep(CABLE_CHECK).await;
        }
        // By where it runs, not by its route: with the cable gone, its path is no longer chosen.
        if let Some(session) = self.session(&peer).filter(Session::on_cable) {
            tracing::info!("the cable to {} ended", peer.fmt_short());
            session.close(VarInt::from_u32(0), "unplugged");
            self.inner.wake.notify_waiters();
        }
    }

    async fn dial_cable(&self, peer: PeerId) -> Result<()> {
        let address = EndpointAddr::new(peer).with_addrs([TransportAddr::Custom(self.inner.cable.address(&peer))]);
        // The greeting too: a cable pulled out meanwhile answers nothing.
        timeout(CABLE_DIAL_TIMEOUT, async {
            let conn = self.inner.cable_endpoint.connect(address, ALPN).await?;
            let greeted = self.greet(peer, conn.clone(), true).await;
            if conn.close_reason().as_ref().is_some_and(is_refusal) {
                bail!(Refused);
            }
            greeted
        })
        .await
        .context("timed out")?
    }

    async fn open_link_path(&self, peer: PeerId) -> Result<()> {
        let connecting = self.inner.endpoint.connect(self.address(peer), PATH_ALPN);
        let conn = timeout(DIAL_TIMEOUT, connecting).await.context("timed out")??;
        sleep(PATH_PATIENCE).await;
        conn.close(VarInt::from_u32(0), b"done");
        Ok(())
    }

    /// `peer`, along with the routes that only this device can know about.
    fn address(&self, peer: PeerId) -> EndpointAddr {
        let address = EndpointAddr::new(peer);
        if self.inner.nearby.has_link(&peer) {
            return address.with_addrs([TransportAddr::Custom(self.inner.nearby.address(&peer))]);
        }
        address
    }

    fn forget(&self, peer: PeerId) {
        if let Err(err) = self.remove_peer(&peer) {
            tracing::error!("forgetting {}: {err:#}", peer.fmt_short());
        }
    }

    async fn dial(&self, peer: PeerId) -> Result<()> {
        if self.inner.cable.has_link(&peer) && self.dial_cable(peer).await.is_ok() {
            return Ok(());
        }
        let conn = timeout(DIAL_TIMEOUT, self.inner.endpoint.connect(self.address(peer), ALPN))
            .await
            .context("timed out")??;
        let greeted = self.greet(peer, conn.clone(), false).await;
        if conn.close_reason().as_ref().is_some_and(is_refusal) {
            bail!(Refused);
        }
        greeted
    }

    /// Asks the peer to dial us, then gives it a moment to do so.
    async fn ring(&self, peer: PeerId) -> Result<()> {
        let conn = timeout(DIAL_TIMEOUT, self.inner.endpoint.connect(self.address(peer), RING_ALPN))
            .await
            .context("timed out")??;
        let answer = timeout(DIAL_TIMEOUT, conn.closed()).await.context("no answer")?;
        if is_refusal(&answer) {
            bail!(Refused);
        }
        let _ = timeout(RING_PATIENCE, self.inner.arrived.notified()).await;
        Ok(())
    }

    async fn answer_ring(&self, peer: PeerId, conn: Connection) {
        conn.close(VarInt::from_u32(0), b"on my way");
        // A ring can overtake the session it asked for, so only a session that
        // stopped answering counts as a leftover from before the peer restarted.
        if let Some(session) = self.session(&peer) {
            if matches!(timeout(PING_PATIENCE, session.ping()).await, Ok(Ok(()))) {
                return;
            }
            session.close(VarInt::from_u32(0), "stale");
        }
        self.inner.wake.notify_waiters();
    }

    /// `cable` says the connection runs on the cable endpoint.
    async fn greet(&self, peer: PeerId, conn: Connection, cable: bool) -> Result<()> {
        let (mut send, mut recv) = conn.open_bi().await?;
        let hello = Frame::Hello { v: PROTOCOL, device: self.inner.device.clone() };
        frame::write(&mut send, &hello).await?;
        let reply = timeout(DIAL_TIMEOUT, frame::read::<Frame>(&mut recv)).await.context("no reply")??;
        self.admit(peer, conn, send, recv, reply, cable)
    }

    async fn accept_loop(self, cable: bool) {
        let endpoint = if cable { self.inner.cable_endpoint.clone() } else { self.inner.endpoint.clone() };
        while let Some(incoming) = endpoint.accept().await {
            let node = self.clone();
            tokio::spawn(async move {
                if let Err(err) = node.handle_incoming(incoming, cable).await {
                    tracing::debug!("incoming connection: {err:#}");
                }
            });
        }
    }

    async fn handle_incoming(self, incoming: Incoming, cable: bool) -> Result<()> {
        let conn = incoming.accept()?.await?;
        let peer = conn.remote_id();
        if self.inner.store.get(&peer).is_none() {
            conn.close(CLOSE_NOT_PAIRED, b"not paired");
            return Ok(());
        }
        if conn.alpn() == RING_ALPN {
            self.answer_ring(peer, conn).await;
            return Ok(());
        }
        if conn.alpn() == PATH_ALPN {
            conn.closed().await;
            return Ok(());
        }
        let (mut send, mut recv) = conn.accept_bi().await?;
        let hello = timeout(DIAL_TIMEOUT, frame::read::<Frame>(&mut recv)).await.context("no hello")??;
        let reply = Frame::Hello { v: PROTOCOL, device: self.inner.device.clone() };
        frame::write(&mut send, &reply).await?;
        self.admit(peer, conn, send, recv, hello, cable)
    }

    /// Validates the peer's hello and installs the connection as its session.
    fn admit(
        &self,
        id: PeerId,
        conn: Connection,
        send: SendStream,
        recv: RecvStream,
        hello: Frame,
        cable: bool,
    ) -> Result<()> {
        let Frame::Hello { v, device } = hello else {
            return Err(anyhow!("expected a hello"));
        };
        ensure!(v == PROTOCOL, "incompatible Orither versions");
        let Some(mut peer) = self.inner.store.get(&id) else {
            conn.close(CLOSE_NOT_PAIRED, b"not paired");
            return Err(anyhow!("peer no longer paired"));
        };
        if peer.device != device {
            peer.device = device;
            self.inner.store.put(peer.clone())?;
        }

        let session = Session::spawn(id, conn, send, recv, self.inner.events.clone(), cable);
        let (reporter, events) = (session.clone(), self.inner.events.clone());
        tokio::spawn(async move { reporter.report_routes(events).await });
        let replaced = self.inner.sessions.lock().unwrap().insert(id, session.clone());
        if let Some(old) = replaced {
            old.close(VarInt::from_u32(0), "replaced");
        }
        let _ = self.inner.events.send(Event::Connected(peer));
        self.inner.arrived.notify_waiters();

        let node = self.clone();
        tokio::spawn(async move {
            session.closed().await;
            let mut sessions = node.inner.sessions.lock().unwrap();
            let is_current = sessions.get(&id).is_some_and(|current| !current.is_alive());
            if is_current {
                sessions.remove(&id);
                drop(sessions);
                let _ = node.inner.events.send(Event::Disconnected(id));
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tempfile::TempDir;
    use tokio::io::duplex;

    use super::*;
    use crate::store::DeviceKind;

    async fn offline_node(name: &str, dir: &TempDir) -> (Node, mpsc::UnboundedReceiver<Event>) {
        let device = Device { name: name.into(), kind: DeviceKind::Desktop };
        let config = NodeConfig { data_dir: dir.path().join(name), device, offline: true };
        Node::start(config).await.unwrap()
    }

    fn introduce(node: &Node, other: &Node) {
        (node.saver())(other.id(), other.device().clone());
        node.welcome(other.id()).unwrap();
    }

    async fn next_session(node: &Node, events: &mut mpsc::UnboundedReceiver<Event>) -> Session {
        loop {
            if let Some(Event::Connected(peer)) = events.recv().await {
                return node.session(&peer.id).unwrap();
            }
        }
    }

    #[tokio::test]
    async fn a_byte_stream_alone_can_carry_the_session() {
        let dir = tempfile::tempdir().unwrap();
        let (one, mut one_events) = offline_node("one", &dir).await;
        let (two, mut two_events) = offline_node("two", &dir).await;
        introduce(&one, &two);
        introduce(&two, &one);

        let (near, far) = duplex(1 << 16);
        let (joined_one, joined_two) = tokio::join!(one.add_nearby(near), two.add_nearby(far));
        assert_eq!(joined_one.unwrap(), two.id());
        assert_eq!(joined_two.unwrap(), one.id());

        let (session, _) = timeout(Duration::from_secs(30), async {
            tokio::join!(next_session(&one, &mut one_events), next_session(&two, &mut two_events))
        })
        .await
        .expect("sessions over the stream");

        tokio::spawn(async move {
            while let Some(event) = two_events.recv().await {
                if let Event::Call(call) = event {
                    call.responder.ok(call.body);
                }
            }
        });
        let answer = timeout(Duration::from_secs(10), session.call("echo", "ping", json!("hi"))).await;
        assert_eq!(answer.unwrap().unwrap(), json!("hi"));
        assert_eq!(session.route(), Route::Nearby);

        one.shutdown().await;
        two.shutdown().await;
    }

    /// Two offline nodes linked by an in-memory stream, and the first's session to the second.
    async fn linked(dir: &tempfile::TempDir) -> (Node, Node, Session, mpsc::UnboundedReceiver<Event>) {
        let (one, mut one_events) = offline_node("one", dir).await;
        let (two, mut two_events) = offline_node("two", dir).await;
        introduce(&one, &two);
        introduce(&two, &one);
        let (near, far) = duplex(1 << 16);
        let (joined_one, joined_two) = tokio::join!(one.add_nearby(near), two.add_nearby(far));
        joined_one.unwrap();
        joined_two.unwrap();
        let (session, _) = timeout(Duration::from_secs(30), async {
            tokio::join!(next_session(&one, &mut one_events), next_session(&two, &mut two_events))
        })
        .await
        .expect("sessions over the stream");
        (one, two, session, two_events)
    }

    #[tokio::test]
    async fn an_answer_too_large_to_send_fails_alone_and_the_link_goes_on() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two, session, mut two_events) = linked(&dir).await;
        tokio::spawn(async move {
            while let Some(event) = two_events.recv().await {
                if let Event::Call(call) = event {
                    // A folder listing with a hundred thousand entries comes to this.
                    let answer = if call.method == "huge" { json!("x".repeat(17 * 1024 * 1024)) } else { call.body };
                    call.responder.ok(answer);
                }
            }
        });
        let huge = timeout(Duration::from_secs(30), session.call("files", "huge", json!({}))).await.unwrap();
        assert!(huge.unwrap_err().to_string().contains("too large"));
        let answer = timeout(Duration::from_secs(10), session.call("echo", "ping", json!("still here"))).await;
        assert_eq!(answer.unwrap().unwrap(), json!("still here"));
        assert!(session.is_alive());
        one.shutdown().await;
        two.shutdown().await;
    }

    #[tokio::test]
    async fn a_call_given_up_on_leaves_no_waiter_behind() {
        let dir = tempfile::tempdir().unwrap();
        // Nobody on the other side answers.
        let (one, two, session, _unanswered) = linked(&dir).await;
        let gave_up = timeout(Duration::from_millis(200), session.call("echo", "ping", json!({}))).await;
        assert!(gave_up.is_err());
        assert_eq!(session.waiting(), 0);
        one.shutdown().await;
        two.shutdown().await;
    }

    #[tokio::test]
    async fn a_cable_carries_the_session_as_its_own_route() {
        let dir = tempfile::tempdir().unwrap();
        let (one, mut one_events) = offline_node("one", &dir).await;
        let (two, mut two_events) = offline_node("two", &dir).await;
        introduce(&one, &two);
        introduce(&two, &one);
        let (near, far) = duplex(1 << 16);
        let (joined_one, joined_two) = tokio::join!(one.add_cable(near), two.add_cable(far));
        assert_eq!(joined_one.unwrap(), two.id());
        assert_eq!(joined_two.unwrap(), one.id());
        assert!(one.has_cable(&two.id()) && !one.has_nearby(&two.id()));
        let (session, _) = timeout(Duration::from_secs(30), async {
            tokio::join!(next_session(&one, &mut one_events), next_session(&two, &mut two_events))
        })
        .await
        .expect("sessions over the cable");
        assert_eq!(session.route(), Route::Cable);
        one.shutdown().await;
        two.shutdown().await;
    }

    #[tokio::test]
    async fn a_cable_over_tcp_is_taken_on_a_served_port() {
        let dir = tempfile::tempdir().unwrap();
        let (phone, mut phone_events) = offline_node("phone", &dir).await;
        let (computer, mut computer_events) = offline_node("computer", &dir).await;
        introduce(&phone, &computer);
        introduce(&computer, &phone);
        // As adb's forwarding would reach it, on a port the system picks.
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = probe.local_addr().unwrap();
        drop(probe);
        phone.serve_cables(address).await.unwrap();
        let stream = tokio::net::TcpStream::connect(address).await.unwrap();
        assert_eq!(computer.add_cable(stream).await.unwrap(), phone.id());
        let (session, _) = timeout(Duration::from_secs(30), async {
            tokio::join!(next_session(&computer, &mut computer_events), next_session(&phone, &mut phone_events))
        })
        .await
        .expect("sessions over the cable");
        assert_eq!(session.route(), Route::Cable);
        phone.shutdown().await;
        computer.shutdown().await;
    }

    /// Waits until `node`'s session to `peer` runs over `route`.
    async fn until_route(node: &Node, peer: &PeerId, route: Route, within: Duration) -> bool {
        timeout(within, async {
            while node.session(peer).is_none_or(|session| session.route() != route) {
                sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .is_ok()
    }

    #[tokio::test]
    async fn a_session_moves_onto_a_cable_plugged_in_and_back_when_it_is_pulled_out() {
        let _ = tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).with_test_writer().try_init();
        let dir = tempfile::tempdir().unwrap();
        let (one, two, _session, _two_events) = linked(&dir).await;
        assert!(until_route(&one, &two.id(), Route::Nearby, Duration::from_secs(10)).await);

        // A cable through something that can be pulled out, as adb's forwarding can.
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let phone_port = probe.local_addr().unwrap();
        drop(probe);
        two.serve_cables(phone_port).await.unwrap();
        let plug = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let plug_port = plug.local_addr().unwrap();
        let cable = tokio::spawn(async move {
            let (mut computer, _) = plug.accept().await.unwrap();
            let mut phone = tokio::net::TcpStream::connect(phone_port).await.unwrap();
            let _ = tokio::io::copy_bidirectional(&mut computer, &mut phone).await;
        });
        let stream = tokio::net::TcpStream::connect(plug_port).await.unwrap();
        assert_eq!(one.add_cable(stream).await.unwrap(), two.id());
        assert!(until_route(&one, &two.id(), Route::Cable, Duration::from_secs(10)).await, "the session moved onto the cable");
        assert!(until_route(&two, &one.id(), Route::Cable, Duration::from_secs(10)).await);

        cable.abort();
        // Well within the connection's 30 s idle timeout.
        assert!(until_route(&one, &two.id(), Route::Nearby, Duration::from_secs(10)).await, "the session came back");
        assert!(!one.has_cable(&two.id()));
        one.shutdown().await;
        two.shutdown().await;
    }

    #[tokio::test]
    async fn strangers_cannot_add_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let (one, _events) = offline_node("one", &dir).await;
        let (two, _other_events) = offline_node("two", &dir).await;
        let (near, far) = duplex(1 << 16);
        let (mine, theirs) = tokio::join!(one.add_nearby(near), two.add_nearby(far));
        assert!(mine.is_err() && theirs.is_err());
        one.shutdown().await;
        two.shutdown().await;
    }
}
