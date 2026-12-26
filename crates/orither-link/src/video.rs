//! Live video that stays live: the phone sends a picture only once the computer
//! has taken the ones before it, and drops pictures rather than let them queue,
//! so a slow moment on the link costs a few pictures instead of a delay that
//! never goes away.
//!
//! The video is scrcpy's stream: a four-byte codec id, then packets, each a
//! twelve-byte header (flags and the time the picture was taken, then the data's
//! length) and the data. A session packet, which gives a new size, is the header
//! alone.
//!
//! A receiver asks for pacing when it attaches. A sender that paces starts with
//! [`PACED`] before the codec id, and one that cannot simply starts with the
//! codec id, so the receiver knows whether to confirm. It confirms after every
//! read with the number of bytes it has taken in all, as a big-endian u64. The
//! sender lets the oldest unconfirmed bytes wait little longer than the quickest
//! confirmation it saw lately, and holds everything else back meanwhile. A
//! picture held back too long is dropped, with every other one waiting before
//! the newest key frame. When no key frame waits, the sender sends [`SKIPPED`]
//! and drops every picture until a key frame comes, which the receiver should
//! ask for.
//!
//! The phone paces its screen this way, and the computer paces the Wireless Monitor
//! the same way in the other direction. There the encoder is the sender's own, so
//! [`pace_over`] tells it what the pacer saw, through [`Sending`]: a key frame
//! is wanted the moment pictures are skipped, with no round trip, and drops and late
//! confirmations drive the bit rate ([`crate::rate::BitRate`]).

use std::{collections::VecDeque, io, sync::Mutex, time::Duration};

use anyhow::Result;
use iroh::endpoint::WriteError;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::Notify,
    time::{Instant, sleep_until},
};

use crate::{
    session::Duplex,
    untaken::{self, Untaken},
};

/// What a pacing sender writes first.
pub const PACED: [u8; 4] = *b"pace";
/// A packet header with every flag set and nothing after it: pictures were dropped,
/// and the next one is a key frame.
pub const SKIPPED: [u8; HEADER] = [0xE0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// scrcpy's codec id for H.264, the first four bytes of a video stream.
pub const H264: [u8; 4] = *b"h264";

const HEADER: usize = 12;
const SESSION: u8 = 0x80;
const CONFIG: u8 = 0x40;
const KEY: u8 = 0x20;
/// The flags take the top bits of a packet's first eight bytes, the time the rest.
const PTS: u64 = (1 << 61) - 1;

/// One packet as scrcpy frames it: flags and the picture's time in microseconds, the
/// data's length, then the data. Configuration (SPS/PPS) goes in a packet of its own.
pub fn packet(config: bool, key: bool, pts: u64, data: &[u8]) -> Vec<u8> {
    let flags = if config { CONFIG } else { 0 } | if key { KEY } else { 0 };
    let mut bytes = Vec::with_capacity(HEADER + data.len());
    bytes.extend_from_slice(&((u64::from(flags) << 56) | (pts & PTS)).to_be_bytes());
    bytes.extend_from_slice(&(data.len() as u32).to_be_bytes());
    bytes.extend_from_slice(data);
    bytes
}

/// A session packet: the pictures have this size from here on.
pub fn session(width: u32, height: u32) -> [u8; HEADER] {
    let mut bytes = [0; HEADER];
    bytes[0] = SESSION;
    bytes[4..8].copy_from_slice(&width.to_be_bytes());
    bytes[8..12].copy_from_slice(&height.to_be_bytes());
    bytes
}

/// What a sender that encodes the video itself hears while it paces, so that it can
/// change the encoder at once rather than wait for the receiver to ask.
pub trait Sending: Send {
    /// Pictures were dropped and none that waited was a key frame: make the next one a
    /// key frame. Asked again while it does not come.
    fn key_frame(&mut self) {}
    /// Pictures were dropped because the link could not take them in time.
    fn dropped(&mut self) {}
    /// The receiver confirmed what was sent, `late` after the quickest lately.
    fn confirmed(&mut self, _late: Duration) {}
    /// What the link delivered lately, in bytes a second, by the same confirmation, and the bytes
    /// that wait for it or are on their way. It carries more when little was sent, so the rate is
    /// its measure only while confirmations are late.
    fn delivers(&mut self, _late: Duration, _rate: f64, _waiting: u64) {}
}

/// A sender with nobody to tell, such as the phone, whose encoder is scrcpy's.
impl Sending for () {}

/// What the pacer saw, for [`Sending`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum Heard {
    KeyFrame,
    Dropped,
    Confirmed(Duration),
    Delivers(Duration, f64, u64),
}

/// How much longer than the quickest confirmation lately the oldest unconfirmed
/// bytes may take before the sender holds back: at least this, and at least that
/// quickest confirmation again, as a round trip over Wi-Fi and the internet swings
/// between one and two times its best.
const SLACK: Duration = Duration::from_millis(250);
/// What the sender assumes before the first confirmation.
const FIRST_CONFIRMATION: Duration = Duration::from_millis(200);
/// How long a picture may wait to be sent before the waiting ones are dropped. Each
/// drop costs a key frame, which on a slow link is a wait of its own.
const STALE: Duration = Duration::from_millis(400);
/// How far back the quickest confirmation counts, so that a slower route is learnt.
const REMEMBER: Duration = Duration::from_secs(3);
/// What may be on its way at least, however slow the link seemed, so that a
/// quicker one is found out.
const LEAST_IN_FLIGHT: u64 = 32 * 1024;
/// How far back the best delivery rate counts.
const RATE_OVER: Duration = Duration::from_secs(2);
/// How often a sender still waiting for a key frame says so again, in case the
/// receiver's first request for one went nowhere.
const SKIPPED_AGAIN: Duration = Duration::from_secs(1);

