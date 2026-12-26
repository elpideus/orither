//! Gives WebKit sounds and videos to play, over HTTP and to this computer only: those of Orither's
//! own WhatsApp client, which are files here, and those on a phone, which sends the part that plays.
//! WebKitGTK's player loses parts of a file of more than some 2 MB that the page holds in memory,
//! and the one an AppImage carries plays nothing from an address of Orither's own. From HTTP both
//! play, and the page need not hold the file.
//!
//! Its player puts all it is given into a file in /var/tmp until it is done, as fast as that comes. A
//! film of some gigabytes would take the way to the phone and this computer's disk for a glance at it,
//! so a phone sends as far ahead as the page says the player needs ([`Playing::reach`]).
//!
//! Other programs of this computer can reach the server too, so a name guards every file: 128
//! random bits, new for each opening, told to the page alone, and good until the page is done. There
//! is no folder and no list. Whoever does not know a name gets no answer at all. The server is
//! there only while something is open, on a port the system picks.

use std::{
    io::SeekFrom,
    net::{Ipv4Addr, TcpListener},
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use rand::{TryRngCore, rngs::OsRng};
use tauri::{AppHandle, Manager};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    select,
    sync::{Semaphore, watch},
    time::{sleep, timeout},
};
use tokio_util::sync::CancellationToken;
use webkit2gtk::{NetworkProxyMode, WebViewExt, WebsiteDataManagerExt};

use crate::{
    afar::Afar,
    media::{SILENT, part},
};

/// The page of Orither, and of every other Tauri program on Linux: it proves nothing without a name.
const PAGE: &str = "tauri://localhost";
/// More than the page's players ask for together.
const MOST_AT_ONCE: usize = 32;
/// A player's request is a few hundred bytes, sent at once.
const LONGEST_REQUEST: usize = 8 * 1024;
const SLOWEST_REQUEST: Duration = Duration::from_millis(if cfg!(test) { 400 } else { 5_000 });
const SENT_AT_ONCE: usize = 64 * 1024;
/// How long a phone that is gone is left alone before it is asked again.
const ASKED_AGAIN: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 1_000 });

/// What is open to be played.
#[derive(Default)]
pub struct Playing(Mutex<Open>);

#[derive(Default)]
struct Open {
    server: Option<Server>,
    /// By the hashes of their names, which compare in constant time.
    files: Vec<(blake3::Hash, Arc<Playable>)>,
}

struct Server {
    port: u16,
    stop: CancellationToken,
}

enum Content {
    Here(PathBuf),
    /// On a phone.
    There(Arc<dyn Afar>),
}

/// How much of a file on the phone a player is given from where it starts, before the page has said
/// how far it needs it: enough to find out what the file is, and to begin.
const AT_FIRST: u64 = 16 << 20;

struct Playable {
    content: Content,
    /// The byte up to which the player needs a file on the phone.
    reach: watch::Sender<u64>,
    mime: String,
    /// Of a file about to be sent the page draws a small picture, which it may only of a file it may read.
    to_send: bool,
    done: CancellationToken,
}

/// What an address is kept by.
fn named(address: &str) -> blake3::Hash {
    blake3::hash(address.rsplit('/').next().unwrap_or_default().as_bytes())
}

/// Has Orither's window ask this computer itself: WebKit sends even what is for this computer
/// through a proxy the environment names, which would learn the names and play nothing. The page
/// loads nothing from elsewhere. WhatsApp Web's window has settings of its own.
pub fn prepare(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else { return };
    let set = window.with_webview(|view| match view.inner().website_data_manager() {
        Some(data) => data.set_network_proxy_settings(NetworkProxyMode::NoProxy, None),
        None => tracing::warn!("the window may use a proxy: no settings to change"),
    });
    if let Err(err) = set {
        tracing::warn!("the window may use a proxy: {err}");
    }
}

impl Playing {
    /// The address a file plays from until [`Playing::close`].
    pub fn open(self: &Arc<Self>, path: PathBuf, mime: Option<String>, to_send: bool) -> Result<String> {
        self.add(Content::Here(path), mime, to_send)
    }

    /// The same, for a file that stays on the phone.
    pub fn open_afar(self: &Arc<Self>, file: Arc<dyn Afar>, mime: Option<String>) -> Result<String> {
        self.add(Content::There(file), mime, false)
    }

