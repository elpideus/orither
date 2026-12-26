//! Serves bytes from the phone to the webview as `orither://localhost/<feature>/<method>?b=<json>`,
//! so that a thumbnail is simply an `<img>`. `whatsapp/…` comes from Orither's own WhatsApp
//! client instead, which keeps its pictures and files itself. Thumbnails and app icons are kept on disk,
//! because a gallery asks for the same few thousand pictures every time. Nothing else
//! is: a call's or a notification's picture goes by an id the phone gives again to
//! another caller or message, and the wallpaper changes.

use std::{
    borrow::Cow,
    fs,
    io::{self, Read as _, Seek as _, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Once,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

use anyhow::{Context, Result};
use orither_link::Duplex;
use serde_json::Value;
use tauri::{
    AppHandle, Manager, Runtime, UriSchemeContext, UriSchemeResponder, async_runtime,
    http::{Request, Response, StatusCode, Uri, header},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _},
    time::timeout,
};

use crate::{
    afar,
    link::Link,
};

const CACHE_FOR_A_DAY: &str = "max-age=86400";
/// Long enough that a list drawn again asks the phone nothing, short enough that a
/// picture whose id came back for someone else shows them.
const CACHE_FOR_A_MINUTE: &str = "max-age=60";
const DO_NOT_CACHE: &str = "no-store";
/// How much the folder of kept pictures may hold before the oldest go.
const KEEP_AT_MOST: u64 = 200 * 1024 * 1024;
/// How much of a file one answer carries when a player asks for a part of it.
const PIECE: u64 = 2 * 1024 * 1024;
/// How long a phone may send nothing of a file before it is given up: it makes some pictures first.
pub const SILENT: Duration = Duration::from_secs(30);

/// Whether an answer stays the same for as long as its address does.
fn lasting(feature: &str, method: &str) -> bool {
    matches!((feature, method), ("gallery" | "files", "thumbnail") | ("apps", "icon"))
}

pub fn serve<R: Runtime>(context: UriSchemeContext<'_, R>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = context.app_handle().clone();
    let app: AppHandle<R> = app;
    async_runtime::spawn(async move {
        if request.uri().path().starts_with("/whatsapp/") {
            return responder.respond(whatsapp(&app, &request).await);
        }
        let range = request.headers().get(header::RANGE).and_then(|range| range.to_str().ok());
        if let Some(range) = range.filter(|_| afar::readable(request.uri().path())) {
            return responder.respond(piece(&app, request.uri(), range).await.unwrap_or_else(|err| {
                tracing::debug!("{}: {err:#}", request.uri());
                respond(StatusCode::NOT_FOUND, DO_NOT_CACHE, Vec::new())
            }));
        }
        if request.uri().path() == "/devices/picture" {
            return responder.respond(chosen(&app, &request));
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

/// The picture a person chose for a phone. Another one has another name.
fn chosen<R: Runtime>(app: &AppHandle<R>, request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let file = body_of(request.uri()).and_then(|body| crate::features::devices::picture_file(app, &body));
    match file.and_then(|file| Ok(fs::read(file)?)) {
        Ok(bytes) => respond(StatusCode::OK, CACHE_FOR_A_DAY, bytes),
        Err(_) => respond(StatusCode::NOT_FOUND, DO_NOT_CACHE, Vec::new()),
    }
}

fn body_of(uri: &Uri) -> Result<Value> {
    let query = uri.query().context("no body")?;
    let body = query.split('&').find_map(|pair| pair.strip_prefix("b=")).context("no body")?;
    Ok(serde_json::from_str(&decode(body)?)?)
}

/// A picture or a file of Orither's own WhatsApp client. A file never changes; a picture
/// may, and the UI asks for it again when it does. WebView2 plays sound and video from here, a
/// piece at a time. On Linux WebKit cannot, see `playing.rs`.
async fn whatsapp<R: Runtime>(app: &AppHandle<R>, request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let served = async {
        let uri = request.uri();
        let method = uri.path().trim_matches('/').split('/').nth(1).context("no method")?;
        let body = body_of(uri)?;
        let (path, mime) = crate::features::whatsapp::media(app, method, &body).await?;
        let range = request.headers().get(header::RANGE).and_then(|range| range.to_str().ok()).map(str::to_owned);
        let read = async_runtime::spawn_blocking(move || read(&path, range.as_deref())).await??;
        anyhow::Ok((read, mime, if method == "file" { CACHE_FOR_A_DAY } else { CACHE_FOR_A_MINUTE }))
    };
    match served.await {
        Ok(((bytes, part), mime, cache)) => {
            let status = if part.is_some() { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK };
            let mut response = respond(status, cache, bytes);
            response.headers_mut().insert(header::ACCEPT_RANGES, header::HeaderValue::from_static("bytes"));
            if let Some(part) = part.and_then(|part| header::HeaderValue::from_str(&part).ok()) {
                response.headers_mut().insert(header::CONTENT_RANGE, part);
            }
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

/// A file whole, or a piece at most of the part a player asked for, with what says which part it is.
fn read(path: &Path, range: Option<&str>) -> Result<(Vec<u8>, Option<String>)> {
    let mut file = fs::File::open(path)?;
    let length = file.metadata()?.len();
    let Some((first, last)) = range.and_then(|range| part(range, length)) else {
        let mut bytes = Vec::with_capacity(length as usize);
        file.read_to_end(&mut bytes)?;
        return Ok((bytes, None));
    };
    let last = last.min(first.saturating_add(PIECE - 1));
    file.seek(SeekFrom::Start(first))?;
    let mut bytes = Vec::with_capacity((last - first + 1) as usize);
    file.take(last - first + 1).read_to_end(&mut bytes)?;
    Ok((bytes, Some(format!("bytes {first}-{last}/{length}"))))
}

/// A piece at most of the part that WebView2's player asks for, of a file that stays on the phone.
async fn piece<R: Runtime>(app: &AppHandle<R>, uri: &Uri, range: &str) -> Result<Response<Cow<'static, [u8]>>> {
    let asked = Asked::read(uri)?;
    let file = afar::at(app, &uri.to_string(), &asked).await?;
    let (first, last) = part(range, file.length()).context("no such part")?;
    let count = (last - first + 1).min(PIECE);
    let bytes = read_all(file.read(first, count).await?.take(count)).await?;
    anyhow::ensure!(bytes.len() as u64 == count, "the phone sent less than it has");
    let mut response = respond(StatusCode::PARTIAL_CONTENT, DO_NOT_CACHE, bytes);
    response.headers_mut().insert(header::ACCEPT_RANGES, header::HeaderValue::from_static("bytes"));
    let which = format!("bytes {first}-{}/{}", first + count - 1, file.length());
    response.headers_mut().insert(header::CONTENT_RANGE, header::HeaderValue::from_str(&which)?);
    Ok(response)
}

/// The first and the last byte `bytes=first-last` asks for, of a file this long.
/// Nothing for what is not one part of the file.
pub fn part(range: &str, length: u64) -> Option<(u64, u64)> {
    let (first, last) = range.trim().strip_prefix("bytes=")?.split_once('-')?;
    let end = length.checked_sub(1)?;
    let (first, last) = if first.is_empty() {
        (length.saturating_sub(last.parse().ok()?), end)
    } else {
        (first.parse().ok()?, if last.is_empty() { end } else { last.parse::<u64>().ok()?.min(end) })
    };
    (first <= last).then_some((first, last))
}

fn respond(status: StatusCode, cache: &'static str, bytes: Vec<u8>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(header::CACHE_CONTROL, cache)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(Cow::Owned(bytes))
        .expect("the headers are valid")
}

/// What an address asks of a phone.
pub struct Asked<'a> {
    pub feature: &'a str,
    pub method: &'a str,
    pub body: Value,
    /// The phone it names, or the one in use.
    pub peer: Option<String>,
}

impl<'a> Asked<'a> {
    fn read(uri: &'a Uri) -> Result<Self> {
        let mut path = uri.path().trim_matches('/').split('/');
        let feature = path.next().context("no feature")?;
        let method = path.next().context("no method")?;
        let query = uri.query().context("no body")?;
        let param = |name: &str| query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='));
        let body = serde_json::from_str(&decode(param("b").context("no body")?)?)?;
        Ok(Self { feature, method, body, peer: param("p").map(decode).transpose()? })
    }
}

/// The answer, and whether it lasts.
async fn fetch<R: Runtime>(app: &AppHandle<R>, request: &Request<Vec<u8>>) -> Result<(Vec<u8>, bool)> {
    let uri = request.uri();
    let Asked { feature, method, body, peer } = Asked::read(uri)?;
    let lasting = lasting(feature, method);
    let cached = lasting.then(|| cache_path(app, &uri.to_string())).and_then(Result::ok);
    if let Some(bytes) = cached.as_ref().and_then(|cached| fs::read(cached).ok()) {
        return Ok((bytes, true));
    }

    let link = app.state::<Link>();
    let session = link.phone().session_for(peer.as_deref())?;
    let stream: Duplex = session.open(feature, method, body).await?;
    let bytes = read_all(stream.recv).await?;
    // A phone with nothing to show, such as a contact without a photo, says so by sending nothing.
    anyhow::ensure!(!bytes.is_empty(), "nothing to show");
    if let Some(cached) = cached
        && let Err(err) = keep(&cached, &bytes)
    {
        tracing::debug!("keeping {feature}/{method}: {err}");
    }
    Ok((bytes, lasting))
}

/// Keeps an answer for the next time, whole or not at all: a disk may be full.
fn keep(cached: &Path, bytes: &[u8]) -> io::Result<()> {
    // The page may ask for the same one twice at once.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let part = cached.with_extension(NEXT.fetch_add(1, Ordering::Relaxed).to_string());
    let kept = fs::write(&part, bytes).and_then(|()| fs::rename(&part, cached));
    if kept.is_err() {
        let _ = fs::remove_file(part);
    }
    kept
}

/// Everything the phone sends, for as long as more of it comes.
async fn read_all(from: impl AsyncRead + Unpin) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    copy_all(from, &mut bytes).await?;
    Ok(bytes)
}

/// The same, for a file too large to hold.
pub async fn copy_all(mut from: impl AsyncRead + Unpin, mut to: impl AsyncWrite + Unpin) -> Result<()> {
    let mut piece = Vec::with_capacity(64 * 1024);
    while timeout(SILENT, from.read_buf(&mut piece)).await.context("the phone stopped sending")?? > 0 {
        to.write_all(&piece).await?;
        piece.clear();
    }
    Ok(to.flush().await?)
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

    use tokio::io::AsyncWriteExt as _;

    use super::{PIECE, decode, keep, lasting, part, read, read_all, trim};

    #[tokio::test(start_paused = true)]
    async fn a_picture_may_come_slowly_but_not_stop() {
        let (mut phone, here) = tokio::io::duplex(16);
        let comes = tokio::spawn(read_all(here));
        for _ in 0..3 {
            tokio::time::sleep(Duration::from_secs(20)).await;
            phone.write_all(b"piece").await.unwrap();
        }
        drop(phone);
        assert_eq!(comes.await.unwrap().unwrap(), b"piecepiecepiece");

        let (mut phone, here) = tokio::io::duplex(16);
        phone.write_all(b"piece").await.unwrap();
        assert_eq!(read_all(here).await.unwrap_err().to_string(), "the phone stopped sending");
    }

    #[test]
    fn keeps_only_what_stays_the_same() {
        assert!(lasting("gallery", "thumbnail"));
        assert!(lasting("apps", "icon"));
        // Its address has when the file changed.
        assert!(lasting("files", "thumbnail"));
        // Ids the phone gives out again, a picture that changes, and whole photos and videos.
        assert!(!lasting("calls", "picture"));
        assert!(!lasting("notifications", "picture"));
        assert!(!lasting("system", "wallpaper"));
        assert!(!lasting("gallery", "original"));
    }

    #[test]
    fn what_cannot_be_kept_leaves_nothing_behind() {
        let folder = std::env::temp_dir().join(format!("orither-media-keep-{}", std::process::id()));
        fs::create_dir_all(folder.join("taken")).unwrap();
        keep(&folder.join("one"), b"old").unwrap();
        keep(&folder.join("one"), b"new").unwrap();
        // There is no room for it: something else lies in its place.
        assert!(keep(&folder.join("taken"), b"new").is_err());
        assert_eq!(fs::read(folder.join("one")).unwrap(), b"new");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        fs::remove_dir_all(&folder).unwrap();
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
    fn a_player_gets_the_part_it_asks_for() {
        assert_eq!(part("bytes=0-", 10), Some((0, 9)));
        assert_eq!(part("bytes=4-6", 10), Some((4, 6)));
        assert_eq!(part("bytes=4-60", 10), Some((4, 9)));
        assert_eq!(part("bytes=-3", 10), Some((7, 9)));
        assert_eq!(part("bytes=5-", 3 * PIECE), Some((5, 3 * PIECE - 1)));
        for whole in ["bytes=10-", "bytes=6-4", "bytes=0-1,4-5", "bytes=-0", "bytes=a-b", "lines=0-1", "bytes=99999999999999999999-"] {
            assert_eq!(part(whole, 10), None, "{whole}");
        }
        assert_eq!(part("bytes=0-", 0), None);

        let file = std::env::temp_dir().join(format!("orither-media-part-{}", std::process::id()));
        fs::write(&file, b"0123456789").unwrap();
        assert_eq!(read(&file, Some("bytes=4-6")).unwrap(), (b"456".to_vec(), Some("bytes 4-6/10".into())));
        assert_eq!(read(&file, None).unwrap(), (b"0123456789".to_vec(), None));
        fs::write(&file, vec![7; PIECE as usize + 9]).unwrap();
        let (bytes, which) = read(&file, Some("bytes=5-")).unwrap();
        assert_eq!((bytes.len() as u64, which.unwrap()), (PIECE, format!("bytes 5-{}/{}", PIECE + 4, PIECE + 9)));
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn decodes_what_the_ui_encodes() {
        assert_eq!(decode("%7B%22id%22%3A7%7D").unwrap(), r#"{"id":7}"#);
        assert_eq!(decode("%C3%A8").unwrap(), "è");
        assert!(decode("%2").is_err());
    }
}
