//! A call's sound on Windows, which comes over the link and plays through WASAPI. Bluetooth
//! hands-free, Linux's fallback, needs a signed package here, so there is none.

use anyhow::{Result, bail};
use orither_link::{Duplex, Session};
use serde_json::json;
use tokio::sync::mpsc::UnboundedSender;

use std::time::Duration;

use super::{Facts, Problem, Why};
use crate::sound::{self, Format, Input, Lacks, Output, Player, Recorder, Waiting};

const NO_HANDS_FREE: &str = "Windows leaves no way to take a phone's calls over Bluetooth";
/// Call sound on the link, as the phone's engine sends and takes it.
const LINK_SOUND: Format = Format { rate: 16_000, channels: 1 };
/// What a network's unevenness needs, without a delay that people talking would notice.
const WAITING: Waiting = Waiting { first: Duration::from_millis(60), most: Duration::from_millis(240) };

pub fn facts(_address: Option<&str>) -> Facts {
    Facts { unsupported: Some(NO_HANDS_FREE.into()), ..Facts::default() }
}

/// What this computer lacks to play and record a call's sound.
pub fn missing() -> Option<Problem> {
    Some(match sound::lacks()? {
        Lacks::Speakers => Problem::new(Why::Computer, "This computer has no speakers or headphones for a call"),
        Lacks::Microphone => Problem::new(Why::Computer, "This computer has no microphone for a call"),
        Lacks::MicrophonePermission => Problem::new(Why::Microphone, "Windows does not let apps use the microphone"),
    })
}

pub async fn pair(_address: &str) -> Result<()> {
    bail!(NO_HANDS_FREE)
}

pub fn connect(_address: &str) -> Result<()> {
    bail!(NO_HANDS_FREE)
}

pub fn disconnect(_address: &str) -> Result<()> {
    Ok(())
}

pub fn pull(_address: &str) {}

pub fn watch(_changes: UnboundedSender<()>) {}

pub fn tidy() {}

pub struct Bridge;

pub async fn bridge(_address: &str) -> Result<Bridge> {
    Ok(Bridge)
}

/// Plays a call's sound from the phone on the device for calls, and sends its microphone into
/// the call, until either side stops. Both devices open first, as the phone gives the call's
/// sound away as soon as it is asked for it.
pub async fn carry(session: Session, id: &str) -> Result<()> {
    let player = Player::open(Output::Call, LINK_SOUND, WAITING).await?;
    let recorder = Recorder::open(Input::Microphone, LINK_SOUND).await?;
    let Duplex { send, recv } = session.open("calls", "audio", json!({ "id": id })).await?;
    tokio::select! {
        heard = player.play(recv) => heard,
        spoke = recorder.record(send) => spoke,
    }
}
