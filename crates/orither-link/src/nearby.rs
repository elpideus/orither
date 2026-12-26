//! A route over any byte stream between two devices that are close to each other: a
//! Bluetooth socket, or a USB cable through adb. The platform finds and opens the
//! stream; this only moves QUIC packets over it, which keeps them encrypted and
//! authenticated even when the stream itself is neither.

use std::{
    collections::HashMap,
    io::{self, ErrorKind},
    sync::{Arc, Mutex},
    task::{Context, Poll},
};

use anyhow::{Context as _, Result};
use iroh::{
    EndpointId,
    endpoint::transports::{CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit},
};
use iroh_base::CustomAddr;
use n0_watcher::{Direct, Watchable};
use noq_udp::RecvMeta;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, BufWriter, split},
    sync::mpsc,
};

use crate::store::PeerId;

/// A slow link should lose packets like any network, not hoard them, or the
/// connection's congestion control could not see that it is sending too much.
const QUEUE: usize = 64;
/// A cable carries far more than Bluetooth, and a few thousand packets queue for
/// barely a millisecond on it.
const CABLE_QUEUE: usize = 1024;

const BUFFER: usize = 64 * 1024;

/// The two kinds of byte stream, which rank apart and so have addresses of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Bluetooth, or any other slow link.
    Nearby,
    /// A USB cable, through adb.
    Cable,
}

impl Kind {
    /// Tells these addresses apart from those of any other custom transport.
    const fn transport_id(self) -> u64 {
        match self {
            Kind::Nearby => u64::from_le_bytes(*b"oritherN"),
            Kind::Cable => u64::from_le_bytes(*b"oritherU"),
        }
    }

    fn queue(self) -> usize {
        match self {
            Kind::Nearby => QUEUE,
            Kind::Cable => CABLE_QUEUE,
        }
    }

    /// The kind of link an address of these transports is on.
    pub(crate) fn of(addr: &CustomAddr) -> Option<Self> {
        [Kind::Nearby, Kind::Cable].into_iter().find(|kind| kind.transport_id() == addr.id())
    }
}

/// The address of `peer` on a link. A link has one device at the other end, so
/// its id says all there is to say.
pub(crate) fn address(kind: Kind, peer: &PeerId) -> CustomAddr {
    CustomAddr::from_parts(kind.transport_id(), peer.as_bytes())
}

/// Tells the other end of a fresh stream who this is. A liar gains nothing:
/// the connection on top still proves who it is talking to.
pub(crate) async fn introduce(stream: &mut (impl AsyncRead + AsyncWrite + Unpin), me: PeerId) -> Result<PeerId> {
    stream.write_all(me.as_bytes()).await?;
    stream.flush().await?;
    let mut theirs = [0; 32];
    stream.read_exact(&mut theirs).await?;
    EndpointId::from_bytes(&theirs).context("invalid device id")
}

struct Packet {
    from: CustomAddr,
    data: Vec<u8>,
}

type Links = Arc<Mutex<HashMap<CustomAddr, mpsc::Sender<Vec<u8>>>>>;

#[derive(Debug)]
pub(crate) struct Nearby {
    kind: Kind,
    addrs: Watchable<Vec<CustomAddr>>,
    links: Links,
    /// Where packets go that come in: to the endpoint that was bound last.
    arriving: Arc<Mutex<mpsc::Sender<Packet>>>,
}

impl std::fmt::Debug for Packet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} bytes from {}", self.data.len(), self.from)
    }
}

impl Nearby {
    pub(crate) fn new(me: &PeerId, kind: Kind) -> Self {
        Self {
            kind,
            addrs: Watchable::new(vec![address(kind, me)]),
            links: Links::default(),
            arriving: Arc::new(Mutex::new(mpsc::channel(1).0)),
        }
    }

    pub(crate) fn has_link(&self, peer: &PeerId) -> bool {
        self.links.lock().unwrap().contains_key(&address(self.kind, peer))
    }

    /// Everyone with a stream to here, linked with this device or not.
    pub(crate) fn linked(&self) -> Vec<PeerId> {
        let links = self.links.lock().unwrap();
        links.keys().filter_map(|addr| EndpointId::from_bytes(addr.data().try_into().ok()?).ok()).collect()
    }

    /// Ends the stream to `peer`, if there is one.
    pub(crate) fn detach(&self, peer: &PeerId) {
        self.links.lock().unwrap().remove(&address(self.kind, peer));
    }

    pub(crate) fn address(&self, peer: &PeerId) -> CustomAddr {
        address(self.kind, peer)
    }