struct Waiting {
    bytes: Vec<u8>,
    flags: u8,
    since: Instant,
}

impl Waiting {
    /// A picture, as against the codec id, a size or the codec's configuration,
    /// which every picture after them needs.
    fn picture(&self) -> bool {
        self.flags & (SESSION | CONFIG) == 0
    }

    fn key(&self) -> bool {
        self.picture() && self.flags & KEY != 0
    }
}

/// Decides what goes out when. Time comes in from outside, so it can be tested.
#[derive(Default)]
struct Pacer {
    waiting: VecDeque<Waiting>,
    /// Bytes handed to the link so far, and how many the receiver confirmed.
    sent: u64,
    confirmed: u64,
    /// Where each unconfirmed piece ends, when it was handed over, and how much the
    /// receiver had confirmed by then.
    unconfirmed: VecDeque<(u64, Instant, u64)>,
    /// When the receiver last confirmed anything.
    confirmed_at: Option<Instant>,
    /// How long recent confirmations took.
    delays: VecDeque<(Instant, Duration)>,
    /// Recent delivery rates in bytes a second: what the receiver confirmed while a
    /// piece was on its way, over the time it took.
    rates: VecDeque<(Instant, f64)>,
    skipping: bool,
    /// When the receiver last heard that pictures were dropped.
    skipped_at: Option<Instant>,
    ended: bool,
    /// For the sender's encoder, oldest first.
    heard: Vec<Heard>,
}

impl Pacer {
    /// Takes a packet to send.
    fn arrive(&mut self, flags: u8, bytes: Vec<u8>, now: Instant) {
        let waiting = Waiting { bytes, flags, since: now };
        if self.skipping && waiting.picture() {
            if !waiting.key() {
                if self.skipped_at.is_none_or(|at| now.duration_since(at) >= SKIPPED_AGAIN) {
                    self.skipped(now);
                }
                return;
            }
            self.skipping = false;
        }
        self.waiting.push_back(waiting);
    }

    /// Tells the receiver, before anything else, that pictures were dropped.
    fn skipped(&mut self, now: Instant) {
        self.skipping = true;
        self.skipped_at = Some(now);
        self.heard.push(Heard::KeyFrame);
        if self.waiting.front().is_none_or(|first| first.bytes != SKIPPED) {
            self.waiting.push_front(Waiting { bytes: SKIPPED.to_vec(), flags: SKIPPED[0], since: now });
        }
    }

    fn confirm(&mut self, total: u64, now: Instant) {
        if total <= self.confirmed {
            return;
        }
        self.confirmed = total;
        self.confirmed_at = Some(now);
        let mut handed = None;
        while self.unconfirmed.front().is_some_and(|&(end, _, _)| end <= total) {
            handed = self.unconfirmed.pop_front().map(|(_, at, then)| (at, then));
        }
        if let Some((at, then)) = handed {
            let took = now.duration_since(at);
            let quickest = self.delays.iter().map(|&(_, delay)| delay).min().unwrap_or(took);
            let late = took.saturating_sub(quickest);
            self.heard.push(Heard::Confirmed(late));
            self.delays.push_back((now, took));
            if !took.is_zero() {
                self.rates.push_back((now, (total - then) as f64 / took.as_secs_f64()));
            }
            if let Some(rate) = self.rate() {
                let waiting = self.waiting.iter().map(|waiting| waiting.bytes.len() as u64).sum::<u64>() + self.sent - self.confirmed;
                self.heard.push(Heard::Delivers(late, rate, waiting));
            }
        }
        while self.delays.front().is_some_and(|&(when, _)| now.duration_since(when) > REMEMBER) {
            self.delays.pop_front();
        }
        while self.rates.front().is_some_and(|&(when, _)| now.duration_since(when) > RATE_OVER) {
            self.rates.pop_front();
        }
    }

    /// What the link delivers, in bytes a second: the best rate lately, as a moment
    /// with little to send says nothing about the link.
    fn rate(&self) -> Option<f64> {
        self.rates.iter().map(|&(_, rate)| rate).reduce(f64::max)
    }

    /// Whether `next` bytes may go now. One piece may always be on its way. More may
    /// while the oldest of them is not overdue, and while together they are what the
    /// link delivers in that time, twice over so that it can show it carries more.
    fn may_send(&self, now: Instant, next: usize) -> bool {
        let Some(&(_, oldest, _)) = self.unconfirmed.front() else { return true };
        let quickest = self.delays.iter().map(|&(_, delay)| delay).min().unwrap_or(FIRST_CONFIRMATION);
        if now.duration_since(oldest) > quickest + SLACK.max(quickest) {
            return false;
        }
        let Some(rate) = self.rate() else { return true };
        let allowed = (2.0 * rate * (quickest + SLACK.max(quickest)).as_secs_f64()) as u64;
        self.sent - self.confirmed + next as u64 <= allowed.max(LEAST_IN_FLIGHT)
    }

    /// Drops the pictures that waited too long, up to the newest key frame.
    fn drop_stale(&mut self, now: Instant) {
        let oldest = self.waiting.iter().find(|waiting| waiting.picture());
        if oldest.is_none_or(|oldest| now.duration_since(oldest.since) < STALE) {
            return;
        }
        self.heard.push(Heard::Dropped);
        match self.waiting.iter().rposition(Waiting::key) {
            Some(key) => {
                let mut index = 0;
                self.waiting.retain(|waiting| {
                    index += 1;
                    index > key || !waiting.picture()
                });
            }
            None => {
                self.waiting.retain(|waiting| !waiting.picture());
                self.skipped(now);
            }
        }
    }

