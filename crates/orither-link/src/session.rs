//! A live connection to one paired device.

use std::{
    collections::HashMap,
    fmt,
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use iroh::endpoint::{Connection, ConnectionError, PathList, RecvStream, SendStream, VarInt};
use n0_future::StreamExt;
use serde_json::Value;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, copy},
    sync::{mpsc, oneshot},
    time::{Instant, sleep, timeout},
};

use crate::{
    frame::{self, Frame, StreamHeader},
    node::{Event, IncomingCall, IncomingStream, PING_PATIENCE, Responder},
    place::Place,
    route::Route,
    store::{PeerId, Store},
    untaken::{self, Untaken},
};

/// The notice that says where the other device is now.
const PLACE: (&str, &str) = ("link", "place");

/// More packets heard and pieces of streams than this in a second are a call, a file or a
/// picture. In the lab a file made 84 and more, and a session without one at most 23.
const BUSY: u64 = 25;

/// How long a call waits for its answer. The slowest wait on the person, as `helper/open`
/// does for a minute and more; past this, the other device has stopped answering.
const ANSWER_WITHIN: Duration = Duration::from_secs(150);

/// After so long without a packet the other device is asked whether it is still there.
const QUIET: Duration = Duration::from_secs(2);
const LISTEN_EVERY: Duration = Duration::from_millis(200);

/// The other device answered a call with an error.
#[derive(Debug)]
pub struct RemoteError(pub String);

impl fmt::Display for RemoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RemoteError {}

/// A byte stream to the other device.
pub struct Duplex {
    pub send: SendStream,
    pub recv: RecvStream,
}

impl Duplex {
    /// Pumps bytes both ways between this stream and local I/O until both ends
    /// are done, passing each end-of-file along. A stream that breaks ends the local side too,
    /// so where it matters whether all has come, the other device has to say how much that is.
    pub async fn bridge(
        mut self,
        mut reader: impl AsyncRead + Unpin,
        mut writer: impl AsyncWrite + Unpin,
    ) -> Result<()> {
        let outgoing = async {
            copy(&mut reader, &mut self.send).await?;
            self.send.finish()?;
            anyhow::Ok(())
        };
        let incoming = async {
            let copied = copy(&mut self.recv, &mut writer).await;
            // Also when the other device broke it off: whoever reads the local end hears of it no
            // other way, and would wait for the rest for good.
            writer.shutdown().await?;
            copied?;
            anyhow::Ok(())
        };
        let (sent, received) = tokio::join!(outgoing, incoming);
        sent.and(received)
    }

    /// Sends everything that `file` holds, and ends the stream once the other device has it. When
    /// `file` cannot be read to its end, or this is given up on, the stream breaks off instead, by
    /// which the other device knows that not all has come.
    pub async fn give_whole(self, mut file: impl AsyncRead + Unpin) -> Result<()> {
        let Self { send, recv: _unused } = self;
        let mut send = BreaksOff(send);
        copy(&mut file, &mut send.0).await?;
        send.0.finish()?;
        send.0.stopped().await?;
        Ok(())
    }

    /// Sends what a capture's `reader` gives, for a stream that goes one way. Ends once `reader`
    /// does, or once the other device wants no more, also while there is nothing to send, where
    /// [`Self::bridge`] would wait for the other direction too. It fails once the other device
    /// takes nothing any more, see [`crate::untaken`]: `heard` is what [`Session::heard`] says.
    pub async fn give(self, mut reader: impl AsyncRead + Unpin, heard: impl Fn() -> u64) -> Result<()> {
        // Dropping the other direction would tell the other device that this one stopped listening.
        let Self { mut send, recv: _unused } = self;
        let (unwanted, sent) = (send.stopped(), AtomicU64::new(0));
        let sending = async {
            let mut buffer = vec![0; 8 * 1024];
            loop {
                let read = reader.read(&mut buffer).await?;
                if read == 0 {
                    return Ok(());
                }
                timeout(untaken::PATIENCE, send.write_all(&buffer[..read])).await.map_err(|_| Untaken)??;
                sent.fetch_add(read as u64, Ordering::Relaxed);
            }
        };
        let ended = tokio::select! {
            ended = sending => ended,
            _ = unwanted => return Ok(()),
            () = untaken::silence(|| sent.load(Ordering::Relaxed), heard) => Err(Untaken.into()),
        };
        untaken::told(ended, &mut send)?;
        send.finish()?;
        Ok(())
    }
}

