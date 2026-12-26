//! This device on the network: keeps one session open to every paired peer.
//!
//! Within a pair, the device with the smaller id always opens the session, which
//! rules out two sessions racing each other. The other device can still bring
//! the pair back together: it rings, a throwaway connection that only asks to
//! be dialed.

use std::{
    collections::{HashMap, HashSet},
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
use serde::Serialize;
use serde_json::Value;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::{Notify, mpsc, watch},
    task::AbortHandle,
    time::{sleep, timeout},
};

use crate::{
    frame::{self, Frame, PROTOCOL},
    nearby::{self, Kind, Nearby},
    pairing::{self, Joiner},
    place,
    route::Route,
    session::{Duplex, Session},
    store::{Device, DeviceKind, Peer, PeerId, Store},
};

mod diagnosis;
mod linking;
mod network;

pub use diagnosis::{Diagnosis, Reason, Side};
pub use linking::Linking;
use network::{Network, bind_apart, until};

const ALPN: &[u8] = b"orither/link/1";
const RING_ALPN: &[u8] = b"orither/ring/1";
/// A connection that only exists to add a path, which new connections do by
/// themselves. Once selected, the path spreads to the session.
const PATH_ALPN: &[u8] = b"orither/path/1";
const KEEP_ALIVE: Duration = Duration::from_secs(10);
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const DIAL_TIMEOUT: Duration = Duration::from_secs(20);
const RING_PATIENCE: Duration = Duration::from_secs(5);
pub(crate) const PING_PATIENCE: Duration = Duration::from_secs(2);
const PATH_PATIENCE: Duration = Duration::from_secs(3);
const NEARBY_CHECK: Duration = Duration::from_secs(10);
/// How often a cable is looked at, to move the session onto it and off it again.
const CABLE_CHECK: Duration = Duration::from_secs(1);
/// A session over a cable comes up in milliseconds, or not at all.
const CABLE_DIAL_TIMEOUT: Duration = Duration::from_secs(5);
/// How often it is looked meanwhile whether the cable is still there.
const CABLE_DIAL_CHECK: Duration = Duration::from_millis(100);
/// How soon a device that is being linked is asked again, after it turned this one down.
const LINKING_CHECK: Duration = Duration::from_millis(200);
const RETRY_STEPS: [u64; 6] = [1, 2, 5, 10, 30, 60];
/// A computer that is back dials by itself, so a phone soon leaves it at that. For a minute
/// after a dial iroh sends to every address it was ever given for a device: only a longer
/// pause ends that.
const PHONE_RETRY_STEPS: [u64; 7] = [1, 2, 5, 10, 30, 90, 5 * 60];
/// How old a dial has to be for a change of network to start it over. The packets of a young
/// one still follow each other closely.
const DIAL_SETTLES: Duration = Duration::from_secs(1);
const MAX_STREAMS: u32 = 4096;
/// How many cables to devices that are not linked are kept. Another one takes the place of
/// the oldest, which may be something on this device that never does anything.
const MAX_STRANGERS: usize = 4;
/// Sent when closing a connection from a device we are not paired with. Only the
/// real peer can send it, so hearing it means the pairing ended on their side,
/// even if that happened while we were offline.
const CLOSE_NOT_PAIRED: VarInt = VarInt::from_u32(1);
/// Why a session ends in whose place the same device has a new one.
const REPLACED: &str = "replaced";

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

fn is_replaced(error: &ConnectionError) -> bool {
    matches!(error, ConnectionError::ApplicationClosed(close) if close.reason == REPLACED)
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
    id: PeerId,
    network: Network,
    /// The same device, on cables only. A session over a cable is a connection of its own,
    /// which replaces the session over the network while the cable lasts: a connection with a
    /// path already chosen never tries an address it learns later, so the network's session
    /// could not move onto the cable.
    cable_endpoint: Endpoint,
    cable: Arc<Nearby>,
    store: Arc<Store>,
    device: Device,
    events: mpsc::UnboundedSender<Event>,
    sessions: Mutex<HashMap<PeerId, Session>>,
    dialers: Mutex<HashMap<PeerId, AbortHandle>>,
    /// What phones on a cable can link with.
    keys: Mutex<linking::Keys>,
    /// Who proved its key and has not said yet that it saved this device. If it breaks off
    /// before that, its first session says so instead.
    unsure: Mutex<HashSet<PeerId>>,
    /// When devices were linked, and which are being linked now.
    links: Mutex<linking::Links>,
    /// Who answered last with a protocol that this one does not speak, and with which.
    other_versions: Mutex<HashMap<PeerId, u32>>,
    /// Cables to devices that are not linked, the oldest first.
    strangers: Mutex<Vec<PeerId>>,
    /// Whose cable [`Node::keep_using_cable`] looks after.
    cabled: Mutex<HashSet<PeerId>>,
    /// Whose new connections are being taken: the two say hello on them, and they are no sessions yet.
    taking: watch::Sender<Vec<PeerId>>,
    /// Interrupts retry delays.
    wake: Notify,
    /// A session arrived, which a ringing device waits for.
    arrived: Notify,
    /// A session ended.
    parted: Notify,
}

