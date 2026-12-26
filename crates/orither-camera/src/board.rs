//! The memory a picture crosses from Orither to the programs that film: the latest picture, a
//! counter that tells whether it is whole, and two times. Nothing in it is an address or a size,
//! so whatever stands in it, whoever reads gets a picture's worth of bytes or none.

use std::{
    iter,
    sync::atomic::{AtomicU64, Ordering, fence},
};

use crate::picture::PICTURE;

const WORDS: usize = PICTURE / 8;
/// A picture this old, in milliseconds, is from a phone or an Orither that went.
const STALE_AFTER: u64 = 1_500;

/// Times are milliseconds since Windows started, which every program counts the same, and 0 for
/// never. In memory that starts as zeros.
#[repr(C)]
pub struct Board {
    /// Goes up as somebody begins to write, and again once the picture is whole: odd in between.
    turn: AtomicU64,
    /// When the last picture was put up, and when a program last asked for one.
    shown_at: AtomicU64,
    asked_at: AtomicU64,
    picture: [AtomicU64; WORDS],
}

/// What a program that asks finds.
#[derive(Debug, PartialEq)]
pub enum Found {
    Picture,
    /// The next one is just being put up, so the last one still counts.
    Busy,
    Nothing,
}

/// The odd number after this one, by which a writer takes the board: also from one that ended
/// half way and left it odd.
fn taken(turn: u64) -> u64 {
    turn.wrapping_add(1) | 1
}

impl Board {
    /// Orither's side: puts up a picture in place of the last one. One of another size is none.
    pub fn show(&self, picture: &[u8], now: u64) {
        if picture.len() == PICTURE {
            let words = picture.as_chunks().0.iter().map(|&bytes| u64::from_ne_bytes(bytes));
            self.write(words, now);
        }
    }

    /// Orither's side: overwrites the picture, so that none of the person stays when nobody films.
    pub fn clear(&self) {
        self.write(iter::repeat_n(0, WORDS), 0);
    }

    fn write(&self, words: impl Iterator<Item = u64>, at: u64) {
        let turn = taken(self.turn.load(Ordering::Relaxed));
        self.turn.store(turn, Ordering::Relaxed);
        self.fill(words, at);
        self.turn.store(turn.wrapping_add(1), Ordering::Release);
    }

    fn fill(&self, words: impl Iterator<Item = u64>, at: u64) {
        fence(Ordering::Release);
        for (place, word) in self.picture.iter().zip(words) {
            place.store(word, Ordering::Relaxed);
        }
        self.shown_at.store(at, Ordering::Relaxed);
    }

    /// The other side: overwrites a picture that got old, for an Orither that did not come to do
    /// it. Unless one writes again meanwhile, which goes first.
    pub fn clear_stale(&self, now: u64) {
        let turn = self.turn.load(Ordering::Acquire);
        if !self.stale(now) || self.turn.compare_exchange(turn, taken(turn), Ordering::Relaxed, Ordering::Relaxed).is_err() {
            return;
        }
        self.fill(iter::repeat_n(0, WORDS), 0);
        let _ = self.turn.compare_exchange(taken(turn), taken(turn).wrapping_add(1), Ordering::Release, Ordering::Relaxed);
    }

    fn stale(&self, now: u64) -> bool {
        let shown = self.shown_at.load(Ordering::Relaxed);
        shown == 0 || now.abs_diff(shown) > STALE_AFTER
    }

    /// The other side: takes the latest picture, and says that a program asked. Only what comes
    /// with [`Found::Picture`] is whole.
    pub fn take(&self, picture: &mut [u8], now: u64) -> Found {
        self.asked_at.store(now, Ordering::Relaxed);
        let turn = self.turn.load(Ordering::Acquire);
        if self.stale(now) || picture.len() != PICTURE {
            return Found::Nothing;
        }
        if turn % 2 == 1 {
            return Found::Busy;
        }
        for (bytes, place) in picture.as_chunks_mut().0.iter_mut().zip(&self.picture) {
            *bytes = place.load(Ordering::Relaxed).to_ne_bytes();
        }
        fence(Ordering::Acquire);
        if self.turn.load(Ordering::Relaxed) == turn { Found::Picture } else { Found::Busy }
    }

