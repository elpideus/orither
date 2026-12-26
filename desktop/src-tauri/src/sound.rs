//! This computer's sound on Windows, by WASAPI: what a call and the lent devices play and
//! record. Linux does the same with PipeWire's own programs (`features/calls/linux.rs`,
//! `features/hardware/linux.rs`).

mod queue;
#[cfg(windows)]
mod wasapi;

#[cfg(windows)]
pub use wasapi::*;