impl Node {
    /// Brings the device online and starts reaching for every paired peer.
    pub async fn start(config: NodeConfig) -> Result<(Self, mpsc::UnboundedReceiver<Event>)> {
        let store = Arc::new(Store::open(&config.data_dir)?);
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
        let bind = || {
            let builder = Endpoint::builder(presets::Minimal)
                .secret_key(secret.clone())
                .alpns([alpns.clone(), vec![pairing::ALPN.to_vec()]].concat())
                .transport_config(transport.clone())
                .clear_ip_transports()
                .clear_relay_transports()
                .add_custom_transport(cable.clone());
            bind_apart(async move { builder.bind().await.context("starting the cable endpoint") })
        };
        // Without it there is no node, so one that never comes gets a second try.
        let cable_endpoint = match bind().await {
            Ok(endpoint) => endpoint,
            Err(_) => bind().await?,
        };
        let phone = config.device.kind == DeviceKind::Phone;
        let network = Network::new(secret, alpns, transport, nearby, store.clone(), config.offline, phone);

        let (events, receiver) = mpsc::unbounded_channel();
        let node = Self {
            inner: Arc::new(Inner {
                id,
                network,
                cable_endpoint,
                cable,
                store,
                device: config.device,
                events,
                sessions: Mutex::new(HashMap::new()),
                dialers: Mutex::new(HashMap::new()),
                keys: Mutex::default(),
                unsure: Mutex::new(HashSet::new()),
                links: Mutex::default(),
                other_versions: Mutex::default(),
                strangers: Mutex::new(Vec::new()),
                cabled: Mutex::new(HashSet::new()),
                taking: watch::Sender::default(),
                wake: Notify::new(),
                arrived: Notify::new(),
                parted: Notify::new(),
            }),
        };

        node.go_online().await;
        let acceptor = node.clone();
        tokio::spawn(async move { acceptor.accept_loop(acceptor.inner.cable_endpoint.clone(), true).await });
        for peer in node.inner.store.peers() {
            node.watch(peer.id);
        }
        tokio::spawn(node.clone().keep_hearing());
        Ok((node, receiver))
    }

    pub fn id(&self) -> PeerId {
        self.inner.id
    }

    pub fn device(&self) -> &Device {
        &self.inner.device
    }

