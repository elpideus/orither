//! Encoded pictures on their way to a phone, wherever they were captured: [`send_video`]
//! bridges a capture to [`orither_link::video`]'s pacer, whose hooks ([`Sending`]) make key
//! frames and drive the bit rate.

use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;
use orither_link::{
    Duplex,
    rate::BitRate,
    video::{self, Sending},
};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

use crate::Encoder;

/// The pictures a phone asks for.
#[derive(Clone, Copy, Debug)]
pub struct Picture {
    /// The size, which a virtual monitor takes on. 0 by 0 is the stream's own size.
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub kbps: u32,
    /// None tries each encoder in turn.
    pub encoder: Option<Encoder>,
}

/// One encoded picture, or the SPS/PPS that come before an IDR.
#[derive(Debug, PartialEq)]
pub struct Frame {
    pub data: Vec<u8>,
    /// Microseconds, from the pipeline's clock.
    pub pts: u64,
    pub key: bool,
    pub config: bool,
    /// The pictures' size from here on, on the first packet after it changed.
    pub size: Option<(u32, u32)>,
}

pub(crate) enum Control {
    KeyFrame,
    Kbps(u32),
    /// How late the last pictures came, the bytes a second the link delivered meanwhile, and the
    /// bytes that still wait for it.
    #[cfg(windows)]
    Delivers(Duration, f64, u64),
    /// Capture at this size from now on: a monitor made for the phone, on Linux.
    #[cfg(target_os = "linux")]
    Resize(u32, u32),
}

/// Encoded pictures of the monitor, from a thread of its own, and a way to steer the encoder.
pub struct Video {
    frames: Receiver<Frame>,
    control: Sender<Control>,
    pub encoder: Encoder,
    pub width: u32,
    pub height: u32,
}

impl Video {
    /// A video whose pictures come from elsewhere, such as the capture helper.
    pub(crate) fn from_parts(frames: Receiver<Frame>, control: Sender<Control>, encoder: Encoder, (width, height): (u32, u32)) -> Self {
        Self { frames, control, encoder, width, height }
    }

    /// Another way to steer the encoder, beside the sender's.
    #[cfg(target_os = "linux")]
    pub(crate) fn steering(&self) -> Sender<Control> {
        self.control.clone()
    }

    /// Takes the pictures for `within`, for tools that only count them: packets, bytes and
    /// key frames.
    pub fn drain(&self, within: Duration) -> (u64, u64, u64) {
        let until = Instant::now() + within;
        let (mut packets, mut bytes, mut keys) = (0, 0, 0);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match self.frames.recv_timeout(left) {
                Ok(frame) => {
                    packets += 1;
                    bytes += frame.data.len() as u64;
                    keys += u64::from(frame.key && !frame.config);
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        (packets, bytes, keys)
    }
}

/// Tells the encoder what the pacer saw: key frames at once when it skips, and a bit rate
/// that follows the link.
struct Steer {
    control: Sender<Control>,
    rate: Option<BitRate>,
}

impl Sending for Steer {
    fn key_frame(&mut self) {
        let _ = self.control.send(Control::KeyFrame);
    }

    fn dropped(&mut self) {
        if let Some(bps) = self.rate.as_mut().and_then(|rate| rate.dropped(Instant::now())) {
            tracing::debug!("monitor: {} kbit/s after a drop", bps / 1000);
            let _ = self.control.send(Control::Kbps(bps / 1000));
        }
    }

    fn confirmed(&mut self, late: Duration) {
        if let Some(bps) = self.rate.as_mut().and_then(|rate| rate.arrived(late, Instant::now())) {
            tracing::debug!("monitor: {} kbit/s for how pictures arrive", bps / 1000);
            let _ = self.control.send(Control::Kbps(bps / 1000));
        }
    }

    #[cfg(windows)]
    fn delivers(&mut self, late: Duration, rate: f64, waiting: u64) {
        let _ = self.control.send(Control::Delivers(late, rate, waiting));
    }
}

/// Sends the monitor's pictures over `stream`, paced, until either side stops: the codec
/// id, the size, then a config packet and a picture per frame, in scrcpy's framing. `top`
/// is the route's bit rate in bits a second, which the encoder started at.
pub async fn send_video(video: Video, stream: Duplex, top: u32) -> Result<()> {
    let Duplex { mut send, recv } = stream;
    send_video_over(video, &mut send, recv, top).await?;
    send.finish()?;
    Ok(())
}

/// [`send_video`] over any pair of streams, such as a pipe that stands for the link.
pub async fn send_video_over(
    video: Video,
    send: &mut (impl AsyncWrite + Unpin),
    confirmations: impl AsyncRead + Unpin,
    top: u32,
) -> Result<()> {
    let Video { frames, control, width, height, .. } = video;
    let (mut into_pacer, from_capture) = tokio::io::duplex(1 << 20);
    let (packets, mut queued) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    // The capture's channel is blocking; this thread only moves packets across.
    thread::spawn(move || {
        while let Ok(frame) = frames.recv() {
            // A new size goes first, for the phone to start its decoder again.
            if let Some((width, height)) = frame.size
                && packets.send(video::session(width, height).to_vec()).is_err()
            {
                return;
            }
            if packets.send(video::packet(frame.config, frame.key, frame.pts, &frame.data)).is_err() {
                return;
            }
        }
    });
    let feeding = async move {
        into_pacer.write_all(&video::H264).await?;
        into_pacer.write_all(&video::session(width, height)).await?;
        while let Some(packet) = queued.recv().await {
            into_pacer.write_all(&packet).await?;
        }
        anyhow::Ok(())
    };
    let steer = Steer { control, rate: BitRate::new(top, Instant::now()) };
    tokio::select! {
        fed = feeding => fed,
        sent = video::pace_over(from_capture, send, confirmations, steer) => sent,
    }
}

/// Splits an access unit into its leading SPS/PPS (and anything before the first slice)
/// and the picture: scrcpy's framing, which the phone's decoder expects, carries them apart.
pub fn split_config(unit: &[u8]) -> (&[u8], &[u8]) {
    let mut at = 0;
    while let Some(start) = next_start(unit, at) {
        let header = start.1;
        let Some(&nal) = unit.get(header) else { break };
        // 1 is a slice, 5 an IDR slice: the picture starts at its start code.
        if matches!(nal & 0x1f, 1 | 5) {
            return (&unit[..start.0], &unit[start.0..]);
        }
        at = header;
    }
    (&[], unit)
}

/// The next start code at or after `from`: where it begins and where its NAL header is.
fn next_start(data: &[u8], from: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 {
            if data[i + 2] == 1 {
                return Some((i, i + 3));
            }
            if data[i + 2] == 0 && data.get(i + 3) == Some(&1) {
                return Some((i, i + 4));
            }
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_sps_pps_from_an_idr() {
        let unit = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 0, 0, 1, 0x65, 9, 9, 9];
        let (config, picture) = split_config(&unit);
        assert_eq!(config, &unit[..13]);
        assert_eq!(picture, &[0, 0, 1, 0x65, 9, 9, 9]);
    }

    #[test]
    fn leaves_a_plain_picture_whole() {
        let unit = [0, 0, 0, 1, 0x41, 7, 7];
        let (config, picture) = split_config(&unit);
        assert!(config.is_empty());
        assert_eq!(picture, &unit);
    }
}
