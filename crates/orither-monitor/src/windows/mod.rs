//! Windows' half: a monitor's pictures by Windows Graphics Capture ([`grab`]), through Media
//! Foundation's H.264 encoders ([`encode`]).

pub mod encode;
mod event;
mod grab;
mod mf;
mod stream;

pub use grab::supported;
pub(crate) use stream::start;