    /// The next bytes to hand to the link, if any may go now.
    fn next(&mut self, now: Instant) -> Option<Vec<u8>> {
        self.drop_stale(now);
        if !self.may_send(now, self.waiting.front()?.bytes.len()) {
            return None;
        }
        let waiting = self.waiting.pop_front()?;
        self.sent += waiting.bytes.len() as u64;
        self.unconfirmed.push_back((self.sent, now, self.confirmed));
        Some(waiting.bytes)
    }

    /// When pictures waiting now would go stale, the one change that needs no news.
    /// With a key frame waiting, only the pictures before the newest one can be
    /// dropped. When there are none, as when that key frame is the oldest picture,
    /// nothing changes until news comes, and a deadline already past would have the
    /// writer spin a core until it did.
    fn deadline(&self) -> Option<Instant> {
        let oldest = self.waiting.iter().find(|waiting| waiting.picture())?;
        let droppable = match self.waiting.iter().rposition(Waiting::key) {
            Some(key) => self.waiting.iter().take(key).any(Waiting::picture),
            None => true,
        };
        droppable.then_some(oldest.since + STALE)
    }

    /// Since when the receiver has taken nothing of what waits for it.
    fn untaken_since(&self) -> Option<Instant> {
        let &(_, handed, _) = self.unconfirmed.front()?;
        Some(self.confirmed_at.map_or(handed, |at| at.max(handed)))
    }

    fn done(&self) -> bool {
        self.ended && self.waiting.is_empty()
    }
}

struct Shared {
    pacer: Mutex<Pacer>,
    news: Notify,
}

impl Shared {
    fn change(&self, change: impl FnOnce(&mut Pacer)) {
        change(&mut self.pacer.lock().unwrap());
        self.news.notify_one();
    }
}

/// Sends the video that `source` produces over `stream`, paced, until the video ends
/// or the receiver goes away.
pub async fn send_paced(source: impl AsyncRead + Unpin, stream: Duplex) -> Result<()> {
    send(source, stream, None).await
}

/// [`send_paced`] for a camera, which must not film for nobody: it fails once the receiver takes
/// nothing any more, see [`crate::untaken`]. A screen's window waits for a link that comes back.
pub async fn send_paced_while_taken(source: impl AsyncRead + Unpin, stream: Duplex) -> Result<()> {
    send(source, stream, Some(untaken::PATIENCE)).await
}

async fn send(source: impl AsyncRead + Unpin, stream: Duplex, patience: Option<Duration>) -> Result<()> {
    let Duplex { mut send, recv } = stream;
    let ended = pace(source, &mut send, recv, (), patience).await;
    untaken::told(ended, &mut send)?;
    send.finish()?;
    Ok(())
}

/// [`send_paced`] over any pair of streams, without ending them, for a sender whose encoder
/// follows what the pacer sees.
pub async fn pace_over(
    source: impl AsyncRead + Unpin,
    send: &mut (impl AsyncWrite + Unpin),
    confirmations: impl AsyncRead + Unpin,
    sending: impl Sending,
) -> Result<()> {
    pace(source, send, confirmations, sending, None).await
}

/// Everything [`send_paced`] does but ending the stream, with any streams.
async fn pace(
    mut source: impl AsyncRead + Unpin,
    send: &mut (impl AsyncWrite + Unpin),
    mut confirmations: impl AsyncRead + Unpin,
    mut sending: impl Sending,
    patience: Option<Duration>,
) -> Result<()> {
    let shared = Shared { pacer: Mutex::new(Pacer::default()), news: Notify::new() };
    send.write_all(&PACED).await?;
    // Both sides count the bytes after the codec id, which is never held back.
    let mut codec = [0; 4];
    source.read_exact(&mut codec).await?;
    send.write_all(&codec).await?;

    let reading = async {
        let read = read_packets(&mut source, &shared).await;
        shared.change(|pacer| pacer.ended = true);
        read
    };
    let confirming = async {
        let mut total = [0; 8];
        while whole(confirmations.read_exact(&mut total).await)?.is_some() {
            shared.change(|pacer| pacer.confirm(u64::from_be_bytes(total), Instant::now()));
        }
        Ok(())
    };
    let writing = async {
        loop {
            let news = shared.news.notified();
            let (next, deadline, gives_up, done, heard) = {
                let mut pacer = shared.pacer.lock().unwrap();
                let next = pacer.next(Instant::now());
                let gives_up = patience.and_then(|patience| Some(pacer.untaken_since()? + patience));
                (next, pacer.deadline(), gives_up, pacer.done(), std::mem::take(&mut pacer.heard))
            };
            if gives_up.is_some_and(|at| at <= Instant::now()) {
                return Err(Untaken.into());
            }
            // Outside the lock: the encoder may take a moment.
            for heard in heard {
                match heard {
                    Heard::KeyFrame => sending.key_frame(),
                    Heard::Dropped => sending.dropped(),
                    Heard::Confirmed(late) => sending.confirmed(late),
                    Heard::Delivers(late, rate, waiting) => sending.delivers(late, rate, waiting),
                }
            }
            if let Some(bytes) = next {
                send.write_all(&bytes).await?;
                send.flush().await?;
                continue;
            }
            if done {
                return anyhow::Ok(());
            }
            match deadline.into_iter().chain(gives_up).min() {
                Some(deadline) => tokio::select! {
                    () = news => {}
                    () = sleep_until(deadline) => {}
                },
                None => news.await,
            }
        }
    };
    let ended = tokio::select! {
        // What was read still goes out once the source ends, however it did, but a source never
        // ends for a writer that gave up.
        ended = async { tokio::try_join!(async { anyhow::Ok(reading.await) }, writing) } => ended.and_then(|(read, ())| read),
        // The receiver stopped confirming, so it is gone.
        confirmed = confirming => confirmed,
    };
    // One that closes the stream ends both ways of it, and either may be noticed first.
    ended.or_else(|err| if was_closed(&err) { Ok(()) } else { Err(err) })
}

