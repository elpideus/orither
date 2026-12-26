//! The phone or tablet as an extra monitor for this computer, and the computer's own
//! monitors seen from the phone ([`screens`]).
//!
//! On Linux the desktop makes the monitor itself: a RemoteDesktop portal session with a
//! ScreenCast source of the VIRTUAL type adds an output that windows can be moved to
//! ([`portal`]). Its pictures come from PipeWire and go through a hardware H.264 encoder
//! ([`capture`]); touch and pen come back over libei, onto exactly that output ([`input`]).
//! The link, pacing and the phone's side live elsewhere: this crate only deals with the desktop.
//!
//! Findings from the spike that shaped it are in `docs/wireless-monitor.md`.

#[cfg(any(windows, test))]
mod budget;
#[cfg(target_os = "linux")]
pub mod capture;
#[cfg(target_os = "linux")]
pub mod input;
#[cfg(target_os = "linux")]
pub mod kscreen;
#[cfg(any(windows, test))]
mod nv12;
#[cfg(target_os = "linux")]
pub mod portal;
pub mod record;
#[cfg(any(target_os = "linux", windows))]
#[cfg_attr(windows, path = "windows/screens.rs")]
pub mod screens;
#[cfg(target_os = "linux")]
pub mod session;
#[cfg(target_os = "linux")]
pub mod sidecar;
pub mod sps;
#[cfg(any(target_os = "linux", windows))]
pub mod video;
#[cfg(windows)]
pub mod windows;

#[cfg(windows)]
pub use crate::windows::encode::Encoder;
#[cfg(target_os = "linux")]
pub use capture::Encoder;
