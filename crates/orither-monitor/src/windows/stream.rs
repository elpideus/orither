//! The thread behind one screen's video: it takes the newest picture, encodes it, and hands
//! the packets on.

use std::{
    sync::{
        Weak,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow, bail};
use windows::Win32::{
    Graphics::Gdi::HMONITOR,
    System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
};

use super::{
    encode::{Encoder, H264, Settings},
    event::Event,
    grab::Grab,
};
use crate::{
    budget::Budget,
    nv12,
    video::{Control, Frame, Picture, Video},
};

/// How often the last picture goes again while nothing on the screen moves: phones' decoders
/// hold the last few back until more comes.
const AGAIN_AFTER: Duration = Duration::from_millis(100);
/// How long the thread waits at most before it looks at its orders.
const ORDERS_EVERY_MS: u32 = 10;
const FIRST_WITHIN: Duration = Duration::from_secs(5);
/// The longest side the encoders on graphics cards take.
const LONGEST: u32 = 4096;
/// The most pixels the processor encodes in time.
const MOST_ON_PROCESSOR: u32 = 2560 * 1600;

/// Starts the pictures of a monitor at its own size, or a half or a quarter of it where no
/// encoder takes that much, for as long as `open` lives.
pub(crate) fn start(monitor: isize, picture: Picture, open: Weak<()>) -> Result<Video> {
    let (frames_in, frames) = mpsc::channel();
    let (control, controls) = mpsc::channel();
    let (tell, told) = mpsc::channel();
    thread::Builder::new().name("screen video".into()).spawn(move || {
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        match Stream::open(HMONITOR(monitor as _), picture) {
            Ok(mut stream) => {
                let _ = tell.send(Ok((stream.kind, stream.size)));
                if let Err(err) = stream.run(&controls, &frames_in, &open) {
                    tracing::warn!("the screen's pictures stopped: {err:#}");
                }
            }
            Err(err) => drop(tell.send(Err(err))),
        }
        unsafe { RoUninitialize() };
    })?;
    let (encoder, size) = told.recv().map_err(|_| anyhow!("the capture did not start"))??;
    Ok(Video::from_parts(frames, control, encoder, size))
}

/// The last picture, as the encoder takes it.
#[derive(Default)]
struct Last {
    nv12: Vec<u8>,
    halved: Vec<u8>,
    size: (u32, u32),
    /// The one the encoder got before.
    before: Vec<u8>,
}

impl Last {
    /// Takes a picture in, halved until it is no more than `kind` encodes.
    fn take(&mut self, kind: Encoder, bgra: &[u8], stride: usize, size: (u32, u32)) {
        let (mut width, mut height) = (size.0 as usize & !1, size.1 as usize & !1);
        let mut from = (bgra, stride);
        let mut halved = std::mem::take(&mut self.halved);
        let mut spare = Vec::new();
        while too_much(kind, (width as u32, height as u32)) {
            nv12::halve(from.0, from.1, (width, height), &mut spare);
            std::mem::swap(&mut halved, &mut spare);
            // Both sides stay even, so a last odd column or row goes.
            let row = width / 2 * 4;
            (width, height) = ((width / 2) & !1, (height / 2) & !1);
            from = (&halved, row);
        }
        self.nv12.resize(nv12::size(width, height), 0);
        nv12::from_bgra(from.0, from.1, (width, height), &mut self.nv12);
        self.size = (width as u32, height as u32);
        self.halved = halved;
    }

    /// What share of it is new since the encoder last got one.
    fn changed(&mut self) -> f64 {
        let changed = nv12::changed(&self.before, &self.nv12, (self.size.0 as usize, self.size.1 as usize));
        self.before.clone_from(&self.nv12);
        changed
    }
}

fn too_much(kind: Encoder, (width, height): (u32, u32)) -> bool {
    match kind {
        Encoder::Hardware => width.max(height) > LONGEST,
        Encoder::Software => width * height > MOST_ON_PROCESSOR,
    }
}

struct Stream {
    grab: Grab,
    encoder: H264,
    kind: Encoder,
    last: Last,
    /// The pictures' size, which the phone was told.
    size: (u32, u32),
    fps: u32,
    kbps: u32,
}

impl Stream {
    fn open(monitor: HMONITOR, picture: Picture) -> Result<Self> {
        let mut grab = Grab::start(monitor)?;
        let kinds: &[Encoder] = match &picture.encoder {
            Some(kind) => std::slice::from_ref(kind),
            None => &Encoder::ALL,
        };
        // Windows gives a first picture at once, whether or not anything moves.
        let (mut first, until) = (Vec::new(), Instant::now() + FIRST_WITHIN);
        let mut shape = (0, (0, 0));
        while !grab.newest(|bgra, stride, size| {
            first.extend_from_slice(bgra);
            shape = (stride, size);
            Ok(())
        })? {
            if Instant::now() > until {
                bail!("no picture came within {} s", FIRST_WITHIN.as_secs());
            }
            Event::any_of(&[&grab.arrived], 50)?;
        }
        let mut why = anyhow!("no encoder");
        for &kind in kinds {
            let mut last = Last::default();
            last.take(kind, &first, shape.0, shape.1);
            let (width, height) = last.size;
            match H264::start(kind, Settings { width, height, fps: picture.fps, kbps: picture.kbps }) {
                Ok(encoder) => {
                    return Ok(Self { grab, encoder, kind, size: last.size, last, fps: picture.fps, kbps: picture.kbps });
                }
                Err(err) => {
                    tracing::info!("{}: {err:#}", kind.name());
                    why = err;
                }
            }
        }
        Err(why)
    }

    /// Until nobody takes the packets any more, or the screen goes.
    fn run(&mut self, controls: &Receiver<Control>, packets: &Sender<Frame>, open: &Weak<()>) -> Result<()> {
        let started = Instant::now();
        let every = Duration::from_secs(1) / self.fps;
        let (mut fresh, mut key) = (true, true);
        let mut fed: Option<Instant> = None;
        let mut resized = None;
        let mut budget = Budget::new(self.kbps, self.size, self.encoder.follows());
        let mut told_kbps = self.kbps;
        while open.strong_count() > 0 {
            loop {
                match controls.try_recv() {
                    Ok(Control::KeyFrame) => {
                        budget.lost();
                        key = true;
                    }
                    Ok(Control::Kbps(kbps)) => {
                        self.kbps = kbps;
                        budget.set_kbps(kbps);
                    }
                    Ok(Control::Delivers(late, rate, waiting)) => budget.delivers(late, rate, waiting),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                }
            }
            if budget.kbps().abs_diff(told_kbps) > told_kbps / 10 {
                told_kbps = budget.kbps();
                self.encoder.set_kbps(told_kbps);
            }
            let since = fed.map(|fed| fed.elapsed());
            let due = since.is_none_or(|since| since >= every)
                && budget.room(started.elapsed().as_micros() as u64)
                && self.encoder.wants();
            if due {
                let (kind, last) = (self.kind, &mut self.last);
                fresh |= self.grab.newest(|bgra, stride, size| {
                    last.take(kind, bgra, stride, size);
                    Ok(())
                })?;
                if self.last.size != self.size {
                    // The person changed the screen's resolution or turned it.
                    let (width, height) = self.last.size;
                    self.encoder = H264::start(self.kind, Settings { width, height, fps: self.fps, kbps: self.kbps })?;
                    self.size = self.last.size;
                    budget.resized(self.size);
                    resized = Some(self.size);
                    key = true;
                }
                if fresh || key || since.is_none_or(|since| since >= AGAIN_AFTER) {
                    let changed = if fresh && self.encoder.follows() { self.last.changed() } else { 0.0 };
                    let quantizer = budget.quantizer(key, changed);
                    self.encoder.feed(&self.last.nv12, started.elapsed().as_micros() as u64, std::mem::take(&mut key), quantizer)?;
                    fed = Some(Instant::now());
                    fresh = false;
                }
            }
            for mut frame in self.encoder.take()? {
                if !frame.config {
                    budget.took(frame.data.len(), frame.key);
                }
                frame.size = resized.take();
                if packets.send(frame).is_err() {
                    return Ok(());
                }
            }
            // A picture too early for its turn waits here for what is left of it.
            let left = fed.map_or(Duration::ZERO, |fed| every.saturating_sub(fed.elapsed()));
            if left.is_zero() {
                Event::any_of(&[&self.grab.arrived, &self.encoder.told], ORDERS_EVERY_MS)?;
            } else {
                Event::any_of(&[&self.encoder.told], (left.as_millis() as u32).clamp(1, ORDERS_EVERY_MS))?;
            }
        }
        Ok(())
    }
}
