//! Windows' event objects, which one thread waits on for several others.

use anyhow::Result;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects},
};

/// An event object, which resets as a wait on it ends.
pub struct Event(HANDLE);

// SAFETY: an event handle may be signalled and waited on from any thread.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    pub fn new() -> Result<Self> {
        Ok(Self(unsafe { CreateEventW(None, false, false, None)? }))
    }

    pub fn signal(&self) {
        let _ = unsafe { SetEvent(self.0) };
    }

    /// Waits for any of `events`, for `within` milliseconds at most.
    pub fn any_of(events: &[&Event], within: u32) -> Result<()> {
        let handles: Vec<HANDLE> = events.iter().map(|event| event.0).collect();
        let came = unsafe { WaitForMultipleObjects(&handles, false, within) };
        if came != WAIT_TIMEOUT && came.0.wrapping_sub(WAIT_OBJECT_0.0) as usize >= events.len() {
            return Err(windows::core::Error::from_thread().into());
        }
        Ok(())
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