    fn add(self: &Arc<Self>, content: Content, mime: Option<String>, to_send: bool) -> Result<String> {
        let mut random = [0; 16];
        OsRng.try_fill_bytes(&mut random).context("no random numbers")?;
        let name = format!("{:032x}", u128::from_be_bytes(random));
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let port = match &open.server {
            Some(server) => server.port,
            None => {
                let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
                listener.set_nonblocking(true)?;
                let server = Server { port: listener.local_addr()?.port(), stop: CancellationToken::new() };
                let listener = tokio::net::TcpListener::from_std(listener)?;
                tokio::spawn(self.clone().serve(listener, server.port, server.stop.clone()));
                open.server.insert(server).port
            }
        };
        let file = Playable { content, reach: watch::Sender::new(0), mime: playable(mime), to_send, done: CancellationToken::new() };
        open.files.push((blake3::hash(name.as_bytes()), Arc::new(file)));
        Ok(format!("http://{}:{port}/{name}", Ipv4Addr::LOCALHOST))
    }

    /// The page says up to which byte the player needs a file for what it plays next.
    pub fn reach(&self, address: &str, byte: u64) {
        let name = named(address);
        let open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, file)) = open.files.iter().find(|(known, _)| *known == name) {
            file.reach.send_replace(byte);
        }
    }

    /// The page is done with an address: it leads nowhere from now on, also for who is still reading.
    pub fn close(&self, address: &str) {
        let name = named(address);
        self.close_those(|known| *known == name);
    }

    /// The page starts anew, and what it had open with it.
    pub fn close_all(&self) {
        self.close_those(|_| true);
    }

    fn close_those(&self, which: impl Fn(&blake3::Hash) -> bool) {
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        open.files.retain(|(name, file)| {
            let goes = which(name);
            if goes {
                file.done.cancel();
            }
            !goes
        });
        if open.files.is_empty()
            && let Some(server) = open.server.take()
        {
            server.stop.cancel();
        }
    }

    fn named(&self, name: &str) -> Option<Arc<Playable>> {
        let name = blake3::hash(name.as_bytes());
        let open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        open.files.iter().fold(None, |found, (known, file)| if *known == name { Some(file.clone()) } else { found })
    }

    async fn serve(self: Arc<Self>, listener: tokio::net::TcpListener, port: u16, stop: CancellationToken) {
        let room = Arc::new(Semaphore::new(MOST_AT_ONCE));
        loop {
            let stream = select! {
                () = stop.cancelled() => return,
                accepted = listener.accept() => match accepted {
                    Ok((stream, _)) => stream,
                    // Out of descriptors, say: nothing a retry at once would change.
                    Err(_) => {
                        sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                },
            };
            let Ok(place) = room.clone().try_acquire_owned() else { continue };
            let playing = self.clone();
            tokio::spawn(async move {
                // Nothing to tell anyone: a player that goes away closes its connection like this.
                let _ = playing.answer(stream, port).await;
                drop(place);
            });
        }
    }

    /// Answers one request, and closes. Without an answer, if it is not one of the page's.
    async fn answer(&self, mut stream: TcpStream, port: u16) -> Result<()> {
        let head = timeout(SLOWEST_REQUEST, head(&mut stream)).await??;
        let asked = Asked::read(&head, port).context("not a player's request")?;
        let file = self.named(asked.name).context("nothing by that name")?;
        select! {
            () = file.done.cancelled() => Ok(()),
            sent = send(&mut stream, &file, &asked) => sent,
        }
    }
}

/// What the server says a file is. The type comes from whoever sent the file, so only one a player
/// reads passes on.
fn playable(mime: Option<String>) -> String {
    let plays = |mime: &String| {
        (mime.starts_with("audio/") || mime.starts_with("video/")) && mime.bytes().all(|byte| matches!(byte, b' '..=b'~'))
    };
    mime.filter(plays).unwrap_or_else(|| "application/octet-stream".into())
}

/// All of a request up to its empty line. A player sends nothing after it.
async fn head(stream: &mut TcpStream) -> Result<String> {
    let mut head = Vec::with_capacity(1024);
    while !head.ends_with(b"\r\n\r\n") {
        ensure!(head.len() < LONGEST_REQUEST, "too long");
        let room = (LONGEST_REQUEST - head.len()) as u64;
        ensure!((&mut *stream).take(room).read_buf(&mut head).await? > 0, "cut off");
    }
    Ok(String::from_utf8(head)?)
}

