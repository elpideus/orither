//! Files that stay on the phone while they are looked at here: it sends the part that is asked for,
//! so a long video plays, and goes to another place, without being fetched first.

use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};
use tokio::io::AsyncRead;

use crate::{link::Link, media::Asked};

/// What an older phone answers when it is asked for what it does not know.
const UNKNOWN: &str = "has no method";
pub const TOO_OLD: &str = "Orither on this phone is too old to send parts of a file";

pub type Coming = Box<dyn AsyncRead + Send + Unpin>;

/// A file on a phone.
#[async_trait]
pub trait Afar: Send + Sync {
    fn length(&self) -> u64;

    /// `count` bytes from the byte `first` on.
    async fn read(&self, first: u64, count: u64) -> Result<Coming>;
}

/// Whether a phone sends parts of what is at this path of an address.
pub fn readable(path: &str) -> bool {
    matches!(path.trim_matches('/'), "gallery/original" | "files/read")
}

struct OnPhone<R: Runtime> {
    app: AppHandle<R>,
    peer: Option<String>,
    feature: String,
    method: String,
    body: Value,
    length: u64,
}

#[derive(Deserialize)]
struct State {
    size: u64,
}

/// Finds a file by what an address or the page asks for, and how long it is now.
pub async fn find<R: Runtime>(app: &AppHandle<R>, asked: &Asked<'_>) -> Result<Arc<dyn Afar>> {
    let Asked { feature, method, body, peer } = asked;
    let session = app.state::<Link>().phone().session_for(peer.as_deref())?;
    let state = match session.call(feature, "about", body.clone()).await {
        Ok(state) => serde_json::from_value::<State>(state).context("the phone does not say how long the file is")?,
        Err(err) if err.to_string().contains(UNKNOWN) => bail!(TOO_OLD),
        Err(err) => return Err(err),
    };
    Ok(Arc::new(OnPhone {
        app: app.clone(),
        peer: peer.clone(),
        feature: (*feature).to_owned(),
        method: (*method).to_owned(),
        body: body.clone(),
        length: state.size,
    }))
}

/// The file that was asked for last, by its address: a player asks for one again and again.
static LAST: Mutex<Option<(String, Arc<dyn Afar>)>> = Mutex::new(None);

/// The file at an address, as it was when its player began.
pub async fn at<R: Runtime>(app: &AppHandle<R>, address: &str, asked: &Asked<'_>) -> Result<Arc<dyn Afar>> {
    let last = LAST.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some((_, file)) = last.filter(|(known, _)| known == address) {
        return Ok(file);
    }
    let file = find(app, asked).await?;
    *LAST.lock().unwrap_or_else(PoisonError::into_inner) = Some((address.to_owned(), file.clone()));
    Ok(file)
}

/// The next player asks anew how long its file is.
pub fn forget() {
    *LAST.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

#[async_trait]
impl<R: Runtime> Afar for OnPhone<R> {
    fn length(&self) -> u64 {
        self.length
    }

    async fn read(&self, first: u64, count: u64) -> Result<Coming> {
        let mut body = self.body.clone();
        body["from"] = json!(first);
        // To its end it goes straight from the file, which is less work for the phone.
        if first + count < self.length {
            body["count"] = json!(count);
        }
        // The one that is connected now: the phone may have been away since the player began.
        let session = self.app.state::<Link>().phone().session_for(self.peer.as_deref())?;
        Ok(Box::new(session.open(&self.feature, &self.method, body).await?.recv))
    }
}
