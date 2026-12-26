//! Fits each picture to a narrow link: how coarse the encoder makes it, and whether there is
//! room for one now. A picture then gets softer, and sharpens again a step at a time, instead
//! of coming late.
//!
//! An encoder's own control of its bit rate is not enough. Windows' lets a key frame grow to
//! 230 KB whatever the bit rate is, which takes a link of 2 Mbit/s a second, after which the
//! pacer drops what waited and asks for the next one. So the pictures' quantizers, from 0, which
//! is exact, to 51, are chosen here where the encoder follows them. Where it does not, only
//! [`Budget::room`] and [`Budget::took`] count.
//!
//! Time comes in from outside, in microseconds, so that it can be tested.

use std::time::Duration;

/// The coarsest quantizer H.264 has, and the finest worth its bits on a phone.
const COARSEST: f64 = 51.0;
const FINEST: f64 = 22.0;
/// A picture takes half the bits for each so many steps of its quantizer.
const HALVES_EVERY: f64 = 5.5;
/// What a page full of small text takes for each pixel, were its quantizer 0: about the most a
/// desktop asks for, and assumed until the first key frame tells.
const DENSE: f64 = 54.0;
/// How many seconds of the link a key frame may take, a picture in which something moves, and
/// the sharpening of one in which nothing does. Little of that at first, since a window that
/// opens has to wait for it, and more once nothing has moved for so many microseconds.
const KEY: f64 = 0.06;
const MOVING: f64 = 0.05;
const STILL: f64 = 0.12;
const SETTLED: f64 = 0.25;
const SETTLES_IN: u64 = 1_000_000;
/// How many seconds of the link may be on their way when another picture goes.
const ROOM: f64 = 0.1;
/// Less than this share of a picture changes when a clock ticks or somebody types.
const LITTLE: f64 = 0.02;
/// What part of its bits a picture takes again for one step sharper, until one shows it takes more.
const STEP: f64 = 0.09;
const MOST_STEPS: u32 = 4;

/// The first pictures are made for a link of this many bits a second, and for twice as many each
/// so many seconds that pictures filled it and came in time, until they come late or it is what
/// the route should carry.
const FIRST: f64 = 2_000_000.0;
const DOUBLES_IN: f64 = 0.2;
/// Once they came late, how many seconds it takes: up to what the link has delivered, and beyond.
const DOUBLES_BACK_IN: f64 = 1.0;
const DOUBLES_AGAIN_IN: f64 = 8.0;
const LEAST: f64 = 500_000.0;
/// Pictures this late are waiting for each other: the link delivers all it can. What the next ones
/// are made for then leaves some of it for those that wait.
const LATE: Duration = Duration::from_millis(120);
const LEAVES: f64 = 0.8;
/// Word that a picture came is this old at most, in microseconds, or none came lately.
const LATELY: u64 = 150_000;

pub struct Budget {
    /// Bits a second the pictures are made for, and the most that may be.
    rate: f64,
    most: f64,
    /// When it last had to come down. None while it starts.
    cut: Option<u64>,
    /// When a picture last came in time, and what the link then delivered, in bits a second.
    in_time: Option<u64>,
    carries: f64,
    /// Bits that wait for the link or are on their way, as of `at`: what went out sooner than at
    /// that rate, until word comes of what it really is.
    ahead: f64,
    /// The same whatever word comes, to tell whether pictures filled the link at that rate.
    filling: f64,
    at: u64,
    /// The last picture's quantizer, and the share of it that had changed.
    quantizer: f64,
    changed: f64,
    /// When something last moved.
    moved: u64,
    pixels: f64,
    /// What a whole picture takes were its quantizer 0, by the last key frame, and what one
    /// takes of which all has moved, by the last that moved: mostly far less.
    whole: f64,
    moving: f64,
    /// What one step sharper takes at quantizer 0, by the last that did, and how many steps the
    /// picture that is on its way takes, by what they weigh.
    step: f64,
    steps: f64,
}

impl Budget {
    /// For pictures of this size, from an encoder that `follows` the quantizer or one that keeps
    /// to the bit rate by itself.
    pub fn new(kbps: u32, (width, height): (u32, u32), follows: bool) -> Self {
        let pixels = f64::from(width) * f64::from(height);
        let whole = pixels * DENSE;
        let most = bits(kbps);
        Self {
            rate: if follows { most.min(FIRST) } else { most },
            most,
            cut: None,
            in_time: None,
            carries: 0.0,
            ahead: 0.0,
            filling: 0.0,
            at: 0,
            quantizer: COARSEST,
            changed: 0.0,
            moved: 0,
            pixels,
            whole,
            moving: whole / 4.0,
            step: whole * STEP,
            steps: 0.0,
        }
    }

    /// Pictures of another size from now on.
    #[cfg(windows)]
    pub fn resized(&mut self, (width, height): (u32, u32)) {
        self.pixels = f64::from(width) * f64::from(height);
        self.whole = self.pixels * DENSE;
        self.moving = self.whole / 4.0;
        self.quantizer = COARSEST;
    }

    /// The most the pictures may take from now on.
    pub fn set_kbps(&mut self, kbps: u32) {
        self.most = bits(kbps);
        self.rate = self.rate.min(self.most);
    }

