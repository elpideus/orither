//! The phone's camera, filming only while a program on this computer looks: its video,
//! decoded here into pictures a webcam takes, the right way up however the phone is held.

use std::{
    io::{self, ErrorKind},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
};

use anyhow::{Context, Result};
use orither_link::{Duplex, Route, Session, video};
use orither_viewer::{H264, Packet, Reader, Stats};
use serde_json::json;
use tauri::async_runtime::{self, JoinHandle};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    sync::mpsc,
};
use tokio_util::io::SyncIoBridge;

use super::{
    capture::{Capture, End},
    picture::{Picture, Size, fitted},
    turned::{Turn, turned},
};
use crate::features::Phone;

pub const CAMERA_SIZE: u32 = 1280;
/// A key frame a second, as a camera cannot be asked for one: after the phone drops
/// pictures to keep up, the picture comes back within that.
const CAMERA_KEY_FRAMES: &str = "video_codec_options=i-frame-interval:int=1";

/// The phone films until this is dropped.
pub struct Filming {
    _capture: Capture,
    /// Ends when the phone stops sending.
    pub pictures: mpsc::Receiver<Picture>,
    decoding: JoinHandle<Result<()>>,
    untaken: Arc<AtomicBool>,
}

impl Filming {
    /// Starts the phone's camera, for pictures of `size`.
    pub async fn start(phone: &Phone, session: &Session, size: Size) -> Result<Self> {
        let capture = Capture::start(phone, session, "camera", camera_options(session.route())).await?;
        // First, so that it is known before the first picture comes.
        let Duplex { recv: turns, .. } = capture.session.open("hardware", "turns", json!({ "session": capture.id })).await?;
        let attach = json!({ "session": capture.id, "channel": 0, "paced": true });
        let Duplex { mut send, mut recv } = capture.session.open("screen", "attach", attach).await?;
        let (paced, codec) = video::start(&mut recv).await.context("the phone's camera stopped as it started")?;
        // Pictures pass through here so that the phone hears what arrived, which keeps them live.
        let (mut to_film, from_link) = tokio::io::duplex(64 * 1024);
        let (quarters, untaken) = (Arc::new(AtomicU8::new(0)), Arc::new(AtomicBool::new(false)));
        let (to_turn, says) = (quarters.clone(), untaken.clone());
        async_runtime::spawn(async move {
            tokio::select! {
                received = video::receive(&mut recv, paced.then_some(&mut send), &mut to_film) => {
                    // Before the pictures end, as `to_film` goes after this.
                    says.store(matches!(End::of(received), Ok(End::Untaken)), Ordering::Release);
                }
                () = follow(turns, &to_turn) => {}
            }
        });
        let (sender, pictures) = mpsc::channel(1);
        let reader = SyncIoBridge::new(from_link);
        let decoding = async_runtime::spawn_blocking(move || film(reader, codec, size, &quarters, sender));
        Ok(Self { _capture: capture, pictures, decoding, untaken })
    }

    /// Once the pictures have ended: why.
    pub async fn why(self) -> Result<End> {
        self.decoding.await.context("the camera stopped")??;
        Ok(if self.untaken.load(Ordering::Acquire) { End::Untaken } else { End::Stopped })
    }
}

/// What the phone films with, for what the route can carry. Bluetooth moves about
/// 500 kbit/s, and a picture that outruns the link arrives ever later.
fn camera_options(route: Route) -> Vec<String> {
    let bit_rate = match route {
        Route::Cable => 8_000_000,
        Route::Local => 4_000_000,
        Route::Internet | Route::Relay => 2_500_000,
        Route::Nearby => 350_000,
    };
    [
        "video=true",
        "audio=false",
        "video_source=camera",
        "video_codec=h264",
        "control=false",
        "send_device_meta=false",
        CAMERA_KEY_FRAMES,
    ]
    .map(str::to_owned)
    .into_iter()
    .chain([format!("video_bit_rate={bit_rate}"), format!("max_size={CAMERA_SIZE}")])
    .collect()
}

/// Keeps in `quarters` how far the phone says its pictures have to be turned. Never ends by
/// itself, also once the phone says nothing more.
async fn follow(mut turns: impl AsyncRead + Unpin, quarters: &AtomicU8) {
    while let Ok(now) = turns.read_u8().await {
        tracing::debug!("the camera's pictures need {now} quarter turns");
        quarters.store(now, Ordering::Relaxed);
    }
    std::future::pending().await
}

/// Decodes the phone's video into pictures the webcam's size, until the phone stops
/// sending or the webcam stops taking them.
fn film(stream: impl io::Read, codec: [u8; 4], size: Size, quarters: &AtomicU8, pictures: mpsc::Sender<Picture>) -> Result<()> {
    let mut reader = Reader::with_codec(stream, codec)?;
    let mut decoder = H264::new()?;
    let mut stats = Stats::new("camera");
    while let Some(packet) = next(&mut reader)? {
        let Packet::Media { config, key, pts, data } = packet else { continue };
        if !config {
            stats.arrived(pts, key, data.len());
        }
        let decoding = std::time::Instant::now();
        let decoded = decoder.decode(&data)?;
        stats.decoded(decoding.elapsed());
        let Some(frame) = decoded else { continue };
        let own = Size { width: frame.width, height: frame.height };
        let frame = turned(frame, Turn::quarters(quarters.load(Ordering::Relaxed)), size);
        if pictures.blocking_send(Picture { size: own, bytes: fitted(&frame, size) }).is_err() {
            break;
        }
    }
    Ok(())
}

/// None once the phone has stopped, which it may in the middle of a picture.
fn next(reader: &mut Reader<impl io::Read>) -> Result<Option<Packet>> {
    let cut = |err: &anyhow::Error| err.downcast_ref::<io::Error>().is_some_and(|err| err.kind() == ErrorKind::UnexpectedEof);
    reader.next_packet().or_else(|err| if cut(&err) { Ok(None) } else { Err(err) })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;

    #[tokio::test]
    async fn the_last_the_phone_said_of_a_turn_counts() {
        for (said, turned) in [(&[][..], 0), (&[1], 1), (&[1, 0, 3], 3)] {
            let quarters = AtomicU8::new(0);
            assert!(timeout(Duration::ZERO, follow(said, &quarters)).await.is_err(), "it goes on once the phone says no more");
            assert_eq!(quarters.into_inner(), turned);
        }
    }

    #[test]
    fn a_phone_that_stops_in_the_middle_of_a_picture_has_only_stopped() {
        let picture = [&[0; 11][..], &[4, 1, 2, 3, 4]].concat();
        for (length, whole) in [(0, 0), (5, 0), (12, 0), (14, 0), (16, 1), (20, 1), (30, 1)] {
            let sent = &picture.repeat(2)[..length];
            let mut reader = Reader::with_codec(sent, *b"h264").unwrap();
            let pictures = std::iter::from_fn(|| next(&mut reader).unwrap()).count();
            assert_eq!(pictures, whole, "of {length} bytes");
        }
    }
}