/// Whether sending failed because the receiver closed the stream, as it does once nobody watches.
fn was_closed(err: &anyhow::Error) -> bool {
    let write = err.downcast_ref::<io::Error>().and_then(|err| err.get_ref()?.downcast_ref::<WriteError>());
    matches!(write, Some(WriteError::Stopped(_)))
}

/// What a read of a fixed length gave, or `None` where the stream had ended.
fn whole(read: io::Result<usize>) -> io::Result<Option<usize>> {
    match read {
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        read => read.map(Some),
    }
}

async fn read_packets(source: &mut (impl AsyncRead + Unpin), shared: &Shared) -> Result<()> {
    while let Some(bytes) = next_packet(source).await? {
        shared.change(|pacer| pacer.arrive(bytes[0], bytes, Instant::now()));
    }
    Ok(())
}

/// The next whole packet of a video stream after its codec id, or `None` once it has ended. One
/// that the end cut short is an error.
pub async fn next_packet(source: &mut (impl AsyncRead + Unpin)) -> Result<Option<Vec<u8>>> {
    let mut header = [0; HEADER];
    if whole(source.read_exact(&mut header).await)?.is_none() {
        return Ok(None);
    }
    let mut bytes = header.to_vec();
    if header[0] & SESSION == 0 {
        let length = u32::from_be_bytes([header[8], header[9], header[10], header[11]]) as usize;
        bytes.resize(HEADER + length, 0);
        source.read_exact(&mut bytes[HEADER..]).await?;
    }
    Ok(Some(bytes))
}

/// Whether a video stream is paced, from its first four bytes, and its codec id.
pub async fn start(recv: &mut (impl AsyncRead + Unpin)) -> Result<(bool, [u8; 4])> {
    let mut first = [0; 4];
    recv.read_exact(&mut first).await?;
    if first != PACED {
        return Ok((false, first));
    }
    recv.read_exact(&mut first).await?;
    Ok((true, first))
}

/// Passes a video stream on to `out` after [`start`], confirming every read when
/// it is paced, until the stream ends.
pub async fn receive(
    recv: &mut (impl AsyncRead + Unpin),
    confirm: Option<&mut (impl AsyncWrite + Unpin)>,
    out: &mut (impl AsyncWrite + Unpin),
) -> Result<()> {
    let (limit, round_trip) = (test_limit(), test_round_trip());
    let mut buffer = vec![0; if limit.is_some() { 4096 } else { 64 * 1024 }];
    let (mut total, mut allowed) = (0u64, Instant::now());
    let mut confirm = confirm;
    // Confirmations held back to stand in for a slow round trip, in order.
    let (mut held, mut jitter) = (VecDeque::<(Instant, u64)>::new(), Jitter::default());
    loop {
        let due = held.front().map(|&(due, _)| due);
        let total_now = tokio::select! {
            read = recv.read(&mut buffer) => {
                let read = read?;
                if read == 0 {
                    return Ok(());
                }
                out.write_all(&buffer[..read]).await?;
                out.flush().await?;
                total += read as u64;
                if let Some(bits_per_second) = limit {
                    // Windows wakes a program up to 16 ms late, which would halve a narrow link.
                    let from = Instant::now().checked_sub(WAKES_WITHIN).map_or(allowed, |from| allowed.max(from));
                    allowed = from + Duration::from_secs_f64(read as f64 * 8.0 / bits_per_second);
                    sleep_until(allowed).await;
                }
                match round_trip {
                    Some(round_trip) => {
                        let after = held.back().map_or(Instant::now(), |&(due, _)| due);
                        held.push_back(((Instant::now() + jitter.around(round_trip)).max(after), total));
                        continue;
                    }
                    None => total,
                }
            }
            () = async { sleep_until(due.unwrap_or_else(Instant::now)).await }, if due.is_some() => {
                held.pop_front().map_or(total, |(_, total)| total)
            }
        };
        // A sender that stopped listening has finished, and the rest still counts.
        if let Some(writer) = confirm.as_deref_mut()
            && writer.write_all(&total_now.to_be_bytes()).await.is_err()
        {
            confirm = None;
        }
    }
}

/// For trying a slow, uneven link without one: `ORITHER_TEST_VIDEO_RTT_MS` holds each
/// confirmation back by 0.6 to 1.7 times that, which the sender takes for the round trip.
fn test_round_trip() -> Option<Duration> {
    let ms: u64 = std::env::var("ORITHER_TEST_VIDEO_RTT_MS").ok()?.parse().ok()?;
    (ms > 0).then(|| Duration::from_millis(ms))
}

/// Uneven delays for [`test_round_trip`], from a small generator of its own.
struct Jitter(u64);

impl Default for Jitter {
    fn default() -> Self {
        Self(0x9E37_79B9_7F4A_7C15)
    }
}

impl Jitter {
    fn around(&mut self, round_trip: Duration) -> Duration {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        let share = 0.6 + (self.0 % 1000) as f64 / 1000.0 * 1.1;
        round_trip.mul_f64(share)
    }
}

/// How much a link of [`test_limit`] makes up for when it was woken late.
const WAKES_WITHIN: Duration = Duration::from_millis(20);

/// For trying a slow link without one: `ORITHER_TEST_VIDEO_KBPS` makes the receiver
/// take video no faster than that, which the sender cannot tell from a slow link.
fn test_limit() -> Option<f64> {
    let kbps: f64 = std::env::var("ORITHER_TEST_VIDEO_KBPS").ok()?.parse().ok()?;
    (kbps > 0.0).then_some(kbps * 1000.0)
}