    /// The bit rate the pictures are made for, for an encoder that keeps to one by itself.
    #[cfg(windows)]
    pub fn kbps(&self) -> u32 {
        (self.rate / 1000.0) as u32
    }

    /// The last pictures came this `late`, while the link delivered so many bytes a second. So many
    /// are `waiting` for it or on their way.
    pub fn delivers(&mut self, late: Duration, rate: f64, waiting: u64) {
        self.carries = rate * 8.0;
        let waiting = waiting as f64 * 8.0;
        if late < LATE {
            self.in_time = Some(self.at);
            self.ahead = self.ahead.min(waiting);
            return;
        }
        self.in_time = None;
        self.ahead = waiting;
        // One that went before the last cut, or waited for those that did, says nothing against
        // the rate since.
        let sent = self.at.saturating_sub(late.as_micros() as u64);
        if self.cut.is_some_and(|cut| sent < cut + LATE.as_micros() as u64) {
            return;
        }
        self.cut = Some(self.at);
        self.rate = (self.rate.min(self.carries) * LEAVES).max(LEAST).min(self.most);
    }

    /// Whether the link has taken enough of what went before.
    pub fn room(&mut self, now: u64) -> bool {
        let passed = now.saturating_sub(self.at) as f64 / 1_000_000.0;
        self.at = now;
        // A link that had little to carry has not shown that it carries more.
        let filled = passed.min(self.filling / self.rate);
        self.filling = (self.filling - passed * self.rate).max(0.0);
        self.ahead = (self.ahead - passed * self.rate).max(0.0);
        let doubles_in = if self.cut.is_none() {
            DOUBLES_IN
        } else if self.rate < self.carries * LEAVES {
            DOUBLES_BACK_IN
        } else {
            DOUBLES_AGAIN_IN
        };
        if self.in_time.is_some_and(|at| now.saturating_sub(at) < LATELY) {
            self.rate = (self.rate * (filled / doubles_in).exp2()).min(self.most);
        }
        self.ahead < ROOM * self.rate
    }

    /// The pacer dropped what was waiting for the link, so none of it is on its way.
    pub fn lost(&mut self) {
        self.ahead = 0.0;
        self.filling = 0.0;
    }

    /// The quantizer of the next picture, of which the share `changed` is new.
    pub fn quantizer(&mut self, key: bool, changed: f64) -> u32 {
        let fitting = |bits: f64, seconds: f64| HALVES_EVERY * (bits / (self.rate * seconds)).max(1.0).log2();
        let before = self.quantizer;
        self.changed = changed;
        if key || changed > LITTLE {
            self.moved = self.at;
        }
        self.quantizer = if key {
            fitting(self.whole, KEY).ceil()
        } else {
            let moves = changed > LITTLE;
            let least = if moves { fitting(self.moving * changed, MOVING).ceil() } else { FINEST };
            // More only once the link has shown that it delivers.
            let spare = if moves || self.in_time.is_none() {
                MOVING
            } else if self.at.saturating_sub(self.moved) < SETTLES_IN {
                STILL
            } else {
                SETTLED
            };
            let late = self.ahead / self.rate / ROOM;
            let next = if late > 0.6 {
                self.quantizer + 2.0
            } else {
                // Sharper by as many steps as fit.
                let room = spare * (1.0 - late) * self.rate / self.step;
                let fits = |steps: &f64| weight(self.quantizer, self.quantizer - steps) <= room;
                self.quantizer - (1..=MOST_STEPS).map(f64::from).take_while(fits).last().unwrap_or(0.0)
            };
            next.max(least)
        }
        .clamp(FINEST, COARSEST);
        self.steps = if key || changed > LITTLE { 0.0 } else { weight(before, self.quantizer) };
        self.quantizer as u32
    }

    /// The picture chosen last came out this large.
    pub fn took(&mut self, bytes: usize, key: bool) {
        let bits = bytes as f64 * 8.0;
        self.ahead += bits;
        self.filling += bits;
        let exact = bits / coarseness(self.quantizer);
        if key {
            self.whole = exact;
            self.step = exact * STEP;
        } else if self.changed > LITTLE {
            self.moving = (self.moving + exact / self.changed) / 2.0;
            // A page that came after an empty screen.
            self.whole = self.whole.max(self.moving);
            // Nothing is known yet of the part that is new.
            let known = 1.0 - self.changed.min(1.0);
            self.step = (self.step * known).max(self.whole * STEP);
            return;
        } else if self.steps > 0.0 {
            // A photo takes up to twice that part. One that had been this sharp before takes nothing,
            // which says little of the next.
            self.step = self.step.max(bits / self.steps);
        }
        // What moves next may be new, not only moved.
        self.moving = self.moving.max(self.whole).max(self.pixels * DENSE / 10.0);
    }
}

fn bits(kbps: u32) -> f64 {
    f64::from(kbps.max(1)) * 1000.0
}

/// What share of its bits at quantizer 0 a picture takes at this one.
fn coarseness(quantizer: f64) -> f64 {
    (-quantizer / HALVES_EVERY).exp2()
}

/// What the steps from one quantizer down to a finer one take, in parts of one step at 0.
fn weight(from: f64, to: f64) -> f64 {
    (to as u32..from as u32).map(|quantizer| coarseness(quantizer.into())).sum()
}

#[cfg(test)]
mod tests;