/// Let go of by itself, a stream ends as one does that has said everything. This one breaks off,
/// unless the other device has all of it.
struct BreaksOff(SendStream);

impl Drop for BreaksOff {
    fn drop(&mut self) {
        let _ = self.0.reset(VarInt::from_u32(0));
    }
}

fn selected_route(paths: &PathList<'_>) -> Route {
    let selected = paths.iter().find(|path| path.is_selected());
    selected.map_or(Route::Relay, |path| Route::of_transport(path.remote_addr()))
}

type Waiters = Mutex<HashMap<u64, oneshot::Sender<Result<Value, RemoteError>>>>;

#[derive(Clone)]
pub struct Session {
    inner: Arc<Inner>,
}

struct Inner {
    peer: PeerId,
    /// Whether the connection runs on the cable endpoint, which is all it can run on.
    cable: bool,
    conn: Connection,
    since: Instant,
    store: Arc<Store>,
    outbox: mpsc::UnboundedSender<Frame>,
    waiters: Waiters,
    next_id: AtomicU64,
}

impl Session {
    pub fn peer(&self) -> PeerId {
        self.inner.peer
    }

    /// Whether this session runs over a USB cable.
    pub fn on_cable(&self) -> bool {
        self.inner.cable
    }

    pub(crate) fn age(&self) -> Duration {
        self.inner.since.elapsed()
    }

    /// Whether as much goes over it as a call, a file or a picture needs, with the other
    /// device answering. Takes as long as `watched`.
    pub async fn is_busy(&self, watched: Duration) -> bool {
        // Not bytes: to try a new path alone takes iroh a good many. And not only what is sent:
        // after a loss a file pauses for seconds, while the receipts for it go on arriving.
        let count = || {
            let (stats, heard) = (self.inner.conn.stats(), self.heard());
            (heard, heard + stats.frame_tx.stream + stats.frame_rx.stream)
        };
        let (heard, all) = count();
        sleep(watched).await;
        let now = count();
        now.0 > heard && now.1 - all > BUSY * watched.as_secs()
    }

    /// How much came from the other device so far, in packets. While something is under way, a
    /// number that stands still says that nobody is there any more, long before the connection
    /// ends of it.
    pub fn heard(&self) -> u64 {
        self.inner.conn.stats().udp_rx.datagrams
    }

    /// Returns once nothing comes from the other device any more, not even the answer to a ping. The
    /// connection takes half a minute to end of it, and goes on if the device is back before.
    pub async fn falls_silent(&self) {
        silence(|| self.heard(), || self.ping()).await;
    }

    /// Returns once something comes from the other device.
    pub async fn speaks(&self) {
        let before = self.heard();
        while self.heard() == before {
            sleep(LISTEN_EVERY).await;
        }
    }

    /// Sends a request and waits for the answer.
    pub async fn call(&self, feature: &str, method: &str, body: Value) -> Result<Value> {
        let (feature, method) = (feature.to_owned(), method.to_owned());
        self.exchange(move |id| Frame::Req { id, f: feature, m: method, b: body }).await
    }

    /// Checks that the other device is really still there.
    pub(crate) async fn ping(&self) -> Result<()> {
        self.exchange(|id| Frame::Ping { id }).await.map(drop)
    }

    async fn exchange(&self, request: impl FnOnce(u64) -> Frame) -> Result<Value> {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.inner.waiters.lock().unwrap().insert(id, tx);
        // A call that times out, or whose caller gives up, takes its place in the list with it.
        let _waiting = Waiting { inner: &self.inner, id };
        self.post(request(id))?;
        let answer = tokio::select! {
            biased;
            answer = timeout(ANSWER_WITHIN, rx) => answer,
            // The list was emptied as the connection ended. A call made after that is in it all the same.
            _ = self.closed() => bail!("connection lost"),
        };
        match answer {
            Ok(Ok(result)) => Ok(result?),
            Ok(Err(_)) => Err(anyhow!("connection lost")),
            Err(_) => Err(anyhow!("the other device did not answer")),
        }
    }

    /// Sends a one-way message.
    pub fn notify(&self, feature: &str, method: &str, body: Value) -> Result<()> {
        self.post(Frame::Evt { f: feature.into(), m: method.into(), b: body })
    }

    /// Says where this device is, after it moved.
    pub(crate) fn tell_place(&self, place: &Place) {
        if let Ok(place) = serde_json::to_value(place) {
            let _ = self.notify(PLACE.0, PLACE.1, place);
        }
    }

