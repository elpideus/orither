//! Serves bytes from the phone to the webview as `orither://localhost/<feature>/<method>?b=<json>`,
//! so that a thumbnail is simply an `<img>`. `whatsapp/…` comes from Orither's own WhatsApp
//! client instead, which keeps its pictures and files itself. Thumbnails and app icons are kept on disk,
//! because a gallery asks for the same few thousand pictures every time. Nothing else
//! is: a call's or a notification's picture goes by an id the phone gives again to
//! another caller or message, and the wallpaper changes.

use std::{
    borrow::Cow,
    fs,
    path::{Path, PathBuf},
    sync::Once,
    time::SystemTime,
};

use anyhow::{Context, Result};
use orither_link::Duplex;
use serde_json::Value;
use tauri::{
    AppHandle, Manager, Runtime, UriSchemeContext, UriSchemeResponder, async_runtime,
    http::{Request, Response, StatusCode, header},
};

use crate::link::Link;

const CACHE_FOR_A_DAY: &str = "max-age=86400";
/// Long enough that a list drawn again asks the phone nothing, short enough that a
/// picture whose id came back for someone else shows them.
const CACHE_FOR_A_MINUTE: &str = "max-age=60";
const DO_NOT_CACHE: &str = "no-store";
/// How much the folder of kept pictures may hold before the oldest go.
const KEEP_AT_MOST: u64 = 200 * 1024 * 1024;

/// Whether an answer stays the same for as long as its address does.
fn lasting(feature: &str, method: &str) -> bool {
    matches!((feature, method), ("gallery", "thumbnail") | ("apps", "icon"))
}

pub fn serve<R: Runtime>(context: UriSchemeContext<'_, R>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = context.app_handle().clone();
    let app: AppHandle<R> = app;
    async_runtime::spawn(async move {
        if request.uri().path().starts_with("/whatsapp/") {
            return responder.respond(whatsapp(&app, &request).await);
        }
        let response = match fetch(&app, &request).await {
            Ok((bytes, lasting)) => {
                respond(StatusCode::OK, if lasting { CACHE_FOR_A_DAY } else { CACHE_FOR_A_MINUTE }, bytes)
            }
            // A phone away for a moment should not leave a broken picture for a day.
            Err(err) => {
                tracing::debug!("{}: {err:#}", request.uri());
                respond(StatusCode::NOT_FOUND, DO_NOT_CACHE, Vec::new())
            }
        };
        responder.respond(response);
    });
}

/// A picture or a file of Orither's own WhatsApp client. A file never changes; a picture
/// may, and the UI asks for it again when it does.
async fn whatsapp<R: Runtime>(app: &AppHandle<R>, request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let served = async {
        let uri = request.uri();
        let method = uri.path().trim_matches('/').split('/').nth(1).context("no method")?;
        let query = uri.query().context("no body")?;
        let body = query.split('&').find_map(|pair| pair.strip_prefix("b=")).context("no body")?;
        let body: Value = serde_json::from_str(&decode(body)?)?;
        let (bytes, mime) = crate::features::whatsapp::media(app, method, &body).await?;
        anyhow::Ok((bytes, mime, if method == "file" { CACHE_FOR_A_DAY } else { CACHE_FOR_A_MINUTE }))
    };
    match served.await {
        Ok((bytes, mime, cache)) => {
            let mut response = respond(StatusCode::OK, cache, bytes);
            if let Some(mime) = mime.and_then(|mime| header::HeaderValue::from_str(&mime).ok()) {
                response.headers_mut().insert(header::CONTENT_TYPE, mime);
            }
            response
        }
        Err(err) => {
            tracing::debug!("{}: {err:#}", request.uri());
            respond(StatusCode::NOT_FOUND, DO_NOT_CACHE, Vec::new())
        }
    }
}

fn respond(status: StatusCode, cache: &'static str, bytes: Vec<u8>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(header::CACHE_CONTROL, cache)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(Cow::Owned(bytes))
        .expect("the headers are valid")
}

