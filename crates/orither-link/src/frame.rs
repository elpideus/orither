//! Wire format: a big-endian `u32` length followed by a JSON document.

use std::io;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{place::Place, store::Device};

const MAX_FRAME: usize = 16 * 1024 * 1024;

/// What a stranger may send: a name and a proof.
const MAX_SMALL_FRAME: usize = 16 * 1024;

/// Bumped only for breaking changes to this module.
pub(crate) const PROTOCOL: u32 = 1;

/// Traffic on a session's control stream.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub(crate) enum Frame {
    Hello {
        v: u32,
        device: Device,
        #[serde(default, skip_serializing_if = "Place::is_empty")]
        at: Place,
    },
    Req { id: u64, f: String, m: String, b: Value },
    Res { id: u64, b: Value },
    Err { id: u64, e: String },
    Evt { f: String, m: String, b: Value },
    Ping { id: u64 },
    Pong { id: u64 },
}

/// The first frame on every byte stream, naming what the stream carries.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct StreamHeader {
    pub f: String,
    pub m: String,
    pub b: Value,
}

pub(crate) async fn write<T: Serialize>(
    out: &mut (impl AsyncWrite + Unpin),
    frame: &T,
) -> io::Result<()> {
    write_encoded(out, &encode(frame)?).await
}

/// A frame as it goes on the wire, or an `InvalidInput` error when it is too large to send.
pub(crate) fn encode<T: Serialize>(frame: &T) -> io::Result<Vec<u8>> {
    let body = serde_json::to_vec(frame)?;
    if body.len() > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "frame too large"));
    }
    let mut encoded = Vec::with_capacity(4 + body.len());
    encoded.extend_from_slice(&(body.len() as u32).to_be_bytes());
    encoded.extend_from_slice(&body);
    Ok(encoded)
}

pub(crate) async fn write_encoded(out: &mut (impl AsyncWrite + Unpin), encoded: &[u8]) -> io::Result<()> {
    out.write_all(encoded).await
}

pub(crate) async fn read<T: DeserializeOwned>(input: &mut (impl AsyncRead + Unpin)) -> io::Result<T> {
    read_within(input, MAX_FRAME).await
}

/// Reads a frame from a device that is not linked, or not yet.
pub(crate) async fn read_small<T: DeserializeOwned>(input: &mut (impl AsyncRead + Unpin)) -> io::Result<T> {
    read_within(input, MAX_SMALL_FRAME).await
}

async fn read_within<T: DeserializeOwned>(input: &mut (impl AsyncRead + Unpin), limit: usize) -> io::Result<T> {
    let len = input.read_u32().await? as usize;
    if len > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
    }
    let mut body = vec![0; len];
    input.read_exact(&mut body).await?;
    Ok(serde_json::from_slice(&body)?)
}