    /// Opens a byte stream handled by the other device's `feature`.
    pub async fn open(&self, feature: &str, method: &str, body: Value) -> Result<Duplex> {
        let (mut send, recv) = self.inner.conn.open_bi().await.context("opening stream")?;
        let header = StreamHeader { f: feature.into(), m: method.into(), b: body };
        frame::write(&mut send, &header).await.context("writing stream header")?;
        Ok(Duplex { send, recv })
    }

    /// How many calls wait for their answers.
    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        self.inner.waiters.lock().unwrap().len()
    }

    pub fn is_alive(&self) -> bool {
        self.inner.conn.close_reason().is_none()
    }

    /// How data reaches the other device right now.
    pub fn route(&self) -> Route {
        selected_route(&self.inner.conn.paths())
    }

    /// Each way the connection has to the other device, the one in use marked with
    /// a star, with its round trip and what it lost: for finding out why something lags.
    pub fn describe_paths(&self) -> String {
        let paths = self.inner.conn.paths();
        let described: Vec<String> = paths
            .iter()
            .map(|path| {
                let stats = path.stats();
                format!(
                    "{}{:?} {} ms, window {} KiB, lost {}/{}",
                    if path.is_selected() { "*" } else { "" },
                    Route::of_transport(path.remote_addr()),
                    stats.rtt.as_millis(),
                    stats.cwnd / 1024,
                    stats.lost_packets,
                    stats.sent_packets,
                )
            })
            .collect();
        described.join("; ")
    }

    /// Reports each change of [`Self::route`] until the connection ends.
    pub(crate) async fn report_routes(&self, events: mpsc::UnboundedSender<Event>) {
        let mut reported = None;
        let mut paths = self.inner.conn.paths_stream();
        while let Some(paths) = paths.next().await {
            let route = selected_route(&paths);
            if reported.replace(route) != Some(route) {
                let _ = events.send(Event::Route { peer: self.inner.peer, route });
            }
        }
    }

    /// Closing it once more would put this device's own close in the place of what the other
    /// one said when it ended the session, for everybody who asks why.
    pub(crate) fn close(&self, code: VarInt, reason: &'static str) {
        if self.is_alive() {
            self.inner.conn.close(code, reason.as_bytes());
        }
    }

    pub(crate) async fn closed(&self) -> ConnectionError {
        self.inner.conn.closed().await
    }

    fn post(&self, frame: Frame) -> Result<()> {
        self.inner.outbox.send(frame).map_err(|_| anyhow!("connection lost"))
    }

    /// Starts serving an already introduced connection.
    pub(crate) fn spawn(
        peer: PeerId,
        conn: Connection,
        mut send: SendStream,
        mut recv: RecvStream,
        events: mpsc::UnboundedSender<Event>,
        store: Arc<Store>,
        cable: bool,
    ) -> Self {
        let (outbox, mut outgoing) = mpsc::unbounded_channel();
        let session = Self {
            inner: Arc::new(Inner {
                peer,
                cable,
                conn,
                since: Instant::now(),
                store,
                outbox,
                waiters: Mutex::new(HashMap::new()),
                next_id: AtomicU64::new(1),
            }),
        };

        // Weak, so that the writer never keeps a session alive that everyone else let go of.
        let writer = Arc::downgrade(&session.inner);
        tokio::spawn(async move {
            while let Some(frame) = outgoing.recv().await {
                let encoded = match frame::encode(&frame) {
                    Ok(encoded) => encoded,
                    // One frame too large to send must not end the link for everything else.
                    Err(err) => match in_place_of_too_large(&writer, frame, &err) {
                        Some(encoded) => encoded,
                        None => continue,
                    },
                };
                if let Err(err) = frame::write_encoded(&mut send, &encoded).await {
                    // The stream is gone. Closing lets the link notice, and dial again.
                    tracing::debug!("writing to the other device: {err}");
                    if let Some(inner) = writer.upgrade() {
                        Session { inner }.close(0u32.into(), "control stream failed");
                    }
                    break;
                }
            }
        });

        let reader = session.clone();
        let reader_events = events.clone();
        tokio::spawn(async move {
            while let Ok(frame) = frame::read::<Frame>(&mut recv).await {
                reader.dispatch(frame, &reader_events);
            }
            reader.inner.waiters.lock().unwrap().clear();
            reader.close(0u32.into(), "control stream ended");
        });

        let acceptor = session.clone();
        tokio::spawn(async move {
            while let Ok((send, mut recv)) = acceptor.inner.conn.accept_bi().await {
                let (events, alive) = (events.clone(), acceptor.clone());
                tokio::spawn(async move {
                    if let Ok(header) = frame::read::<StreamHeader>(&mut recv).await
                        && alive.is_alive()
                    {
                        let _ = events.send(Event::Stream(IncomingStream {
                            peer,
                            feature: header.f,
                            method: header.m,
                            body: header.b,
                            stream: Duplex { send, recv },
                        }));
                    }
                });
            }
        });

        session
    }

    fn dispatch(&self, frame: Frame, events: &mpsc::UnboundedSender<Event>) {
        let peer = self.inner.peer;
        let event = match frame {
            // It had arrived already when the session ended, and nobody could be answered any more.
            Frame::Req { .. } if !self.is_alive() => return,
            Frame::Req { id, f, m, b } => Event::Call(IncomingCall {
                peer,
                feature: f,
                method: m,
                body: b,
                responder: Responder::new(id, self.inner.outbox.clone()),
            }),
            Frame::Evt { f, m, b } if (f.as_str(), m.as_str()) == PLACE => {
                return self.inner.store.put_place(peer, Place::from(b));
            }
            Frame::Evt { f, m, b } => Event::Notice { peer, feature: f, method: m, body: b },
            Frame::Res { id, b } => return self.settle(id, Ok(b)),
            Frame::Err { id, e } => return self.settle(id, Err(RemoteError(e))),
            Frame::Ping { id } => {
                let _ = self.post(Frame::Pong { id });
                return;
            }
            Frame::Pong { id } => return self.settle(id, Ok(Value::Null)),
            Frame::Hello { .. } => return,
        };
        let _ = events.send(event);
    }

    fn settle(&self, id: u64, result: Result<Value, RemoteError>) {
        settle(&self.inner, id, result);
    }
}