#[cfg(test)]
mod tests {
    use std::{
        pin::Pin,
        task::{Context, Poll},
    };

    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[tokio::test(start_paused = true)]
    async fn a_camera_stops_once_nobody_confirms_its_pictures_and_a_screen_goes_on() {
        let filming = |mut to: tokio::io::DuplexStream| async move {
            to.write_all(&H264).await.unwrap();
            while to.write_all(&packet(false, true, 0, &[1; 500])).await.is_ok() {
                sleep_until(Instant::now() + 33 * MS).await;
            }
        };
        for (patience, ends) in [(Some(untaken::PATIENCE), true), (None, false)] {
            let (camera, source) = tokio::io::duplex(4096);
            let (mut sent, mut received) = tokio::io::duplex(64 * 1024);
            let (mut confirms, confirmations) = tokio::io::duplex(64);
            tokio::spawn(filming(camera));
            // It takes the pictures for ten seconds, and then nothing.
            let watching = tokio::spawn(async move {
                let (began, mut total, mut buffer) = (Instant::now(), 0, vec![0; 4096]);
                received.read_exact(&mut buffer[..8]).await.unwrap();
                while began.elapsed() < Duration::from_secs(10) {
                    total += received.read(&mut buffer).await.unwrap() as u64;
                    confirms.write_all(&total.to_be_bytes()).await.unwrap();
                }
                (received, confirms)
            });
            let began = Instant::now();
            let sending = pace(source, &mut sent, confirmations, (), patience);
            let sending = tokio::time::timeout(Duration::from_secs(40), sending).await;
            assert_eq!(sending.is_ok(), ends);
            if let Ok(ended) = sending {
                assert!(ended.unwrap_err().is::<Untaken>());
                assert!((14..17).contains(&began.elapsed().as_secs()), "after {:?}", began.elapsed());
            }
            drop(watching.await.unwrap());
        }
    }

    fn picture(key: bool, size: usize) -> (u8, Vec<u8>) {
        let flags = if key { KEY } else { 0 };
        let mut bytes = vec![flags, 0, 0, 0, 0, 0, 0, 0];
        bytes.extend_from_slice(&(size as u32).to_be_bytes());
        bytes.resize(HEADER + size, 1);
        (flags, bytes)
    }

    fn arrive(pacer: &mut Pacer, (flags, bytes): (u8, Vec<u8>), now: Instant) {
        pacer.arrive(flags, bytes, now);
    }

    #[test]
    fn a_quick_receiver_gets_everything_in_order() {
        let (mut pacer, start) = (Pacer::default(), Instant::now());
        for frame in 0..10u32 {
            let now = start + MS * (frame * 16);
            arrive(&mut pacer, picture(frame == 0, 100), now);
            let bytes = pacer.next(now).expect("a picture to send");
            assert_eq!(bytes.len(), HEADER + 100);
            pacer.confirm(pacer.sent, now + 5 * MS);
        }
        assert!(pacer.waiting.is_empty());
        assert!(!pacer.skipping);
    }

    #[test]
    fn a_stalled_receiver_holds_pictures_back_then_skips_to_a_key_frame() {
        let (mut pacer, start) = (Pacer::default(), Instant::now());
        arrive(&mut pacer, picture(true, 100), start);
        assert!(pacer.next(start).is_some());
        pacer.confirm(pacer.sent, start + 10 * MS);

        arrive(&mut pacer, picture(false, 100), start + 20 * MS);
        assert!(pacer.next(start + 20 * MS).is_some());
        // Nothing confirms that one, so the next ones wait, then go stale.
        for frame in 2..10u32 {
            arrive(&mut pacer, picture(false, 100), start + MS * (frame * 16));
        }
        let holding = start + 20 * MS + 10 * MS + SLACK + 20 * MS;
        assert!(holding < start + 32 * MS + STALE);
        assert!(pacer.next(holding).is_none());
        assert_eq!(pacer.waiting.len(), 8);

        let stale = start + 32 * MS + STALE + 10 * MS;
        pacer.confirm(pacer.sent, stale);
        let bytes = pacer.next(stale).expect("the receiver hears about the drop");
        assert_eq!(bytes, SKIPPED);
        assert!(pacer.waiting.is_empty() && pacer.skipping);

        // Until a key frame, pictures are dropped as they come.
        arrive(&mut pacer, picture(false, 100), stale + 10 * MS);
        assert!(pacer.waiting.is_empty());
        arrive(&mut pacer, picture(true, 100), stale + 20 * MS);
        assert!(!pacer.skipping);
        pacer.confirm(pacer.sent, stale + 21 * MS);
        assert_eq!(pacer.next(stale + 21 * MS).map(|bytes| bytes[0]), Some(KEY));
    }

    #[test]
    fn a_sender_without_a_key_frame_says_so_again() {
        let (mut pacer, start) = (Pacer::default(), Instant::now());
        arrive(&mut pacer, picture(true, 100), start);
        assert!(pacer.next(start).is_some());
        arrive(&mut pacer, picture(false, 100), start + 10 * MS);
        let skipped = start + 10 * MS + STALE + 10 * MS;
        pacer.confirm(pacer.sent, skipped);
        assert_eq!(pacer.next(skipped), Some(SKIPPED.to_vec()));
        pacer.confirm(pacer.sent, skipped + MS);
        // Pictures keep coming without a key frame, so the receiver hears again a while later.
        arrive(&mut pacer, picture(false, 100), skipped + SKIPPED_AGAIN - 50 * MS);
        assert!(pacer.next(skipped + SKIPPED_AGAIN - 50 * MS).is_none());
        arrive(&mut pacer, picture(false, 100), skipped + SKIPPED_AGAIN + 50 * MS);
        assert_eq!(pacer.next(skipped + SKIPPED_AGAIN + 50 * MS), Some(SKIPPED.to_vec()));
    }

