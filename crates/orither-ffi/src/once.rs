//! A thing made once for the life of the process, though many may ask for it.

use std::sync::{Mutex, OnceLock, PoisonError};

use anyhow::Result;

pub struct Once<T> {
    made: OnceLock<T>,
    making: Mutex<()>,
}

impl<T> Once<T> {
    pub const fn new() -> Self {
        Self { made: OnceLock::new(), making: Mutex::new(()) }
    }

    pub fn get(&self) -> Option<&T> {
        self.made.get()
    }

    /// The thing, made by `make` if nobody has yet. Whoever asks meanwhile waits for it,
    /// and after a failure the next one tries again.
    pub fn get_or_make(&self, make: impl FnOnce() -> Result<T>) -> Result<&T> {
        let _making = self.making.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(made) = self.made.get() {
            return Ok(made);
        }
        let made = make()?;
        Ok(self.made.get_or_init(|| made))
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Barrier, thread, time::Duration};

    use anyhow::bail;

    use super::*;

    #[test]
    fn asking_again_gives_what_is_there() {
        let once = Once::new();
        assert!(once.get().is_none());
        assert_eq!(*once.get_or_make(|| Ok(1)).unwrap(), 1);
        assert_eq!(*once.get_or_make(|| panic!("made twice")).unwrap(), 1);
    }

    #[test]
    fn two_at_the_same_time_get_the_same() {
        let once = Once::new();
        let both = Barrier::new(2);
        let made = Mutex::new(0);
        let start = || {
            both.wait();
            *once
                .get_or_make(|| {
                    *made.lock().unwrap() += 1;
                    thread::sleep(Duration::from_millis(50));
                    Ok(7)
                })
                .unwrap()
        };
        thread::scope(|scope| {
            let other = scope.spawn(start);
            assert_eq!(start(), 7);
            assert_eq!(other.join().unwrap(), 7);
        });
        assert_eq!(*made.lock().unwrap(), 1);
    }

    #[test]
    fn what_failed_can_be_tried_again() {
        let once = Once::new();
        assert!(once.get_or_make(|| bail!("no network")).is_err());
        assert!(once.get().is_none());
        let panicked = thread::scope(|scope| scope.spawn(|| once.get_or_make(|| panic!("worse"))).join().is_err());
        assert!(panicked);
        assert_eq!(*once.get_or_make(|| Ok(2)).unwrap(), 2);
    }
}