fn settle(inner: &Inner, id: u64, result: Result<Value, RemoteError>) {
    if let Some(waiter) = inner.waiters.lock().unwrap_or_else(PoisonError::into_inner).remove(&id) {
        let _ = waiter.send(result);
    }
}

/// What goes in place of a frame too large to send: an answer says it could not be
/// sent, a call of ours fails here, and a notice is dropped.
fn in_place_of_too_large(inner: &Weak<Inner>, frame: Frame, err: &std::io::Error) -> Option<Vec<u8>> {
    match frame {
        Frame::Res { id, .. } => {
            let e = "the answer was too large to send".to_owned();
            frame::encode(&Frame::Err { id, e }).ok()
        }
        Frame::Req { id, f, m, .. } => {
            tracing::warn!("not sending {f}/{m}: {err}");
            if let Some(inner) = inner.upgrade() {
                settle(&inner, id, Err(RemoteError(format!("{f}/{m} was too large to send"))));
            }
            None
        }
        Frame::Evt { f, m, .. } => {
            tracing::warn!("not sending {f}/{m}: {err}");
            None
        }
        _ => None,
    }
}

/// Returns once nothing is `heard` for [`QUIET`], nor when the other side is then asked for a word.
async fn silence<T>(heard: impl Fn() -> u64, ask: impl Fn() -> T)
where
    T: Future,
{
    loop {
        let before = heard();
        sleep(QUIET).await;
        if heard() == before {
            let _ = timeout(PING_PATIENCE, ask()).await;
            if heard() == before {
                return;
            }
        }
    }
}

/// A call still waiting for its answer, which leaves the list of waiters as it goes.
struct Waiting<'a> {
    inner: &'a Inner,
    id: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.inner.waiters.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.id);
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn only_a_device_that_does_not_answer_has_fallen_silent() {
        let heard = AtomicU64::new(0);
        let hears = || heard.load(Ordering::Relaxed);
        let says = || heard.fetch_add(1, Ordering::Relaxed);
        let minute = Duration::from_secs(60);

        // A still screen sends nothing by itself.
        let answers = async || says();
        assert!(timeout(minute, silence(hears, answers)).await.is_err());
        // Behind a file on a slow link the answer does not come in time, but the file does.
        let sends = async {
            loop {
                sleep(Duration::from_secs(1)).await;
                says();
            }
        };
        tokio::select! {
            () = silence(hears, pending::<()>) => panic!("it is still sending"),
            () = sends => {}
            () = sleep(minute) => {}
        }
        let since = Instant::now();
        silence(hears, pending::<()>).await;
        assert_eq!(since.elapsed(), QUIET + PING_PATIENCE);
    }
}