    #[test]
    fn a_stale_key_frame_that_cannot_go_yet_sets_no_deadline() {
        let (mut pacer, start) = (Pacer::default(), Instant::now());
        // One piece on its way and long unconfirmed, so nothing more may go.
        arrive(&mut pacer, picture(true, 100), start);
        assert!(pacer.next(start).is_some());
        arrive(&mut pacer, picture(true, 100), start + 10 * MS);
        arrive(&mut pacer, picture(false, 100), start + 20 * MS);
        let late = start + 10 * MS + STALE * 2;
        assert!(pacer.next(late).is_none());
        // The oldest waiting picture is the newest key frame: nothing can be dropped,
        // so a deadline, long past, would only have the writer spin.
        assert_eq!(pacer.deadline(), None);
        // A picture before a newer key frame can be dropped, so it sets one.
        arrive(&mut pacer, picture(true, 100), late);
        assert_eq!(pacer.deadline(), Some(start + 10 * MS + STALE));
    }

    #[test]
    fn a_waiting_key_frame_saves_asking_for_one() {
        let (mut pacer, start) = (Pacer::default(), Instant::now());
        arrive(&mut pacer, picture(true, 100), start);
        assert!(pacer.next(start).is_some());
        arrive(&mut pacer, picture(false, 100), start + 10 * MS);
        arrive(&mut pacer, picture(true, 100), start + 20 * MS);
        arrive(&mut pacer, picture(false, 100), start + 30 * MS);
        let stale = start + 10 * MS + STALE + 10 * MS;
        pacer.confirm(pacer.sent, stale);
        let next = pacer.next(stale).expect("the newer key frame");
        assert_eq!(next[0], KEY);
        assert_eq!(pacer.waiting.len(), 1);
        assert!(!pacer.skipping);
    }

    #[test]
    fn the_codec_id_and_sizes_are_never_dropped() {
        let (mut pacer, start) = (Pacer::default(), Instant::now());
        pacer.arrive(CONFIG, b"h264".to_vec(), start);
        assert!(pacer.next(start).is_some());
        arrive(&mut pacer, picture(false, 100), start);
        pacer.arrive(SESSION, vec![SESSION; HEADER], start + MS);
        arrive(&mut pacer, picture(false, 100), start + 2 * MS);
        pacer.confirm(pacer.sent, start + 500 * MS);
        assert_eq!(pacer.next(start + 500 * MS), Some(SKIPPED.to_vec()));
        assert_eq!(pacer.next(start + 500 * MS).map(|bytes| bytes[0]), Some(SESSION));
        assert!(pacer.next(start + 500 * MS).is_none());
    }

    #[test]
    fn what_is_on_its_way_follows_what_the_link_delivers() {
        let (mut pacer, start) = (Pacer::default(), Instant::now());
        // A link that takes 100 kB a second, confirming 10 kB each tenth of a second.
        let mut now = start;
        for _ in 0..12 {
            arrive(&mut pacer, picture(false, 10_000 - HEADER), now);
            assert!(pacer.next(now).is_some());
            now += 100 * MS;
            pacer.confirm(pacer.sent, now);
        }
        assert!(pacer.unconfirmed.is_empty());
        // Big pictures now: one goes, and the next waits, as both are more than the link
        // delivers in the time allowed, twice over.
        let allowed = 2.0 * 100_000.0 * (100 * MS + SLACK.max(100 * MS)).as_secs_f64();
        let big = (allowed * 0.6) as usize;
        arrive(&mut pacer, picture(false, big), now);
        arrive(&mut pacer, picture(false, big), now);
        assert!(pacer.next(now).is_some());
        assert!(pacer.next(now + MS).is_none());
    }

    #[test]
    fn a_slower_route_is_learnt() {
        let (mut pacer, start) = (Pacer::default(), Instant::now());
        // Quick confirmations at first, then a route that takes 300 ms.
        for frame in 0..5u32 {
            let now = start + MS * (frame * 10);
            arrive(&mut pacer, picture(frame == 0, 10), now);
            pacer.next(now);
            pacer.confirm(pacer.sent, now + 5 * MS);
        }
        let mut now = start + Duration::from_secs(1);
        for _ in 0..40 {
            arrive(&mut pacer, picture(true, 10), now);
            if pacer.next(now).is_some() {
                pacer.confirm(pacer.sent, now + 300 * MS);
            }
            now += 300 * MS;
        }
        assert!(pacer.may_send(now + 350 * MS, 10) || pacer.unconfirmed.is_empty());
        let quickest = pacer.delays.iter().map(|&(_, delay)| delay).min().unwrap();
        assert_eq!(quickest, 300 * MS);
    }

    /// scrcpy's stream: the codec id, a size, then a key frame and `count - 1` others.
    fn scrcpy(count: usize, size: usize) -> Vec<u8> {
        let mut stream = b"h264".to_vec();
        stream.extend_from_slice(&[SESSION, 0, 0, 0, 0, 0, 2, 208, 0, 0, 6, 24]);
        for frame in 0..count {
            stream.extend(picture(frame == 0, size).1);
        }
        stream
    }

    #[tokio::test]
    async fn a_quick_receiver_gets_the_whole_stream() {
        let (mut phone, scrcpy_out) = tokio::io::duplex(1 << 20);
        let (mut to_computer, mut from_phone) = tokio::io::duplex(1 << 20);
        let (mut confirm, confirmations) = tokio::io::duplex(1 << 10);
        let sent = scrcpy(30, 1000);
        let expected = sent.clone();
        tokio::spawn(async move {
            phone.write_all(&sent).await.unwrap();
        });
        let sending = tokio::spawn(async move { pace_over(scrcpy_out, &mut to_computer, confirmations, ()).await });
        let (paced, codec) = start(&mut from_phone).await.unwrap();
        assert!(paced);
        let mut out = codec.to_vec();
        receive(&mut from_phone, Some(&mut confirm), &mut out).await.unwrap();
        assert_eq!(out, expected);
        sending.await.unwrap().unwrap();
    }