    /// Whether a program asked for a picture in the last `within` milliseconds.
    pub fn asked_within(&self, within: u64, now: u64) -> bool {
        let asked = self.asked_at.load(Ordering::Relaxed);
        // Another program may have looked at the clock a moment later.
        asked != 0 && now.abs_diff(asked) <= within
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    /// Zeros, as Windows gives them.
    #[allow(unsafe_code)]
    fn board() -> Box<Board> {
        // SAFETY: any bytes are a `Board`.
        unsafe { Box::<Board>::new_zeroed().assume_init() }
    }

    fn noise() -> impl FnMut() -> u64 {
        let mut noise = 0x2545_f491_4f6c_dd1du64;
        move || {
            noise ^= noise << 13;
            noise ^= noise >> 7;
            noise ^= noise << 17;
            noise
        }
    }

    fn empty(board: &Board) -> bool {
        board.picture.iter().all(|word| word.load(Ordering::Relaxed) == 0)
    }

    #[test]
    fn nothing_shows_until_a_picture_comes() {
        let (board, mut picture) = (board(), vec![0; PICTURE]);
        assert_eq!(board.take(&mut picture, 1000), Found::Nothing);
        board.show(&vec![7; PICTURE], 1010);
        assert_eq!(board.take(&mut picture, 1020), Found::Picture);
        assert!(picture.iter().all(|&byte| byte == 7));
        // The phone went: its last picture does not stay up.
        assert_eq!(board.take(&mut picture, 1010 + STALE_AFTER + 1), Found::Nothing);
    }

    #[test]
    fn nothing_of_a_picture_stays_once_it_is_cleared() {
        let (board, mut picture) = (board(), vec![0; PICTURE]);
        for now in [1, 1000, u64::MAX] {
            board.show(&vec![7; PICTURE], now);
            assert!(!empty(&board));
            board.clear();
            assert!(empty(&board));
            assert_eq!(board.take(&mut picture, now), Found::Nothing);
        }
    }

    #[test]
    fn whoever_films_clears_what_an_orither_that_went_left() {
        let board = board();
        for half_way in [false, true] {
            board.show(&vec![7; PICTURE], 1000);
            if half_way {
                board.turn.fetch_add(1, Ordering::Relaxed);
            }
            // Not one that still counts.
            board.clear_stale(1000 + STALE_AFTER);
            assert!(!empty(&board));
            board.clear_stale(1000 + STALE_AFTER + 1);
            assert!(empty(&board));
            assert_eq!(board.turn.load(Ordering::Relaxed) % 2, 0);
        }
    }

    /// Orither was only slow, and shows a picture just as a program finds the last one old.
    #[test]
    fn clearing_never_takes_a_new_picture_away() {
        let board = board();
        let mut picture = vec![0; PICTURE];
        thread::scope(|scope| {
            let clears = scope.spawn(|| (0..2_000).for_each(|_| board.clear_stale(10_000)));
            for number in 0..200u8 {
                board.show(&vec![number | 1; PICTURE], if number % 2 == 0 { 1 } else { 10_000 });
            }
            clears.join().unwrap();
        });
        board.show(&vec![9; PICTURE], 10_000);
        board.clear_stale(10_000);
        assert_eq!(board.take(&mut picture, 10_000), Found::Picture);
        assert!(picture.iter().all(|&byte| byte == 9));
    }

    #[test]
    fn a_program_that_ended_half_way_does_not_hold_it() {
        let (board, mut picture) = (board(), vec![0; PICTURE]);
        board.show(&vec![7; PICTURE], 1000);
        board.turn.fetch_add(1, Ordering::Relaxed);
        assert_eq!(board.take(&mut picture, 1001), Found::Busy);
        assert_eq!(board.take(&mut picture, 1000 + STALE_AFTER + 1), Found::Nothing);
        for number in [8, 9] {
            board.show(&vec![number; PICTURE], 9000);
            assert_eq!(board.take(&mut picture, 9001), Found::Picture);
            assert_eq!(picture[0], number);
            // The counter comes round.
            board.turn.store(u64::MAX - 1, Ordering::Relaxed);
        }
    }

    #[test]
    fn asking_shows_for_a_while_and_never_again() {
        let (board, mut picture) = (board(), vec![0; PICTURE]);
        assert!(!board.asked_within(2000, 1) && !board.asked_within(2000, 5000));
        board.show(&vec![7; PICTURE], 5000);
        board.take(&mut picture, 5000);
        assert!(board.asked_within(1000, 5000));
        assert!(board.asked_within(1000, 6000));
        assert!(!board.asked_within(1000, 6001));
        // A counter of 32 bits comes round after 49.7 days: neither anybody who asks nor a picture.
        for days in [1 << 32, 2 << 32, 1 << 40] {
            assert!(!board.asked_within(1000, 5000 + days));
            assert!(board.stale(5000 + days));
        }
        // Another program's clock may be a moment ahead, but not more.
        assert!(board.asked_within(1000, 4990) && !board.asked_within(1000, 3000));
    }

    #[test]
    fn pictures_of_another_size_are_none() {
        let board = board();
        for size in [0, 1, PICTURE - 1, PICTURE + 1] {
            board.show(&vec![7; size], 5);
            assert_eq!(board.take(&mut vec![0; PICTURE], 5), Found::Nothing);
        }
        board.show(&vec![7; PICTURE], 5);
        assert_eq!(board.take(&mut vec![0; PICTURE - 8], 5), Found::Nothing);
    }

    /// Whoever writes on the other side may be broken, or mean it.
    #[test]
    fn garbage_gives_a_picture_or_none() {
        let (board, mut picture, mut next) = (board(), vec![0; PICTURE], noise());
        board.picture.iter().for_each(|word| word.store(next(), Ordering::Relaxed));
        let extremes = [0, 1, 2, 3, u64::MAX, u64::MAX - 1, 1 << 63, 1 << 32, PICTURE as u64];
        let numbers = [&board.turn, &board.shown_at, &board.asked_at];
        for turn in 0..300 {
            for number in numbers {
                number.store(if next() % 2 == 0 { extremes[next() as usize % extremes.len()] } else { next() }, Ordering::Relaxed);
            }
            let now = if turn % 2 == 0 { board.shown_at.load(Ordering::Relaxed) } else { next() };
            board.take(&mut picture, now);
            board.asked_within(next(), next());
            board.clear_stale(next());
            if turn % 10 == 0 {
                board.show(&picture, next());
                board.clear();
            }
        }
        let done = AtomicU64::new(0);
        thread::scope(|scope| {
            scope.spawn(|| {
                let mut next = noise();
                while done.load(Ordering::Relaxed) == 0 {
                    numbers[next() as usize % 3].store(next(), Ordering::Relaxed);
                }
            });
            for now in 0..300 {
                board.take(&mut picture, now);
            }
            done.store(1, Ordering::Relaxed);
        });
    }

    #[test]
    fn a_picture_is_never_half_of_another() {
        let board = board();
        let done = AtomicU64::new(0);
        thread::scope(|scope| {
            scope.spawn(|| {
                for number in 1..200u8 {
                    board.show(&vec![number; PICTURE], 1);
                }
                done.store(1, Ordering::Relaxed);
            });
            let mut picture = vec![0; PICTURE];
            while done.load(Ordering::Relaxed) == 0 {
                if board.take(&mut picture, 1) == Found::Picture {
                    assert!(picture.iter().all(|&byte| byte == picture[0]));
                }
            }
            assert_eq!(board.take(&mut picture, 1), Found::Picture);
            assert_eq!(picture[0], 199);
        });
    }
}
