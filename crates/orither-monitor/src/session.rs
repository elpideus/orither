//! One Wireless Monitor from opening to closing: the portal session on a thread of its own,
//! which also owns libei, and a capture thread per video stream.
//!
//! The portal and libei are blocking, and the link is async: [`Monitor`] takes orders over
//! a channel, and [`send_video`] bridges the capture to [`orither_link::video`]'s pacer,
//! whose hooks ([`Sending`]) make key frames and drive the bit rate.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow};
use orither_link::{
    Duplex,
    rate::BitRate,
    video::{self, Sending},
};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

use crate::{
    capture::{Capture, Encoder, Frame, Settings},
    input::{Eis, Gesture, Region},
    kscreen,
    portal::{Options as PortalOptions, Portal, Started},
    record::{Action, Record, Translate},
    sidecar::{Failure, Sidecar},
};

pub struct Options {
    pub app_id: Option<String>,
    pub restore_token: Option<String>,
    /// How long the desktop's dialog may wait for the person.
    pub answer_within: Duration,
}

/// What the desktop made.
#[derive(Clone, Debug)]
pub struct Opened {
    /// The output's name, which is also its libei region's.
    pub name: String,
    /// Save it: the next start uses it to skip the dialog, once.
    pub restore_token: Option<String>,
}

/// The pictures a phone asks for.
#[derive(Clone, Copy, Debug)]
pub struct Picture {
    /// The size, which a virtual monitor takes on. 0 by 0 is the stream's own size.
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub kbps: u32,
    /// None tries each encoder in turn.
    pub encoder: Option<Encoder>,
}

enum Order {
    Video(Picture, Sender<Result<Video>>),
    /// The output's size now, as asked of the desktop at that moment.
    Follow { asked: Instant, size: (u32, u32) },
    /// The monitor's resolutions are set up: changes to its size are the person's from here on.
    Settled,
    Input(Record),
    /// The phone went away: let go of what it held.
    Release,
    Close,
}

/// An open monitor. Dropping it closes it, and the desktop removes the output.
pub struct Monitor {
    orders: Sender<Order>,
    pub opened: Opened,
}

impl Monitor {
    /// Asks the desktop for a monitor and waits for it, which takes the person's answer
    /// the first time.
    pub fn open(options: Options) -> Result<Self> {
        let (orders, taken) = mpsc::channel();
        let (tell, told) = mpsc::channel();
        let own = orders.clone();
        thread::Builder::new().name("monitor".into()).spawn(move || {
            let mut portal = match Portal::connect(options.app_id.as_deref()) {
                Ok(portal) => portal,
                Err(err) => return drop(tell.send(Err(err))),
            };
            let asked = PortalOptions {
                restore_token: options.restore_token.as_deref(),
                answer_within: options.answer_within,
                ..PortalOptions::default()
            };
            let started = match portal.start(&asked) {
                Ok(started) => started,
                Err(err) => return drop(tell.send(Err(err))),
            };
            let name = started.streams[0].mapping_id.clone().unwrap_or_default();
            let eis = portal.eis(&started.session).and_then(|socket| Eis::connect(socket, "Orither", &name));
            let eis = eis.inspect_err(|err| tracing::warn!("no input on the monitor: {err:#}")).ok();
            let _ = tell.send(Ok(Opened { name, restore_token: started.restore_token.clone() }));
            run(&portal, &started, eis, &taken, &own);
            portal.close(&started.session);
        })?;
        let opened = told.recv().map_err(|_| anyhow!("the monitor's thread ended"))??;
        Ok(Self { orders, opened })
    }

    /// Starts the pictures, at this size: the desktop resizes the output to it.
    pub fn video(&self, picture: Picture) -> Result<Video> {
        let (reply, answer) = mpsc::channel();
        self.orders.send(Order::Video(picture, reply)).map_err(|_| anyhow!("the monitor is closed"))?;
        answer.recv().map_err(|_| anyhow!("the monitor is closed"))?
    }

    pub fn input(&self, record: Record) {
        let _ = self.orders.send(Order::Input(record));
    }

    pub fn release(&self) {
        let _ = self.orders.send(Order::Release);
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Close);
    }
}

/// What the monitor thread knows of the pictures, to keep them the output's size.
struct Shown {
    /// The video now, to steer.
    steer: Sender<Control>,
    size: (u32, u32),
    since: Instant,
}