/// The answer, and whether it lasts.
async fn fetch<R: Runtime>(app: &AppHandle<R>, request: &Request<Vec<u8>>) -> Result<(Vec<u8>, bool)> {
    let uri = request.uri();
    let mut path = uri.path().trim_matches('/').split('/');
    let feature = path.next().context("no feature")?;
    let method = path.next().context("no method")?;
    let lasting = lasting(feature, method);
    let cached = if lasting { Some(cache_path(app, &uri.to_string())?) } else { None };
    if let Some(bytes) = cached.as_ref().and_then(|cached| fs::read(cached).ok()) {
        return Ok((bytes, true));
    }

    let query = uri.query().context("no body")?;
    let param = |name: &str| query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='));
    let body: Value = serde_json::from_str(&decode(param("b").context("no body")?)?)?;
    let peer = param("p").map(decode).transpose()?;

    let link = app.state::<Link>();
    let session = link.session_for(peer.as_deref())?;
    let stream: Duplex = session.open(feature, method, body).await?;
    let mut recv = stream.recv;
    let bytes = recv.read_to_end(usize::MAX).await?;
    // A phone with nothing to show, such as a contact without a photo, says so by sending nothing.
    anyhow::ensure!(!bytes.is_empty(), "nothing to show");
    if let Some(cached) = cached {
        fs::write(&cached, &bytes).context("caching")?;
    }
    Ok((bytes, lasting))
}

fn cache_path<R: Runtime>(app: &AppHandle<R>, uri: &str) -> Result<PathBuf> {
    let directory = app.path().app_cache_dir()?.join("media");
    fs::create_dir_all(&directory)?;
    static TRIM: Once = Once::new();
    TRIM.call_once(|| {
        let directory = directory.clone();
        async_runtime::spawn_blocking(move || trim(&directory, KEEP_AT_MOST));
    });
    Ok(directory.join(blake3::hash(uri.as_bytes()).to_hex().as_str()))
}

/// Takes the oldest files out of `directory` until it holds at most `limit` bytes.
fn trim(directory: &Path, limit: u64) {
    let Ok(entries) = fs::read_dir(directory) else { return };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let meta = entry.metadata().ok()?;
            meta.is_file().then(|| (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    files.sort_by_key(|(written, ..)| *written);
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total -= size;
        }
    }
}

/// Undoes `encodeURIComponent`.
fn decode(text: &str) -> Result<String> {
    let bytes = text.as_bytes();
    let (mut decoded, mut index) = (Vec::with_capacity(bytes.len()), 0);
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = text.get(index + 1..index + 3).context("cut-off escape")?;
            decoded.push(u8::from_str_radix(hex, 16)?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    Ok(String::from_utf8(decoded)?)
}

#[cfg(test)]
mod tests {
    use std::{fs, thread, time::Duration};

    use super::{decode, lasting, trim};

    #[test]
    fn keeps_only_what_stays_the_same() {
        assert!(lasting("gallery", "thumbnail"));
        assert!(lasting("apps", "icon"));
        // Ids the phone gives out again, a picture that changes, and whole photos and videos.
        assert!(!lasting("calls", "picture"));
        assert!(!lasting("notifications", "picture"));
        assert!(!lasting("system", "wallpaper"));
        assert!(!lasting("gallery", "original"));
    }

    #[test]
    fn trims_the_oldest_first() {
        let directory = std::env::temp_dir().join(format!("orither-media-test-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        for name in ["old", "middle", "new"] {
            fs::write(directory.join(name), [0u8; 10]).unwrap();
            thread::sleep(Duration::from_millis(20));
        }
        trim(&directory, 20);
        let left: Vec<String> = fs::read_dir(&directory).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        fs::remove_dir_all(&directory).unwrap();
        assert_eq!(left.len(), 2);
        assert!(!left.contains(&"old".to_owned()));
    }

    #[test]
    fn decodes_what_the_ui_encodes() {
        assert_eq!(decode("%7B%22id%22%3A7%7D").unwrap(), r#"{"id":7}"#);
        assert_eq!(decode("%C3%A8").unwrap(), "è");
        assert!(decode("%2").is_err());
    }
}