    pub fn peers(&self) -> Vec<PeerStatus> {
        let unsure = self.inner.unsure.lock().unwrap().clone();
        self.inner
            .store
            .peers()
            .into_iter()
            .filter(|peer| !unsure.contains(&peer.id))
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

    /// Links with the computer that made `key` for this device, over a cable to it that is
    /// plugged in now or within the next half minute.
    pub async fn join(&self, key: &str) -> Result<Peer> {
        let joiner = Joiner::new(key, self.inner.device.clone(), self.saver())?;
        let id = joiner.join(&self.inner.cable_endpoint, &self.inner.cable).await?;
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
        let paired = self.inner.store.get(&peer).is_some();
        ensure!(paired || (kind == Kind::Cable && self.takes_strangers()), "not paired with this device");
        self.link(kind).attach(&peer, stream);
        if !paired {
            self.make_room_for(peer);
        }
        self.inner.wake.notify_waiters();
        if kind == Kind::Nearby && self.id() < peer {
            let node = self.clone();
            tokio::spawn(async move { node.keep_using_nearby(peer).await });
        }
        if kind == Kind::Cable && paired {
            self.use_cable(peer);
        }
        Ok(peer)
    }

    /// Whether a cable to a device that is not linked is kept, so that the two can link over
    /// it: on a computer while a setup runs, and on a phone always, so that the computer is
    /// there already when its key comes. All a stranger can do on it is try to prove a key.
    fn takes_strangers(&self) -> bool {
        self.inner.device.kind == DeviceKind::Phone || self.inner.keys.lock().unwrap().are_made()
    }

    fn make_room_for(&self, stranger: PeerId) {
        let mut strangers = self.inner.strangers.lock().unwrap();
        strangers.retain(|id| *id != stranger && self.has_cable(id) && self.inner.store.get(id).is_none());
        strangers.push(stranger);
        if strangers.len() > MAX_STRANGERS {
            self.inner.cable.detach(&strangers.remove(0));
        }
    }

    /// Runs the session to `peer` over the cable for as long as that lasts.
    fn use_cable(&self, peer: PeerId) {
        if self.inner.cabled.lock().unwrap().insert(peer) {
            let node = self.clone();
            tokio::spawn(async move {
                loop {
                    node.keep_using_cable(peer).await;
                    // One plugged in again meanwhile found its place here taken.
                    let mut cabled = node.inner.cabled.lock().unwrap();
                    if !node.has_cable(&peer) || node.is_shut_down() {
                        cabled.remove(&peer);
                        return;
                    }
                }
            });
        }
    }

    fn link(&self, kind: Kind) -> &Nearby {
        match kind {
            Kind::Nearby => &self.inner.network.nearby,
            Kind::Cable => &self.inner.cable,
        }
    }

    /// Whether a stream from [`Self::add_nearby`] still reaches `peer`.
    pub fn has_nearby(&self, peer: &PeerId) -> bool {
        self.inner.network.nearby.has_link(peer)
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
            while !node.is_shut_down() {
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

    /// The endpoint on the network, which is missing while it is made anew.
    fn endpoint(&self) -> Result<Endpoint> {
        self.inner.network.endpoint().context("no network endpoint at the moment")
    }

    fn saver(&self) -> pairing::Save {
        let node = self.clone();
        Arc::new(move |id, device, place| {
            node.inner.links.lock().unwrap().saves(id);
            let peer = Peer { id, device, paired_at: now_secs() };
            if let Err(err) = node.inner.store.put(peer) {
                tracing::error!("saving paired device: {err:#}");
            }
            node.inner.store.put_place(id, place);
        })
    }

    /// Starts using a device that both sides have finished saving, also where this one calls for it
    /// already, by ways that lead nowhere yet.
    fn welcome(&self, id: PeerId) -> Result<Peer> {
        let peer = self.inner.store.get(&id).context("paired device was not saved")?;
        self.watch(id);
        if self.inner.cable.has_link(&id) {
            self.use_cable(id);
        }
        self.inner.wake.notify_waiters();
        let _ = self.inner.events.send(Event::Paired(peer.clone()));
        Ok(peer)
    }

    fn remove_peer(&self, peer: &PeerId) -> Result<()> {
        self.inner.unsure.lock().unwrap().remove(peer);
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
        while !self.is_shut_down() {
            let since = self.links_with(&peer);
            if let Some(session) = self.session(&peer) {
                failures = 0;
                if is_refusal(&self.end_of(&session).await) && self.forget(peer, since) {
                    return;
                }
                continue;
            }
            tracing::debug!("reaching {}: {}", peer.fmt_short(), if self.id() < peer { "dialing" } else { "ringing" });
            let mut moved = self.inner.network.moved.subscribe();
            let address = self.address(peer, failures);
            let reach = async {
                if self.id() < peer { self.dial(peer, address).await } else { self.ring(address).await }
            };
            // From here on, so that a ring counts that comes while this has only begun.
            let woken = self.inner.wake.notified();
            tokio::pin!(woken);
            woken.as_mut().enable();
            // Who rings is there, and this may be calling into the void for 20 seconds.
            let better = async {
                sleep(DIAL_SETTLES).await;
                tokio::select! {
                    _ = moved.changed() => {}
                    () = woken.as_mut() => {}
                }
            };
            let attempt = tokio::select! {
                attempt = reach => attempt,
                () = better => {
                    failures = 0;
                    continue;
                }
            };
            match attempt {
                Ok(()) => failures = 0,
                Err(err) if err.is::<Refused>() => {
                    if self.forget(peer, since) {
                        return;
                    }
                    failures = 0;
                    sleep(LINKING_CHECK).await;
                }
                Err(err) => {
                    tracing::debug!("reaching {}: {err:#}", peer.fmt_short());
                    let steps: &[u64] = if self.inner.network.phone { &PHONE_RETRY_STEPS } else { &RETRY_STEPS };
                    let delay = steps[failures.min(steps.len() - 1)];
                    failures += 1;
                    tokio::select! {
                        () = sleep(Duration::from_secs(delay)) => {}
                        () = woken => failures = 0,
                    }
                }
            }
        }
    }

    /// Waits until `session` ended with nothing in its place, or with its successor here, and says why.
    /// The other device ends a session that it replaced as soon as it has the new one, and
    /// that can be heard before its answer on the new one, which takes another way. Until this device
    /// has the new one too, or it came to nothing, nobody is gone and nobody has to be dialed.
    async fn end_of(&self, session: &Session) -> ConnectionError {
        let why = session.closed().await;
        if is_replaced(&why) {
            let _ = self.inner.taking.subscribe().wait_for(|taking| !taking.contains(&session.peer())).await;
        }
        why
    }

    /// Moves the session onto a nearby link whenever that beats its route. Only the side
    /// that opened a connection can add paths to it, and only while it has chosen none.
    async fn keep_using_nearby(self, peer: PeerId) {
        while self.inner.network.nearby.has_link(&peer) && !self.is_shut_down() {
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
    async fn keep_using_cable(&self, peer: PeerId) {
        let dials = self.id() < peer;
        while self.inner.cable.has_link(&peer) && !self.is_shut_down() {
            // With no session at all, `keep_connected` dials, over the cable first.
            let elsewhere = self.session(&peer).is_some_and(|session| !session.on_cable());
            if dials && elsewhere {
                let since = self.links_with(&peer);
                match self.dial_cable(peer).await {
                    Ok(()) => tracing::info!("the session to {} is on the cable", peer.fmt_short()),
                    Err(err) if err.is::<Refused>() && self.forget(peer, since) => return,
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
        let greeting = async {
            let conn = self.inner.cable_endpoint.connect(address, ALPN).await?;
            let greeted = self.greet(peer, conn.clone(), true).await;
            if conn.close_reason().as_ref().is_some_and(is_refusal) {
                bail!(Refused);
            }
            greeted
        };
        let pulled_out = async {
            while self.inner.cable.has_link(&peer) {
                sleep(CABLE_DIAL_CHECK).await;
            }
        };
        // Whichever way it ends, that covers the greeting too: a dead cable answers nothing.
        tokio::select! {
            greeted = timeout(CABLE_DIAL_TIMEOUT, greeting) => greeted.context("timed out")?,
            () = pulled_out => bail!("the cable was pulled out"),
        }
    }

    async fn open_link_path(&self, peer: PeerId) -> Result<()> {
        let address = EndpointAddr::new(peer).with_addrs([TransportAddr::Custom(self.inner.network.nearby.address(&peer))]);
        until(self.inner.network.replaced(), async {
            let conn = self.connect(address, PATH_ALPN).await?;
            sleep(PATH_PATIENCE).await;
            conn.close(VarInt::from_u32(0), b"done");
            Ok(())
        })
        .await
    }

    /// `peer`, along with the ways to it that this device knows of: a stream to it and where
    /// it said it was. They are tried side by side with what local discovery and the lookup
    /// service say. Every relay is tried too, for a device that said nothing or has moved
    /// since. On a phone each of them is a connection of its own, so where nobody answered
    /// three times it asks at its own relay only, to which it is connected in any case.
    fn address(&self, peer: PeerId, failures: usize) -> EndpointAddr {
        let network = &self.inner.network;
        let mut ways = Vec::new();
        if network.nearby.has_link(&peer) {
            ways.push(TransportAddr::Custom(network.nearby.address(&peer)));
        }
        if !network.offline {
            if failures < 3 || !network.phone && failures.is_multiple_of(10) {
                ways.extend(self.inner.store.place(&peer).ways());
                ways.extend(place::every_relay());
            } else {
                ways.extend(self.place().ways().filter(TransportAddr::is_relay));
            }
        }
        EndpointAddr::new(peer).with_addrs(ways)
    }

    fn links_with(&self, peer: &PeerId) -> u64 {
        self.inner.links.lock().unwrap().with(peer)
    }

    /// Forgets a device that turned this one down, and says whether it did: not if the two were
    /// linked after `since`, or are in the middle of it. It may have answered before it saved this one.
    fn forget(&self, peer: PeerId, since: u64) -> bool {
        // Held to the end, so that the two do not link while this forgets.
        let links = self.inner.links.lock().unwrap();
        if links.is_underway(&peer) || links.with(&peer) != since {
            return false;
        }
        tracing::info!("{} does not know this device", peer.fmt_short());
        if let Err(err) = self.remove_peer(&peer) {
            tracing::error!("forgetting {}: {err:#}", peer.fmt_short());
        }
        true
    }

    async fn dial(&self, peer: PeerId, address: EndpointAddr) -> Result<()> {
        if self.inner.cable.has_link(&peer) {
            match self.dial_cable(peer).await {
                // It would say the same over the network, if that leads to it at all.
                Err(err) if !err.is::<Refused>() => tracing::debug!("the cable to {}: {err:#}", peer.fmt_short()),
                answer => return answer,
            }
        }
        until(self.inner.network.replaced(), async {
            let conn = self.connect(address, ALPN).await?;
            let greeted = self.greet(peer, conn.clone(), false).await;
            if conn.close_reason().as_ref().is_some_and(is_refusal) {
                bail!(Refused);
            }
            greeted
        })
        .await
    }

    /// Over the network endpoint, so only within [`until`].
    async fn connect(&self, address: EndpointAddr, alpn: &[u8]) -> Result<Connection> {
        let conn = timeout(DIAL_TIMEOUT, self.endpoint()?.connect(address, alpn)).await.context("timed out")??;
        self.inner.network.note_got_through();
        Ok(conn)
    }

    /// Asks the peer to dial us, then gives it a moment to do so.
    async fn ring(&self, address: EndpointAddr) -> Result<()> {
        until(self.inner.network.replaced(), async {
            let conn = self.connect(address, RING_ALPN).await?;
            let answer = timeout(DIAL_TIMEOUT, conn.closed()).await.context("no answer")?;
            if is_refusal(&answer) {
                bail!(Refused);
            }
            let _ = timeout(RING_PATIENCE, self.inner.arrived.notified()).await;
            Ok(())
        })
        .await
    }

    async fn answer_ring(&self, peer: PeerId, conn: Connection) {
        conn.close(VarInt::from_u32(0), b"on my way");
        // Only who has no session rings, so one here is a leftover from before the peer
        // restarted or lost its network. But a ring can overtake the session it asked for,
        // so one that is younger than a ring can be is asked first.
        if let Some(session) = self.session(&peer) {
            if session.age() < DIAL_TIMEOUT && matches!(timeout(PING_PATIENCE, session.ping()).await, Ok(Ok(()))) {
                return;
            }
            session.close(VarInt::from_u32(0), "stale");
        }
        self.inner.wake.notify_waiters();
    }

    /// `cable` says the connection runs on the cable endpoint.
    async fn greet(&self, peer: PeerId, conn: Connection, cable: bool) -> Result<()> {
        let (mut send, mut recv) = conn.open_bi().await?;
        let _taking = Taking::new(&self.inner.taking, peer);
        let hello = self.hello();
        frame::write(&mut send, &hello).await?;
        let reply = timeout(DIAL_TIMEOUT, frame::read::<Frame>(&mut recv)).await.context("no reply")??;
        self.admit(peer, conn, send, recv, reply, cable)
    }

    fn hello(&self) -> Frame {
        Frame::Hello { v: PROTOCOL, device: self.inner.device.clone(), at: self.place() }
    }

    async fn accept_loop(&self, endpoint: Endpoint, cable: bool) {
        while let Some(incoming) = endpoint.accept().await {
            // Already now: over a relay its handshake can take a second.
            if !cable {
                self.inner.network.note_got_through();
            }
            let handled = self.clone().handle_incoming(incoming, cable);
            let replaced = self.inner.network.replaced();
            tokio::spawn(async move {
                // The cable has an endpoint of its own.
                let handled = if cable { handled.await } else { until(replaced, handled).await };
                if let Err(err) = handled {
                    tracing::debug!("incoming connection: {err:#}");
                }
            });
        }
    }

    async fn handle_incoming(self, incoming: Incoming, cable: bool) -> Result<()> {
        let conn = incoming.accept()?.await?;
        let peer = conn.remote_id();
        // Only the cable's endpoint offers this one.
        if conn.alpn() == pairing::ALPN {
            return self.visit_on_cable(conn).await;
        }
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
        let _taking = Taking::new(&self.inner.taking, peer);
        frame::write(&mut send, &self.hello()).await?;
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
        let Frame::Hello { v, device, at } = hello else {
            return Err(anyhow!("expected a hello"));
        };
        if v != PROTOCOL {
            self.inner.other_versions.lock().unwrap().insert(id, v);
            bail!("incompatible Orither versions");
        }
        let Some(mut peer) = self.inner.store.get(&id) else {
            conn.close(CLOSE_NOT_PAIRED, b"not paired");
            return Err(anyhow!("peer no longer paired"));
        };
        if peer.device != device {
            peer.device = device;
            self.inner.store.put(peer.clone())?;
        }
        self.inner.store.put_place(id, at);

        if self.inner.unsure.lock().unwrap().contains(&id) {
            self.joined_by(id)?;
        }
        let session = {
            let mut sessions = self.inner.sessions.lock().unwrap();
            // What is asked for on a connection may end with it, so nothing comes from the old one
            // once the new one is told of, and nothing from the new one before.
            if let Some(old) = sessions.get(&id) {
                old.close(VarInt::from_u32(0), REPLACED);
            }
            // Said before anybody else gets at the list, as below: a session that ends in this
            // moment would otherwise be told of after the one that is here now.
            let _ = self.inner.events.send(Event::Connected(peer));
            let session = Session::spawn(id, conn, send, recv, self.inner.events.clone(), self.inner.store.clone(), cable);
            sessions.insert(id, session.clone());
            session
        };
        let (reporter, events) = (session.clone(), self.inner.events.clone());
        tokio::spawn(async move { reporter.report_routes(events).await });
        self.inner.arrived.notify_waiters();

        let node = self.clone();
        tokio::spawn(async move {
            node.end_of(&session).await;
            let mut sessions = node.inner.sessions.lock().unwrap();
            let is_current = sessions.get(&id).is_some_and(|current| !current.is_alive());
            if is_current {
                sessions.remove(&id);
                let _ = node.inner.events.send(Event::Disconnected(id));
                drop(sessions);
                node.inner.parted.notify_one();
            }
        });
        Ok(())
    }
}

/// Has a device on the list of those whose new connection is being taken, for as long as this lives.
struct Taking<'a>(&'a watch::Sender<Vec<PeerId>>, PeerId);

impl<'a> Taking<'a> {
    fn new(list: &'a watch::Sender<Vec<PeerId>>, peer: PeerId) -> Self {
        list.send_modify(|taking| taking.push(peer));
        Self(list, peer)
    }
}

impl Drop for Taking<'_> {
    fn drop(&mut self) {
        self.0.send_modify(|taking| {
            // One of them: two connections of a device can be on their way at once.
            if let Some(at) = taking.iter().position(|peer| *peer == self.1) {
                taking.swap_remove(at);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex, split};

    use super::*;
    use crate::{place::Place, store::DeviceKind};

    pub(super) async fn offline_node(name: &str, dir: &TempDir) -> (Node, mpsc::UnboundedReceiver<Event>) {
        let kind = if name.starts_with("phone") { DeviceKind::Phone } else { DeviceKind::Desktop };
        let device = Device { name: name.into(), kind };
        let config = NodeConfig { data_dir: dir.path().join(name), device, offline: true };
        Node::start(config).await.unwrap()
    }

    pub(super) fn introduce(node: &Node, other: &Node) {
        (node.saver())(other.id(), other.device().clone(), Place::default());
        node.welcome(other.id()).unwrap();
    }

    pub(super) async fn next_session(node: &Node, events: &mut mpsc::UnboundedReceiver<Event>) -> Session {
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
    async fn a_ring_ends_a_session_only_when_it_is_older_than_any_ring() {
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
        let (called, mut events, ringer) = if one.id() < two.id() { (one, one_events, two) } else { (two, two_events, one) };
        let ring = || timeout(Duration::from_secs(1), ringer.ring(ringer.address(called.id(), 0)));

        let session = called.session(&ringer.id()).unwrap();
        let _ = ring().await;
        assert!(session.is_alive(), "it may be the one the ring asked for");

        tokio::time::pause();
        tokio::time::advance(DIAL_TIMEOUT).await;
        tokio::time::resume();
        let _ = ring().await;
        assert!(!session.is_alive(), "the ringer has lost it");
        next_session(&called, &mut events).await.ping().await.unwrap();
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
    async fn a_one_way_stream_ends_with_either_side() {
        let dir = tempfile::tempdir().unwrap();
        let (computer, phone, session, mut events) = linked(&dir).await;
        for computer_leaves in [true, false] {
            let (theirs, ours) = tokio::join!(session.open("screen", "attach", json!({})), async {
                loop {
                    if let Some(Event::Stream(incoming)) = events.recv().await {
                        return incoming.stream;
                    }
                }
            });
            let mut theirs = theirs.unwrap();
            // The capture says one thing and is silent after that.
            let (mut capture, given) = duplex(1 << 16);
            let giving = tokio::spawn(ours.give(given, || 0));
            capture.write_all(b"sound").await.unwrap();
            let mut heard = [0; 5];
            theirs.recv.read_exact(&mut heard).await.unwrap();
            // A computer has nothing to say here, which ends nothing.
            theirs.send.finish().unwrap();
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(!giving.is_finished());

            let kept = if computer_leaves {
                drop(theirs);
                (Some(capture), None)
            } else {
                drop(capture);
                (None, Some(theirs))
            };
            timeout(Duration::from_secs(5), giving).await.expect("the end is noticed").unwrap().unwrap();
            if let (_, Some(mut theirs)) = kept {
                assert_eq!(theirs.recv.read(&mut heard).await.unwrap(), None);
            }
        }
        computer.shutdown().await;
        phone.shutdown().await;
    }

    #[tokio::test]
    async fn a_device_hears_that_it_took_nothing_for_too_long() {
        let dir = tempfile::tempdir().unwrap();
        let (computer, phone, session, mut events) = linked(&dir).await;
        let (theirs, ours) = tokio::join!(session.open("screen", "attach", json!({})), async {
            loop {
                if let Some(Event::Stream(incoming)) = events.recv().await {
                    return incoming.stream;
                }
            }
        });
        // It is there all the time, but the phone is made to hear nothing of it.
        let mut theirs = theirs.unwrap();
        let giving = tokio::spawn(ours.give(tokio::io::repeat(1), || 0));
        let read = async { anyhow::Ok(tokio::io::copy(&mut theirs.recv, &mut tokio::io::sink()).await?) };
        let read = timeout(Duration::from_secs(15), read).await.expect("it ends");
        assert!(crate::was_untaken(&read.unwrap_err()));
        assert!(giving.await.unwrap().is_err());
        assert!(!crate::was_untaken(&anyhow!("something else")));
        computer.shutdown().await;
        phone.shutdown().await;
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
    async fn a_call_on_an_ended_session_fails_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two, session, _unanswered) = linked(&dir).await;
        session.close(0u32.into(), "test");
        tokio::time::sleep(Duration::from_millis(100)).await;
        let said = timeout(Duration::from_secs(5), session.call("echo", "ping", json!({}))).await;
        assert!(said.expect("it is known at once").is_err());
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
    pub(super) async fn until_route(node: &Node, peer: &PeerId, route: Route, within: Duration) -> bool {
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

    /// A cable on which everything takes `late`, and the task that carries it.
    fn slow_cable(late: Duration) -> (DuplexStream, DuplexStream, AbortHandle) {
        let ((near, mut one), (mut other, far)) = (duplex(1 << 16), duplex(1 << 16));
        let task = tokio::spawn(async move {
            let ((mut from_one, mut to_one), (mut from_other, mut to_other)) = (split(&mut one), split(&mut other));
            tokio::join!(carry(&mut from_one, &mut to_other, late), carry(&mut from_other, &mut to_one, late))
        });
        (near, far, task.abort_handle())
    }

    async fn carry(from: &mut (impl AsyncRead + Unpin), to: &mut (impl AsyncWrite + Unpin), late: Duration) {
        let (queue, mut waiting) = mpsc::unbounded_channel();
        let reading = async move {
            loop {
                let mut part = vec![0; 1 << 14];
                let read = from.read(&mut part).await.unwrap_or(0);
                part.truncate(read);
                if read == 0 || queue.send((tokio::time::Instant::now() + late, part)).is_err() {
                    return;
                }
            }
        };
        let writing = async {
            while let Some((due, part)) = waiting.recv().await {
                tokio::time::sleep_until(due).await;
                to.write_all(&part).await.unwrap();
            }
        };
        tokio::join!(reading, writing);
    }

    /// Whether the other device is here, each time that was said until now.
    fn told(events: &mut mpsc::UnboundedReceiver<Event>) -> Vec<bool> {
        std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|event| match event {
                Event::Connected(_) => Some(true),
                Event::Disconnected(_) => Some(false),
                _ => None,
            })
            .collect()
    }

    /// Two devices that talk over a quick link, the one that dials first.
    async fn dialer_and_other(dir: &TempDir) -> [(Node, mpsc::UnboundedReceiver<Event>); 2] {
        let (mut one, mut two) = (offline_node("one", dir).await, offline_node("two", dir).await);
        if two.0.id() < one.0.id() {
            std::mem::swap(&mut one, &mut two);
        }
        introduce(&one.0, &two.0);
        introduce(&two.0, &one.0);
        let (near, far) = duplex(1 << 16);
        let (joined, _) = tokio::join!(one.0.add_nearby(near), two.0.add_nearby(far));
        joined.unwrap();
        assert!(until_route(&one.0, &two.0.id(), Route::Nearby, Duration::from_secs(10)).await);
        assert!(until_route(&two.0, &one.0.id(), Route::Nearby, Duration::from_secs(10)).await);
        [one, two]
    }

    /// On a cable slower than the way there was, the old session's end arrives before the answer
    /// on the new one.
    #[tokio::test]
    async fn a_session_that_moves_onto_a_cable_is_one_session_and_never_gone() {
        let dir = tempfile::tempdir().unwrap();
        let [(one, mut one_events), (two, mut two_events)] = dialer_and_other(&dir).await;
        assert_eq!((told(&mut one_events), told(&mut two_events)), (vec![true], vec![true]));

        let (near, far, _cable) = slow_cable(Duration::from_millis(20));
        let (joined, _) = tokio::join!(one.add_cable(near), two.add_cable(far));
        joined.unwrap();
        assert!(until_route(&one, &two.id(), Route::Cable, Duration::from_secs(10)).await);
        // Another session would follow within a few answers of the cable.
        sleep(Duration::from_millis(500)).await;
        assert_eq!((told(&mut one_events), told(&mut two_events)), (vec![true], vec![true]));
        one.shutdown().await;
        two.shutdown().await;
    }

    #[tokio::test]
    async fn a_cable_pulled_out_while_the_session_moves_onto_it_is_noticed_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let [(one, mut one_events), (two, _two_events)] = dialer_and_other(&dir).await;
        told(&mut one_events);
        let before = one.session(&two.id()).unwrap();

        let (near, far, cable) = slow_cable(Duration::from_millis(300));
        let (joined, _) = tokio::join!(one.add_cable(near), two.add_cable(far));
        joined.unwrap();
        // The other device has the new session, and its answer never arrives.
        timeout(Duration::from_secs(10), before.closed()).await.unwrap();
        cable.abort();
        let pulled = std::time::Instant::now();
        assert!(until_route(&one, &two.id(), Route::Nearby, Duration::from_secs(10)).await, "back on the way there was");
        assert!(pulled.elapsed() < Duration::from_secs(3), "after {:?}", pulled.elapsed());
        assert_eq!(told(&mut one_events), [false, true]);
        one.shutdown().await;
        two.shutdown().await;
    }

    #[tokio::test]
    async fn strangers_on_the_cable_make_room_and_never_a_linked_computer() {
        let dir = tempfile::tempdir().unwrap();
        let (phone, _phone_events) = offline_node("phone", &dir).await;
        let (linked, _linked_events) = offline_node("linked", &dir).await;
        introduce(&phone, &linked);
        introduce(&linked, &phone);
        let mut idle = Vec::new();
        let mut plug = async |id: PeerId| {
            let (mut near, far) = duplex(1 << 16);
            let (_, taken) = tokio::join!(nearby::introduce(&mut near, id), phone.add_cable(far));
            assert_eq!(taken.unwrap(), id);
            idle.push(near);
        };
        plug(linked.id()).await;
        let strangers: Vec<PeerId> = (0..MAX_STRANGERS + 2).map(|_| iroh::SecretKey::generate().public()).collect();
        for id in &strangers {
            plug(*id).await;
        }
        let kept: Vec<bool> = strangers.iter().map(|id| phone.has_cable(id)).collect();
        assert_eq!(kept, [false, false, true, true, true, true]);
        assert!(phone.has_cable(&linked.id()));
        phone.shutdown().await;
        linked.shutdown().await;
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