    // On a paused clock, so that it does not hang on the system timer: Windows' ticks of
    // about 15.6 ms stretched the 16 ms between pictures, and the test failed there.
    #[tokio::test(start_paused = true)]
    async fn a_slow_receiver_gets_fewer_pictures_and_no_delay() {
        let (mut phone, scrcpy_out) = tokio::io::duplex(1 << 20);
        let (mut to_computer, mut from_phone) = tokio::io::duplex(1 << 20);
        let (mut confirm, confirmations) = tokio::io::duplex(1 << 10);
        let filmed = Instant::now();
        tokio::spawn(async move {
            phone.write_all(b"h264").await.unwrap();
            for frame in 0..60 {
                phone.write_all(&picture(frame % 30 == 0, 2000).1).await.unwrap();
                tokio::time::sleep(16 * MS).await;
            }
        });
        tokio::spawn(async move { pace_over(scrcpy_out, &mut to_computer, confirmations, ()).await });
        assert!(start(&mut from_phone).await.unwrap().0);

        let (mut flags, mut total) = (Vec::new(), 0u64);
        loop {
            let mut header = [0; HEADER];
            if from_phone.read_exact(&mut header).await.is_err() {
                break;
            }
            let length = if header == SKIPPED { 0 } else { u32::from_be_bytes([header[8], header[9], header[10], header[11]]) };
            from_phone.read_exact(&mut vec![0; length as usize]).await.unwrap();
            total += (HEADER + length as usize) as u64;
            let _ = confirm.write_all(&total.to_be_bytes()).await;
            flags.push(header[0]);
            // Five times slower than the pictures come.
            tokio::time::sleep(80 * MS).await;
        }
        assert!(flags.contains(&SKIPPED[0]), "{flags:?}");
        assert!(flags.len() < 30, "{flags:?}");
        for pair in flags.windows(2) {
            if pair[0] == SKIPPED[0] {
                assert_ne!(pair[1] & KEY, 0, "a picture after a drop needs no picture before it");
            }
        }
        // The last picture was filmed a second in, and arrives soon after.
        assert!(filmed.elapsed() < Duration::from_millis(2000), "{:?}", filmed.elapsed());
    }

