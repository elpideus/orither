//! Orither's end of the camera: pictures go in while a program films, and none stays after.

use windows::core::Result;

use crate::raw::{self, Memory};

pub struct Feed(Memory);

impl Feed {
    pub fn new() -> Result<Self> {
        let feed = Self(Memory::make()?);
        // From an Orither that ended while a program filmed.
        feed.clear();
        Ok(feed)
    }

    /// Whether a program asked for a picture in the last `within` milliseconds.
    pub fn in_use(&self, within: u64) -> bool {
        self.0.board().asked_within(within, raw::now())
    }

    /// Shows a picture of [`crate::PICTURE`] bytes, as NV12.
    pub fn show(&self, picture: &[u8]) {
        self.0.board().show(picture, raw::now());
    }

    /// Overwrites the last picture, for when nobody films any more.
    pub fn clear(&self) {
        self.0.board().clear();
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.clear();
    }
}