fn run(portal: &Portal, started: &Started, mut eis: Option<Eis>, orders: &Receiver<Order>, own: &Sender<Order>) {
    let mut translate = Translate::default();
    let stream = &started.streams[0];
    let name = stream.mapping_id.clone().unwrap_or_default();
    let mut shown: Option<Shown> = None;
    // Once the person turned the output or gave it another resolution, pictures started
    // again (the phone back after a drop) keep that size rather than the phone's.
    let mut size: Option<(u32, u32)> = None;
    let mut region: Option<Region> = None;
    let mut offered = false;
    let mut settled = false;
    loop {
        let order = if eis.is_some() { orders.recv_timeout(Duration::from_millis(20)) } else { orders.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match order {
            Ok(Order::Video(picture, reply)) => {
                let picture = match size {
                    Some((width, height)) => Picture { width, height, ..picture },
                    None => picture,
                };
                let video = portal.pipewire(&started.session).and_then(|fd| Video::start(fd, stream.node, stream.serial, picture));
                if let Ok(video) = &video {
                    shown = Some(Shown { steer: video.control.clone(), size: (video.width, video.height), since: Instant::now() });
                    if !std::mem::replace(&mut offered, true) {
                        let (name, own, native) = (name.clone(), own.clone(), (video.width, video.height));
                        let ready = move || drop(own.send(Order::Settled));
                        let _ = thread::Builder::new().name("monitor modes".into()).spawn(move || kscreen::offer(&name, native, ready));
                    }
                }
                let _ = reply.send(video);
            }
            Ok(Order::Settled) => {
                settled = true;
                // Whatever the person changed meanwhile.
                if let (Some(region), Some(shown)) = (region, shown.as_ref()) {
                    ask_size(&name, region, shown.size, own.clone());
                }
            }
            Ok(Order::Follow { asked, size: wanted }) => {
                // Not while the resolutions are being set up, and not from an answer from before
                // these pictures started, which may tell of the size before.
                if let Some(shown) = shown.as_mut().filter(|shown| settled && asked >= shown.since && shown.size != wanted) {
                    tracing::info!("monitor: the desktop made it {}x{}, so the pictures follow", wanted.0, wanted.1);
                    if shown.steer.send(Control::Resize(wanted.0, wanted.1)).is_ok() {
                        shown.size = wanted;
                        size = Some(wanted);
                    }
                }
            }
            Ok(Order::Input(record)) => {
                if let Some(eis) = eis.as_mut() {
                    for action in translate.record(&record) {
                        act(eis, action);
                    }
                }
            }
            Ok(Order::Release) => {
                if let Some(eis) = eis.as_mut() {
                    for action in translate.release() {
                        act(eis, action);
                    }
                    let _ = eis.release();
                }
            }
            Ok(Order::Close) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        // The compositor's news: pings, and a new device after a resize or a layout change.
        if let Some(socket) = eis.as_mut()
            && let Err(err) = socket.dispatch(Duration::ZERO)
        {
            tracing::warn!("input on the monitor stopped: {err:#}");
            eis = None;
        }
        // A new region: the person may have turned the output or changed its resolution.
        let now = eis.as_ref().and_then(Eis::region);
        if now.is_some() && now != region {
            region = now;
            if let (Some(region), Some(shown)) = (now, shown.as_ref()) {
                ask_size(&name, region, shown.size, own.clone());
            }
        }
    }
}

/// Asks the desktop for the output's size, away from the thread that sends input, and tells
/// the monitor. Without KDE's answer, a region turned the other way than the pictures says
/// the output was turned.
fn ask_size(name: &str, region: Region, pictures: (u32, u32), monitor: Sender<Order>) {
    let (name, asked) = (name.to_owned(), Instant::now());
    let _ = thread::Builder::new().name("monitor size".into()).spawn(move || {
        let size = kscreen::pixel_size(&name).unwrap_or_else(|| turned(region, pictures));
        let _ = monitor.send(Order::Follow { asked, size });
    });
}

/// The pictures' size turned to the region's shape, upright or lying.
fn turned(region: Region, (width, height): (u32, u32)) -> (u32, u32) {
    let lying = |w: u32, h: u32| w > h;
    if region.width == region.height || lying(region.width, region.height) == lying(width, height) {
        (width, height)
    } else {
        (height, width)
    }
}

fn act(eis: &mut Eis, action: Action) {
    let gesture = match action {
        Action::TouchDown { slot, x, y } => Gesture::TouchDown { slot, x, y },
        Action::TouchMove { slot, x, y } => Gesture::TouchMove { slot, x, y },
        Action::TouchUp { slot } => Gesture::TouchUp { slot },
        Action::TouchCancel { slot } => Gesture::TouchCancel { slot },
        Action::PointerMove { x, y } => Gesture::PointerMove { x, y },
        Action::Button { code, pressed } => Gesture::Button { code, pressed },
        // libei scrolls in logical pixels; a notch is about 15 of them on KDE.
        Action::Scroll { dx, dy } => Gesture::Scroll { dx: dx * 15.0, dy: dy * 15.0 },
    };
    if let Err(err) = eis.send(gesture) {
        tracing::debug!("monitor input: {err:#}");
    }
}

pub(crate) enum Control {
    KeyFrame,
    Kbps(u32),
    /// Capture at this size from now on.
    Resize(u32, u32),
}

/// Encoded pictures of the monitor, from a thread of its own, and a way to steer the encoder.
pub struct Video {
    frames: Receiver<Frame>,
    control: Sender<Control>,
    pub encoder: Encoder,
    pub width: u32,
    pub height: u32,
}

impl Video {
    /// Starts the pictures: in a program of its own when this Orither runs from an AppImage
    /// ([`crate::sidecar`]), here otherwise.
    pub(crate) fn start(pipewire: std::os::fd::OwnedFd, node: u32, serial: Option<u64>, picture: Picture) -> Result<Self> {
        if let Some(sidecar) = Sidecar::wanted() {
            match sidecar.start(&pipewire, node, serial, picture) {
                Ok(video) => return Ok(video),
                Err(Failure::Ran(why)) => return Err(why),
                Err(Failure::Absent(why)) => tracing::warn!("no capture helper, so the capture runs here: {why:#}"),
            }
        }
        let (frames_in, frames) = mpsc::channel();
        let (control, controls) = mpsc::channel();
        let (tell, told) = mpsc::channel();
        thread::Builder::new().name("monitor video".into()).spawn(move || {
            let (capture, first, size) = match open_capture(pipewire, node, serial, picture) {
                Ok(opened) => opened,
                Err(err) => return drop(tell.send(Err(err))),
            };
            let _ = tell.send(Ok((capture.encoder(), size)));
            for frame in first {
                if frames_in.send(frame).is_err() {
                    return;
                }
            }
            pump(capture, || controls.try_recv().ok(), |frame| frames_in.send(frame).is_ok());
        })?;
        let (encoder, (width, height)) = told.recv().map_err(|_| anyhow!("the capture did not start"))??;
        Ok(Self { frames, control, encoder, width, height })
    }

    /// A video whose pictures come from elsewhere, such as the capture helper.
    pub(crate) fn from_parts(frames: Receiver<Frame>, control: Sender<Control>, encoder: Encoder, (width, height): (u32, u32)) -> Self {
        Self { frames, control, encoder, width, height }
    }
}

/// Starts the capture and learns its size: as asked, or else the first picture's, which it
/// waits for. Returns what came out on the way.
pub(crate) fn open_capture(pipewire: std::os::fd::OwnedFd, node: u32, serial: Option<u64>, picture: Picture) -> Result<(Capture, Vec<Frame>, (u32, u32))> {
    let mut capture = start_capture(pipewire, node, serial, picture)?;
    let mut first = Vec::new();
    let size = if picture.width > 0 && picture.height > 0 { (picture.width, picture.height) } else { first_pictures(&mut capture, &mut first)? };
    Ok((capture, first, size))
}

/// Hands each picture to `deliver` until it says no more or the capture ends, doing what
/// `next_control` asks on the way.
pub(crate) fn pump(mut capture: Capture, mut next_control: impl FnMut() -> Option<Control>, mut deliver: impl FnMut(Frame) -> bool) {
    loop {
        while let Some(control) = next_control() {
            match control {
                Control::KeyFrame => capture.key_frame(),
                Control::Kbps(kbps) => capture.set_kbps(kbps),
                Control::Resize(width, height) => {
                    if let Err(err) = capture.resize(width, height) {
                        tracing::warn!("the monitor's pictures could not change size: {err:#}");
                        return;
                    }
                }
            }
        }
        match capture.next(Duration::from_millis(50)) {
            Ok(Some(frame)) => {
                if !deliver(frame) {
                    return;
                }
            }
            Ok(None) => {}
            Err(err) => {
                tracing::warn!("the monitor's pictures stopped: {err:#}");
                return;
            }
        }
    }
}

impl Video {
    /// Takes the pictures for `within`, for tools that only count them: packets, bytes and
    /// key frames.
    pub fn drain(&self, within: Duration) -> (u64, u64, u64) {
        let until = Instant::now() + within;
        let (mut packets, mut bytes, mut keys) = (0, 0, 0);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match self.frames.recv_timeout(left) {
                Ok(frame) => {
                    packets += 1;
                    bytes += frame.data.len() as u64;
                    keys += u64::from(frame.key && !frame.config);
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        (packets, bytes, keys)
    }
}

/// Waits for the first picture, keeping what came out on the way, and reads its size.
fn first_pictures(capture: &mut Capture, kept: &mut Vec<Frame>) -> Result<(u32, u32)> {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if let Some(frame) = capture.next(Duration::from_millis(50))? {
            let picture = !frame.config;
            kept.push(frame);
            if picture {
                return capture.size().context("the pictures have no size");
            }
        }
    }
    Err(anyhow!("no picture came within 5 s"))
}

/// The first encoder that starts, in [`Encoder::ALL`]'s order unless one is given.
/// OpenH264 is left out: it cannot keep up (docs/wireless-monitor.md).
fn start_capture(pipewire: std::os::fd::OwnedFd, node: u32, serial: Option<u64>, picture: Picture) -> Result<Capture> {
    // Before looking for encoders, which asks GStreamer's registry.
    crate::capture::init()?;
    let candidates: Vec<Encoder> = match picture.encoder {
        Some(encoder) => vec![encoder],
        None => Encoder::ALL.into_iter().filter(|encoder| *encoder != Encoder::OpenH264 && encoder.present()).collect(),
    };
    let mut last = anyhow!("no H.264 encoder");
    for encoder in candidates {
        // Each try needs its own connection: pipewiresrc takes its copy on connect.
        let fd = pipewire.try_clone().context("pipewire")?;
        let settings = Settings { width: picture.width, height: picture.height, fps: picture.fps, kbps: picture.kbps, encoder };
        match Capture::start(fd, node, serial, &settings) {
            Ok(capture) => {
                tracing::info!("monitor: {} at {}", encoder.name(), if picture.width > 0 { format!("{}x{}", picture.width, picture.height) } else { "the stream's own size".into() });
                return Ok(capture);
            }
            Err(err) => {
                tracing::info!("monitor: {} did not start: {err:#}", encoder.name());
                last = err;
            }
        }
    }
    Err(last)
}

/// Tells the encoder what the pacer saw: key frames at once when it skips, and a bit rate
/// that follows the link.
struct Steer {
    control: Sender<Control>,
    rate: Option<BitRate>,
}

impl Sending for Steer {
    fn key_frame(&mut self) {
        let _ = self.control.send(Control::KeyFrame);
    }

    fn dropped(&mut self) {
        if let Some(bps) = self.rate.as_mut().and_then(|rate| rate.dropped(Instant::now())) {
            tracing::debug!("monitor: {} kbit/s after a drop", bps / 1000);
            let _ = self.control.send(Control::Kbps(bps / 1000));
        }
    }

    fn confirmed(&mut self, late: Duration) {
        if let Some(bps) = self.rate.as_mut().and_then(|rate| rate.arrived(late, Instant::now())) {
            tracing::debug!("monitor: {} kbit/s for how pictures arrive", bps / 1000);
            let _ = self.control.send(Control::Kbps(bps / 1000));
        }
    }
}

/// Sends the monitor's pictures over `stream`, paced, until either side stops: the codec
/// id, the size, then a config packet and a picture per frame, in scrcpy's framing. `top`
/// is the route's bit rate in bits a second, which the encoder started at.
pub async fn send_video(video: Video, stream: Duplex, top: u32) -> Result<()> {
    let Duplex { mut send, recv } = stream;
    send_video_over(video, &mut send, recv, top).await?;
    send.finish()?;
    Ok(())
}

/// [`send_video`] over any pair of streams, such as a pipe that stands for the link.
pub async fn send_video_over(
    video: Video,
    send: &mut (impl AsyncWrite + Unpin),
    confirmations: impl AsyncRead + Unpin,
    top: u32,
) -> Result<()> {
    let Video { frames, control, width, height, .. } = video;
    let (mut into_pacer, from_capture) = tokio::io::duplex(1 << 20);
    let (packets, mut queued) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    // The capture's channel is blocking; this thread only moves packets across.
    thread::spawn(move || {
        while let Ok(frame) = frames.recv() {
            // A new size goes first, for the phone to start its decoder again.
            if let Some((width, height)) = frame.size
                && packets.send(video::session(width, height).to_vec()).is_err()
            {
                return;
            }
            if packets.send(video::packet(frame.config, frame.key, frame.pts, &frame.data)).is_err() {
                return;
            }
        }
    });
    let feeding = async move {
        into_pacer.write_all(&video::H264).await?;
        into_pacer.write_all(&video::session(width, height)).await?;
        while let Some(packet) = queued.recv().await {
            into_pacer.write_all(&packet).await?;
        }
        anyhow::Ok(())
    };
    let steer = Steer { control, rate: BitRate::new(top, Instant::now()) };
    tokio::select! {
        fed = feeding => fed,
        sent = video::pace_over(from_capture, send, confirmations, steer) => sent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_kde_a_region_turned_the_other_way_turns_the_pictures() {
        let region = |width, height| Region { x: 0, y: 0, width, height, scale: 1.5 };
        // The phone's 2400x1080, turned upright in the display settings.
        assert_eq!(turned(region(720, 1600), (2400, 1080)), (1080, 2400));
        // The same shape, at another scale or place: no change.
        assert_eq!(turned(region(1600, 720), (2400, 1080)), (2400, 1080));
        assert_eq!(turned(region(800, 800), (2400, 1080)), (2400, 1080));
    }
}
