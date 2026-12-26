//! A microphone or a camera must not run for nobody. A device that fell asleep, crashed or lost its
//! network takes nothing any more, long before its connection ends of that. So what such a
//! capture sends ends once nothing of it was taken for a while, and the other device, should it
//! come back in time, hears why and can ask anew.

use std::{fmt, io, time::Duration};

use anyhow::Result;
use iroh::endpoint::{ReadError, SendStream, VarInt};
use tokio::time::{Instant, sleep};

/// How long nothing may be taken. A connection that moves to another path pauses for less.
pub(crate) const PATIENCE: Duration = Duration::from_secs(5);
const LOOK_EVERY: Duration = Duration::from_millis(500);
/// What the stream is reset with.
const CODE: u32 = 0x4e4f;

#[derive(Debug)]
pub(crate) struct Untaken;

impl fmt::Display for Untaken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the other device takes nothing any more")
    }
}

impl std::error::Error for Untaken {}

/// Passes on how sending ended, and tells the other device where that was for this.
pub(crate) fn told(ended: Result<()>, send: &mut SendStream) -> Result<()> {
    if ended.as_ref().is_err_and(|err| err.is::<Untaken>()) {
        let _ = send.reset(VarInt::from_u32(CODE));
    }
    ended
}

/// Whether reading a stream failed because this device took nothing of it for a while.
pub fn was_untaken(err: &anyhow::Error) -> bool {
    let read = err.downcast_ref::<io::Error>().and_then(|err| err.get_ref()?.downcast_ref::<ReadError>());
    read.is_some_and(|read| *read == ReadError::Reset(VarInt::from_u32(CODE)))
}

/// Waits until something was `sent` and then nothing `heard` for as long as [`PATIENCE`]: whoever is
/// there acknowledges what arrives, within moments.
pub(crate) async fn silence(sent: impl Fn() -> u64, heard: impl Fn() -> u64) {
    let (mut heard_then, mut sent_then, mut since) = (heard(), sent(), None);
    loop {
        sleep(LOOK_EVERY).await;
        let now = heard();
        if now != heard_then {
            (heard_then, sent_then, since) = (now, sent(), None);
        } else if sent() != sent_then && since.get_or_insert_with(Instant::now).elapsed() >= PATIENCE {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use tokio::time::timeout;

    use super::*;

    const LONG: Duration = Duration::from_secs(60);

    #[tokio::test(start_paused = true)]
    async fn silence_is_when_what_was_sent_goes_unanswered() {
        let (sent, heard) = (Cell::new(0), Cell::new(0));
        let silent = || silence(|| sent.get(), || heard.get());
        assert!(timeout(LONG, silent()).await.is_err(), "nothing was sent, so nothing has to be answered");

        let answered = async {
            loop {
                sent.set(sent.get() + 1);
                sleep(Duration::from_secs(1)).await;
                heard.set(heard.get() + 1);
                sleep(Duration::from_secs(3)).await;
            }
        };
        let quiet = async { tokio::select! { () = silent() => {}, () = answered => {} } };
        assert!(timeout(LONG, quiet).await.is_err(), "a slow answer is one");

        let began = Instant::now();
        let sending = async {
            loop {
                sent.set(sent.get() + 1);
                sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::select! { () = silent() => {}, () = sending => {} }
        assert!((PATIENCE..PATIENCE + 3 * LOOK_EVERY).contains(&began.elapsed()), "after {:?}", began.elapsed());
    }
}
