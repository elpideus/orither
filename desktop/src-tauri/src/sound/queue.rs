//! Sound on its way between the link, which brings it in bursts, and a device, which takes
//! and gives it evenly.

use std::{collections::VecDeque, time::Duration};

/// Raw 16-bit sound, its channels one after the other in each frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub rate: u32,
    pub channels: u16,
}

impl Format {
    pub const fn frame(self) -> usize {
        self.channels as usize * 2
    }

    /// The size of this much sound, in whole frames.
    pub const fn bytes(self, time: Duration) -> usize {
        (self.rate as u64 * time.as_millis() as u64 / 1000) as usize * self.frame()
    }
}

/// How much sound may wait, which is how late it may be.
#[derive(Clone, Copy, Debug)]
pub struct Waiting {
    /// Before a device starts to play, so that a late piece leaves no gap.
    pub first: Duration,
    /// At most. What is older goes, as it would be late for good.
    pub most: Duration,
}

/// Sound waiting to be taken. It keeps to whole frames, however the pieces came.
pub struct Queue {
    bytes: VecDeque<u8>,
    frame: usize,
    first: usize,
    most: usize,
    /// Nothing plays until `first` has come, at the start and after running dry.
    filling: bool,
}

impl Queue {
    pub fn new(format: Format, waiting: Waiting) -> Self {
        let (first, most) = (format.bytes(waiting.first), format.bytes(waiting.most));
        Self { bytes: VecDeque::with_capacity(most), frame: format.frame(), first, most, filling: true }
    }

    pub fn put(&mut self, sound: &[u8]) {
        self.bytes.extend(sound);
        if self.bytes.len() > self.most {
            let excess = (self.bytes.len() - self.first).next_multiple_of(self.frame);
            self.bytes.drain(..excess.min(self.bytes.len()));
        }
    }

    /// Fills `out` for a device, with silence where no sound is due yet.
    pub fn play(&mut self, out: &mut [u8]) {
        if self.filling && self.bytes.len() < self.first {
            return out.fill(0);
        }
        let whole = self.bytes.len() - self.bytes.len() % self.frame;
        let taken = whole.min(out.len());
        for (slot, byte) in out.iter_mut().zip(self.bytes.drain(..taken)) {
            *slot = byte;
        }
        out[taken..].fill(0);
        self.filling = taken < out.len();
    }

    /// Everything that waits, in whole frames.
    pub fn take(&mut self) -> Vec<u8> {
        let whole = self.bytes.len() - self.bytes.len() % self.frame;
        self.bytes.drain(..whole).collect()
    }
}

/// Tells sound worth sending from a silence that has gone on for a while.
pub struct Silence {
    quiet: usize,
    after: usize,
}

impl Silence {
    pub fn new(format: Format, after: Duration) -> Self {
        Self { quiet: 0, after: format.bytes(after) }
    }

    /// Whether this piece belongs to a long silence.
    pub fn goes_on(&mut self, sound: &[u8]) -> bool {
        if sound.iter().any(|&byte| byte != 0) {
            self.quiet = 0;
            return false;
        }
        self.quiet = self.quiet.saturating_add(sound.len());
        self.quiet > self.after
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALL: Format = Format { rate: 16_000, channels: 1 };
    const MUSIC: Format = Format { rate: 48_000, channels: 2 };
    const WAITING: Waiting = Waiting { first: Duration::from_millis(2), most: Duration::from_millis(5) };

    fn played(queue: &mut Queue, bytes: usize) -> Vec<u8> {
        let mut out = vec![9; bytes];
        queue.play(&mut out);
        out
    }

    #[test]
    fn a_moment_of_sound_is_whole_frames() {
        assert_eq!(CALL.bytes(Duration::from_millis(20)), 640);
        assert_eq!(MUSIC.bytes(Duration::from_millis(10)), 1920);
    }

    #[test]
    fn nothing_plays_until_enough_has_come() {
        // 2 ms of a call is 64 bytes.
        let mut queue = Queue::new(CALL, WAITING);
        queue.put(&[1; 40]);
        assert_eq!(played(&mut queue, 32), [0; 32]);
        queue.put(&[1; 40]);
        assert_eq!(played(&mut queue, 32), [1; 32]);
    }

    #[test]
    fn sound_that_runs_dry_waits_for_enough_again() {
        let mut queue = Queue::new(CALL, WAITING);
        queue.put(&[1; 64]);
        assert_eq!(played(&mut queue, 80)[..], [[1; 64].as_slice(), &[0; 16]].concat());
        queue.put(&[2; 32]);
        assert_eq!(played(&mut queue, 32), [0; 32]);
        queue.put(&[2; 32]);
        assert_eq!(played(&mut queue, 32), [2; 32]);
    }

    #[test]
    fn sound_that_piles_up_loses_its_oldest() {
        // 5 ms of a call is 160 bytes.
        let mut queue = Queue::new(CALL, WAITING);
        queue.put(&[1; 160]);
        queue.put(&[2; 64]);
        assert_eq!(played(&mut queue, 64), [2; 64]);
        assert_eq!(played(&mut queue, 2), [0; 2]);
    }

    #[test]
    fn half_a_frame_never_plays() {
        let mut queue = Queue::new(MUSIC, Waiting { first: Duration::ZERO, ..WAITING });
        queue.put(&[1, 2, 3, 4, 5, 6]);
        assert_eq!(played(&mut queue, 8), [1, 2, 3, 4, 0, 0, 0, 0]);
        queue.put(&[7, 8]);
        assert_eq!(queue.take(), [5, 6, 7, 8]);
        assert!(queue.take().is_empty());
    }

    #[test]
    fn a_long_silence_is_told_from_a_pause() {
        let mut silence = Silence::new(CALL, Duration::from_millis(2));
        assert!(!silence.goes_on(&[0; 64]));
        assert!(silence.goes_on(&[0; 2]));
        assert!(!silence.goes_on(&[0, 1]));
        assert!(!silence.goes_on(&[0; 64]));
    }
}
