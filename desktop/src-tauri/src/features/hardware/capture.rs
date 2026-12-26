//! The phone's microphone and camera, captured by its screen engine only while a program on
//! this computer uses them.

use std::time::Duration;

use anyhow::Result;
use orither_link::{Duplex, Session, was_untaken};
use serde_json::{Value, json};
use tauri::async_runtime;

use crate::features::{Phone, helper::ensure_able};

/// Programs often close a device and open it again a moment later.
pub const STAY_ON_FOR: Duration = Duration::from_secs(5);

/// Why the phone sends no more.
pub enum End {
    /// It stopped capturing.
    Stopped,
    /// Nothing of it was taken here for some seconds, as while this computer slept or had no
    /// network. The phone does not capture for nobody, and does again when asked.
    Untaken,
}

impl End {
    /// What a stream says that ended with `read`.
    pub fn of<T>(read: Result<T>) -> Result<Self> {
        match read {
            Err(err) if was_untaken(&err) => Ok(Self::Untaken),
            read => read.map(|_| Self::Stopped),
        }
    }
}

/// The phone stops capturing when this is dropped, however the device ended.
pub struct Capture {
    pub session: Session,
    pub id: Value,
}

impl Capture {
    /// `device` as the phone names what it can do.
    pub async fn start(phone: &Phone, session: &Session, device: &str, options: Vec<String>) -> Result<Self> {
        ensure_able(phone, session, device).await?;
        Self::begin(session.clone(), options).await
    }

    /// In a task of its own, which goes on when whoever asked gives up meanwhile: the phone may
    /// have started by then, and only its answer says what there is to stop.
    async fn begin(session: Session, options: Vec<String>) -> Result<Self> {
        let starting = async_runtime::spawn(async move {
            let id = session.call("screen", "start", json!({ "options": options, "channels": 1 })).await?;
            anyhow::Ok(Self { session, id })
        });
        starting.await?
    }

    /// Raw 16-bit stereo sound at 48 kHz from the phone's microphone.
    pub async fn microphone(phone: &Phone, session: &Session) -> Result<(Self, Duplex)> {
        let options = ["video=false", "audio=true", "audio_source=mic", "audio_codec=raw", "raw_stream=true", "control=false"];
        let capture = Self::start(phone, session, "microphone", options.map(str::to_owned).to_vec()).await?;
        let sound = capture.session.open("screen", "attach", json!({ "session": capture.id, "channel": 0 })).await?;
        Ok((capture, sound))
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let (session, id) = (self.session.clone(), self.id.clone());
        async_runtime::spawn(async move {
            let _ = session.call("screen", "stop", json!({ "session": id })).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use orither_link::{Event, IncomingCall};
    use tokio::time::timeout;

    use super::*;
    use crate::features::linked::{Events, connected};

    async fn next_call(phone: &mut Events) -> IncomingCall {
        let call = async {
            loop {
                if let Some(Event::Call(call)) = phone.recv().await {
                    return call;
                }
            }
        };
        timeout(Duration::from_secs(5), call).await.expect("the phone is asked")
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn one_given_up_on_while_it_starts_is_stopped_once_it_has() {
        let folder = std::env::temp_dir().join(format!("orither-capture-{}", std::process::id()));
        let [(computer, _events), (phone, mut phone_events)] = connected(&folder).await;
        let session = computer.session(&phone.id()).unwrap();

        // A device that is turned off, or whose link is replaced, is let go of at any moment.
        let starting = tokio::spawn(Capture::begin(session, vec![]));
        let start = next_call(&mut phone_events).await;
        assert_eq!(start.method, "start");
        starting.abort();
        assert!(starting.await.is_err_and(|err| err.is_cancelled()));
        start.responder.ok(json!("camera"));

        let stop = next_call(&mut phone_events).await;
        assert_eq!((stop.method.as_str(), stop.body), ("stop", json!({ "session": "camera" })));
        computer.shutdown().await;
        phone.shutdown().await;
        let _ = std::fs::remove_dir_all(&folder);
    }
}