    /// As on a phone: key frames come only when the receiver asks for one, with a
    /// cooldown between requests like the window's.
    #[tokio::test]
    async fn a_slow_receiver_that_asks_for_key_frames_keeps_getting_pictures() {
        let (mut phone, scrcpy_out) = tokio::io::duplex(1 << 20);
        let (mut to_computer, mut from_phone) = tokio::io::duplex(1 << 20);
        let (mut confirm, confirmations) = tokio::io::duplex(1 << 10);
        let (ask, mut asked) = tokio::sync::mpsc::unbounded_channel::<()>();
        tokio::spawn(async move {
            phone.write_all(b"h264").await.unwrap();
            for frame in 0..150 {
                let key = frame == 0 || asked.try_recv().is_ok();
                phone.write_all(&picture(key, if key { 6000 } else { 2000 }).1).await.unwrap();
                tokio::time::sleep(16 * MS).await;
            }
        });
        tokio::spawn(async move { pace_over(scrcpy_out, &mut to_computer, confirmations, ()).await });
        assert!(start(&mut from_phone).await.unwrap().0);

        let (mut pictures, mut asked_at, mut last) = (0, None::<Instant>, Instant::now());
        let mut total = 0u64;
        loop {
            let mut header = [0; HEADER];
            if from_phone.read_exact(&mut header).await.is_err() {
                break;
            }
            if header == SKIPPED {
                if asked_at.is_none_or(|at| at.elapsed() >= 500 * MS) {
                    asked_at = Some(Instant::now());
                    let _ = ask.send(());
                }
            } else {
                let length = u32::from_be_bytes([header[8], header[9], header[10], header[11]]) as usize;
                from_phone.read_exact(&mut vec![0; length]).await.unwrap();
                total += length as u64;
                pictures += 1;
                last = Instant::now();
            }
            total += HEADER as u64;
            let _ = confirm.write_all(&total.to_be_bytes()).await;
            tokio::time::sleep(60 * MS).await;
        }
        // Two and a half seconds of pictures at a sixth of their pace: a picture now
        // and then all the way through, rather than none after the first drop.
        assert!(pictures >= 8, "only {pictures} pictures");
        assert!(last.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn the_encoder_hears_of_skips_drops_and_lateness() {
        let (mut pacer, start) = (Pacer::default(), Instant::now());
        arrive(&mut pacer, picture(true, 100), start);
        assert!(pacer.next(start).is_some());
        pacer.confirm(pacer.sent, start + 10 * MS);
        // The picture and its header took 10 ms.
        let quickly = 112.0 / 0.01;
        assert_eq!(pacer.heard, [Heard::Confirmed(Duration::ZERO), Heard::Delivers(Duration::ZERO, quickly, 0)]);
        pacer.heard.clear();
        arrive(&mut pacer, picture(false, 100), start + 20 * MS);
        assert!(pacer.next(start + 20 * MS).is_some());
        arrive(&mut pacer, picture(false, 100), start + 36 * MS);
        // Nothing confirms; the waiting picture goes stale with no key frame behind it.
        let stale = start + 36 * MS + STALE + MS;
        assert!(pacer.next(stale).is_none());
        assert_eq!(pacer.heard, [Heard::Dropped, Heard::KeyFrame]);
        pacer.heard.clear();
        // The confirmation finally comes, 400 ms later than the quickest.
        pacer.confirm(pacer.sent, start + 20 * MS + 410 * MS);
        // Only word of the drop still waits.
        assert_eq!(pacer.heard, [Heard::Confirmed(400 * MS), Heard::Delivers(400 * MS, quickly, SKIPPED.len() as u64)]);
    }

    #[test]
    fn packets_are_framed_as_scrcpy_frames_them() {
        let config = packet(true, false, 0, &[0, 0, 0, 1, 0x67]);
        assert_eq!(config[0], CONFIG);
        assert_eq!(&config[8..12], &5u32.to_be_bytes());
        let key = packet(false, true, 16_667, &[7; 3]);
        assert_eq!(key[0], KEY);
        assert_eq!(u64::from_be_bytes(key[..8].try_into().unwrap()) & PTS, 16_667);
        assert_eq!(key.len(), HEADER + 3);
        let size = session(2560, 1600);
        assert_eq!(size[0], SESSION);
        assert_eq!(&size[4..8], &2560u32.to_be_bytes());
        assert_eq!(&size[8..12], &1600u32.to_be_bytes());
    }

    #[tokio::test]
    async fn packets_are_taken_whole_and_one_cut_short_not_at_all() {
        let whole = packet(false, true, 16_667, &[7; 300]);
        let mut sent = [&session(720, 1600)[..], &whole, &whole[..200]].concat();
        let mut source = sent.as_slice();
        assert_eq!(next_packet(&mut source).await.unwrap().unwrap(), session(720, 1600));
        assert_eq!(next_packet(&mut source).await.unwrap().unwrap(), whole);
        assert!(next_packet(&mut source).await.is_err());
        sent.truncate(HEADER + whole.len());
        let mut source = &sent[HEADER..];
        assert_eq!(next_packet(&mut source).await.unwrap().unwrap(), whole);
        assert!(next_packet(&mut source).await.unwrap().is_none());
    }

    /// The Wireless Monitor's way round: the computer encodes, and makes a key frame the
    /// moment the pacer skips, so a slow phone gets pictures again without asking.
    #[tokio::test]
    async fn a_sender_that_encodes_makes_key_frames_when_the_pacer_skips() {
        struct Encoder(std::sync::Arc<std::sync::atomic::AtomicUsize>);
        impl Sending for Encoder {
            fn key_frame(&mut self) {
                self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
        let wanted = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (mut encoder, encoded) = tokio::io::duplex(1 << 20);
        let (mut to_phone, mut from_computer) = tokio::io::duplex(1 << 20);
        let (mut confirm, confirmations) = tokio::io::duplex(1 << 10);
        let asks = wanted.clone();
        tokio::spawn(async move {
            encoder.write_all(&H264).await.unwrap();
            let mut answered = 0;
            for frame in 0..150 {
                let asked = asks.load(std::sync::atomic::Ordering::Relaxed);
                let key = frame == 0 || asked > answered;
                answered = asked;
                encoder.write_all(&packet(false, key, frame * 16_667, &vec![1; if key { 6000 } else { 2000 }])).await.unwrap();
                tokio::time::sleep(16 * MS).await;
            }
        });
        tokio::spawn(async move { pace_over(encoded, &mut to_phone, confirmations, Encoder(wanted.clone())).await });
        assert!(start(&mut from_computer).await.unwrap().0);
        let (mut pictures, mut last, mut total) = (0, Instant::now(), 0u64);
        loop {
            let mut header = [0; HEADER];
            if from_computer.read_exact(&mut header).await.is_err() {
                break;
            }
            if header != SKIPPED {
                let length = u32::from_be_bytes([header[8], header[9], header[10], header[11]]) as usize;
                from_computer.read_exact(&mut vec![0; length]).await.unwrap();
                total += length as u64;
                pictures += 1;
                last = Instant::now();
            }
            total += HEADER as u64;
            let _ = confirm.write_all(&total.to_be_bytes()).await;
            // A phone six times slower than the pictures, which never asks for anything.
            tokio::time::sleep(100 * MS).await;
        }
        assert!(pictures >= 8, "only {pictures} pictures");
        assert!(last.elapsed() < Duration::from_millis(500));
    }

    /// A closed stream ends both ways at once, and which of them the sender sees first is chance.
    #[tokio::test]
    async fn a_receiver_that_closes_the_stream_only_ends_it() {
        struct Stopped;
        impl AsyncWrite for Stopped {
            fn poll_write(self: Pin<&mut Self>, _: &mut Context<'_>, bytes: &[u8]) -> Poll<io::Result<usize>> {
                // What announces the video still goes out.
                Poll::Ready(if bytes.len() > 4 { Err(WriteError::Stopped(0u32.into()).into()) } else { Ok(bytes.len()) })
            }
            fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
                Poll::Ready(Ok(()))
            }
            fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
                Poll::Ready(Ok(()))
            }
        }
        let (mut screen, source) = tokio::io::duplex(1 << 16);
        screen.write_all(&scrcpy(1, 1000)).await.unwrap();
        let (_open, confirmations) = tokio::io::duplex(64);
        pace_over(source, &mut Stopped, confirmations, ()).await.unwrap();

        let (_screen, source) = tokio::io::duplex(1 << 16);
        let mut source = b"h264".as_slice().chain(source);
        pace_over(&mut source, &mut tokio::io::sink(), tokio::io::empty(), ()).await.unwrap();

        // A capture that breaks off in the middle of a picture has not ended well.
        let mut cut = std::io::Cursor::new([b"h264".as_slice(), &picture(true, 100).1[..50]].concat());
        let (_open, confirmations) = tokio::io::duplex(64);
        assert!(pace_over(&mut cut, &mut tokio::io::sink(), confirmations, ()).await.is_err());
    }

    #[tokio::test]
    async fn a_paced_stream_announces_itself() {
        let mut paced = std::io::Cursor::new([PACED.as_slice(), b"h264"].concat());
        assert_eq!(start(&mut paced).await.unwrap(), (true, *b"h264"));
        let mut plain = std::io::Cursor::new(b"h264".to_vec());
        assert_eq!(start(&mut plain).await.unwrap(), (false, *b"h264"));
    }
}
