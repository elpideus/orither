//! The phone's camera as a webcam on Windows, for one person and without a driver.
//!
//! DirectShow, which browsers and most programs that film look for cameras with, takes any COM
//! class that the person has registered as one. This library is that class when built as a DLL:
//! each program that films loads it and runs it itself. The pictures come from Orither through
//! memory that this person's programs share ([`board`]). There a program also says that it asks
//! for them, so that the phone films only while one does.
//!
//! As it runs inside other people's programs, it does as little as it can: one size, no files, no
//! network, no log, one thread for each program that films, and nothing that depends on what
//! stands in that memory. All `unsafe` code is in [`raw`].

// Nothing of them needs Windows, so they are tested everywhere.
#[cfg(any(windows, test))]
mod board;
#[cfg(any(windows, test))]
mod picture;

#[cfg(windows)]
mod feed;
#[cfg(windows)]
// For what `implement` writes. The file itself has none, which a test sees to.
#[allow(unsafe_code)]
mod filter;
#[cfg(windows)]
#[allow(unsafe_code)]
mod raw;

#[cfg(windows)]
pub use feed::Feed;
#[cfg(windows)]
pub use picture::{HEIGHT, PICTURE, WIDTH};

/// The class that programs load, as Orither registers it for the person.
pub const CLASS: u128 = 0x8a89e45e_5287_4c34_853e_5e7c837609b2;

#[cfg(test)]
mod tests {
    #[test]
    fn unsafe_code_is_in_one_file() {
        for file in [include_str!("feed.rs"), include_str!("filter.rs"), include_str!("picture.rs")] {
            assert!(!file.contains("unsafe"));
        }
    }
}