/// What a player asks for.
struct Asked<'a> {
    name: &'a str,
    range: Option<&'a str>,
    from_the_page: bool,
}

impl<'a> Asked<'a> {
    /// Nothing for what is not `GET /<name>` to this very server, as a site that points a name of
    /// its own at this computer would ask.
    fn read(head: &'a str, port: u16) -> Option<Self> {
        let mut lines = head.split("\r\n");
        let name = lines.next()?.strip_prefix("GET /")?.strip_suffix(" HTTP/1.1")?;
        let headers: Vec<(&str, &str)> =
            lines.take_while(|line| !line.is_empty()).map(|line| line.split_once(':')).collect::<Option<_>>()?;
        // Something said twice is not from a player.
        let header = |wanted: &str| {
            let mut said = headers.iter().filter(|(name, _)| name.eq_ignore_ascii_case(wanted)).map(|(_, value)| value.trim());
            (said.next(), said.next())
        };
        let (Some(host), None) = header("host") else { return None };
        let ((range, None), (origin, None)) = (header("range"), header("origin")) else { return None };
        (host == format!("{}:{port}", Ipv4Addr::LOCALHOST)).then(|| Self { name, range, from_the_page: origin == Some(PAGE) })
    }
}

async fn send(stream: &mut TcpStream, file: &Playable, asked: &Asked<'_>) -> Result<()> {
    let length = match &file.content {
        Content::Here(path) => tokio::fs::metadata(path).await?.len(),
        Content::There(afar) => afar.length(),
    };
    let mut head = String::new();
    let (first, count) = match asked.range.map(|range| part(range, length)) {
        None => {
            head += "HTTP/1.1 200 OK\r\n";
            (0, length)
        }
        Some(Some((first, last))) => {
            head += &format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {first}-{last}/{length}\r\n");
            (first, last - first + 1)
        }
        Some(None) => {
            head += &format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{length}\r\n");
            (0, 0)
        }
    };
    head += &format!("Content-Type: {}\r\nContent-Length: {count}\r\nAccept-Ranges: bytes\r\n", file.mime);
    if file.to_send {
        head += "Vary: Origin\r\n";
        if asked.from_the_page {
            head += &format!("Access-Control-Allow-Origin: {PAGE}\r\n");
        }
    }
    // Not kept by the browser engine either, which writes what it keeps to disk.
    head += "Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n";
    stream.write_all(head.as_bytes()).await?;
    match &file.content {
        _ if count == 0 => {}
        Content::Here(path) => {
            let mut content = File::open(path).await?;
            content.seek(SeekFrom::Start(first)).await?;
            tokio::io::copy_buf(&mut BufReader::with_capacity(SENT_AT_ONCE, content.take(count)), stream).await?;
        }
        Content::There(afar) => pass_on(&**afar, first, count, file.reach.subscribe(), stream).await?,
    }
    stream.shutdown().await?;
    Ok(())
}

/// What the phone sends goes to the player as fast as that takes it, as far as `reach` says, and the
/// phone waits meanwhile: a player that is paused takes nothing for as long as it likes. One that is
/// gone is asked for the rest until it is back. The player would give up at once if its answer broke
/// off, and with it what it has not played yet; this way it goes on as if nothing had happened, or the
/// page sees it stand still and is done with the address.
async fn pass_on(afar: &dyn Afar, first: u64, count: u64, mut reach: watch::Receiver<u64>, to: &mut TcpStream) -> Result<()> {
    let mut piece = Vec::with_capacity(SENT_AT_ONCE);
    let (mut at, end) = (first, first + count);
    while at < end {
        let Ok(mut from) = afar.read(at, end - at).await else {
            sleep(ASKED_AGAIN).await;
            continue;
        };
        while at < end && matches!(timeout(SILENT, from.read_buf(&mut piece)).await, Ok(Ok(1..))) {
            // One that goes to the end of the file may send more than was asked for.
            piece.truncate(usize::try_from(end - at).unwrap_or(usize::MAX));
            to.write_all(&piece).await?;
            at += piece.len() as u64;
            piece.clear();
            if at >= first + AT_FIRST {
                reach.wait_for(|reach| at < *reach).await?;
            }
        }
        if at < end {
            sleep(ASKED_AGAIN).await;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