    /// Starts carrying packets to and from `peer` over `stream`, until it ends.
    pub(crate) fn attach(&self, peer: &PeerId, stream: impl AsyncRead + AsyncWrite + Send + 'static) {
        let addr = address(self.kind, peer);
        let kind = self.kind;
        let (queue, mut outgoing) = mpsc::channel::<Vec<u8>>(kind.queue());
        // Weak, so that taking the link off the list ends its queue, and with it the stream.
        let this = queue.downgrade();
        self.links.lock().unwrap().insert(addr.clone(), queue);

        let (links, arriving) = (self.links.clone(), self.arriving.clone());
        let (reader, writer) = split(stream);
        // Packets go and come in batches, a call to the system each, not one apiece.
        let (mut reader, mut writer) = (BufReader::with_capacity(BUFFER, reader), BufWriter::with_capacity(BUFFER, writer));
        let from = addr.clone();
        tokio::spawn(async move {
            let sending = async {
                while let Some(frame) = outgoing.recv().await {
                    writer.write_all(&frame).await?;
                    // What else is queued goes in the same write: a cable moves bursts of
                    // video far better in one piece than packet by packet.
                    while let Ok(more) = outgoing.try_recv() {
                        writer.write_all(&more).await?;
                    }
                    writer.flush().await?;
                }
                io::Result::Ok(())
            };
            let receiving = async {
                loop {
                    let mut data = vec![0; usize::from(reader.read_u16().await?)];
                    reader.read_exact(&mut data).await?;
                    let _ = arriving.lock().unwrap().try_send(Packet { from: from.clone(), data });
                }
                #[allow(unreachable_code)]
                io::Result::Ok(())
            };
            let ended = tokio::select! { ended = sending => ended, ended = receiving => ended };
            tracing::info!("{kind:?} link ended: {ended:?}");

            let mut links = links.lock().unwrap();
            if links.get(&addr).is_some_and(|current| this.upgrade().is_some_and(|this| current.same_channel(&this))) {
                links.remove(&addr);
            }
        });
    }
}

impl CustomTransport for Nearby {
    /// Streams outlive the endpoint they carry packets for: another one takes them over.
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        let (arriving, inbox) = mpsc::channel(self.kind.queue());
        *self.arriving.lock().unwrap() = arriving;
        Ok(Box::new(Bound { kind: self.kind, addrs: self.addrs.clone(), links: self.links.clone(), inbox }))
    }
}

#[derive(Debug)]
struct Bound {
    kind: Kind,
    addrs: Watchable<Vec<CustomAddr>>,
    links: Links,
    inbox: mpsc::Receiver<Packet>,
}

impl CustomEndpoint for Bound {
    fn watch_local_addrs(&self) -> Direct<Vec<CustomAddr>> {
        self.addrs.watch()
    }

    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(Sender { kind: self.kind, links: self.links.clone() })
    }

    fn poll_recv(
        &mut self,
        context: &mut Context,
        buffers: &mut [io::IoSliceMut<'_>],
        metas: &mut [RecvMeta],
        infos: &mut [RecvInfo],
    ) -> Poll<io::Result<usize>> {
        let mut packets = Vec::new();
        if std::task::ready!(self.inbox.poll_recv_many(context, &mut packets, buffers.len())) == 0 {
            return Poll::Ready(Err(io::Error::from(ErrorKind::BrokenPipe)));
        }
        let count = packets.len();
        for (index, packet) in packets.into_iter().enumerate() {
            // What is too large to be one of our packets arrives cut short, and QUIC drops it.
            let size = packet.data.len().min(buffers[index].len());
            buffers[index][..size].copy_from_slice(&packet.data[..size]);
            metas[index].len = size;
            metas[index].stride = size;
            infos[index] = RecvInfo::new(packet.from, None);
        }
        Poll::Ready(Ok(count))
    }
}

#[derive(Debug)]
struct Sender {
    kind: Kind,
    links: Links,
}

impl CustomSender for Sender {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        addr.id() == self.kind.transport_id()
    }

    /// With no link to `destination` the packet is lost, as on any other network
    /// that went away, and the path times out by itself.
    fn poll_send(
        &self,
        _context: &mut Context,
        destination: &CustomAddr,
        _source: Option<&CustomAddr>,
        transmit: &Transmit<'_>,
    ) -> Poll<io::Result<()>> {
        if let Some(link) = self.links.lock().unwrap().get(destination) {
            let size = transmit.segment_size.unwrap_or(transmit.contents.len());
            for packet in transmit.contents.chunks(size) {
                let mut frame = Vec::with_capacity(packet.len() + 2);
                frame.extend_from_slice(&(packet.len() as u16).to_be_bytes());
                frame.extend_from_slice(packet);
                let _ = link.try_send(frame);
            }
        }
        Poll::Ready(Ok(()))
    }
}
