//! Whether a phone shows this computer's screens, or is one of them, right now. Desktops hold
//! notifications back while a screen is shared, and take these for sharing too.

use std::sync::atomic::{AtomicUsize, Ordering};

static SHOWING: AtomicUsize = AtomicUsize::new(0);

/// Kept with each session for as long as it is open.
pub struct OnShow(());

impl OnShow {
    pub fn begin() -> Self {
        SHOWING.fetch_add(1, Ordering::Relaxed);
        Self(())
    }
}

impl Drop for OnShow {
    fn drop(&mut self) {
        SHOWING.fetch_sub(1, Ordering::Relaxed);
    }
}

pub fn any() -> bool {
    SHOWING.load(Ordering::Relaxed) > 0
}
