//! The phones adb's server knows, told as they change. The server is asked in its own words
//! (platform-tools' docs/dev/services.md) and keeps the line open, so nothing runs adb again and
//! again to see whether something is new.
//!
//! The line is open only while somebody holds a [`Look`] and USB shows a phone that offers
//! debugging. A computer without one never starts adb's server for this.

use std::{
    net::Ipv4Addr,
    sync::OnceLock,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::watch,
    time::{sleep, timeout},
};

use super::{NAME, run, server_port, use_one_that_speaks};
use crate::usb;

const ANSWERS_WITHIN: Duration = Duration::from_secs(5);
/// A server that ended or did not start is tried again after this, and each next time twice as late.
const FIRST_RETRY: Duration = Duration::from_millis(500);
const LAST_RETRY: Duration = Duration::from_secs(10);
/// Has phones that USB does not show count too, for the test emulators, which have no USB.
const ANY_PHONE: &str = "ORITHER_TEST_CABLE";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The person allowed this computer.
    Ready,
    /// The phone asks whether to.
    Unauthorized,
    /// This computer does not let its programs use the phone (Linux, without a udev rule for it).
    Barred,
    /// There, but not answering.
    Offline,
}

/// A phone as adb lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub serial: String,
    pub state: State,
    /// Where it is plugged in, as adb names it on Linux: `1-9` of `usb:1-9`.
    pub port: Option<String>,
}

impl Listed {
    /// Whether adb reaches it over a network, where the link reaches it better itself.
    pub fn networked(&self) -> bool {
        self.serial.contains(':') || self.serial.contains("._adb-tls-")
    }
}

/// What is known of adb's phones.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Listing {
    /// Nobody looks, or the server did not answer yet.
    #[default]
    Unknown,
    Listed(Vec<Listed>),
    /// A server of another adb version runs, and there is no adb here that it speaks with. Orither's
    /// own would end it to start another, and take its phones away.
    Foreign,
}

struct List {
    lookers: watch::Sender<usize>,
    listing: watch::Sender<Listing>,
}

/// Keeps the list open for as long as it is held.
pub struct Look(());

/// Asks for the list to be kept, starting with the first who does.
pub fn look() -> Look {
    static WATCHING: OnceLock<()> = OnceLock::new();
    list().lookers.send_modify(|lookers| *lookers += 1);
    WATCHING.get_or_init(|| drop(tauri::async_runtime::spawn(keep(list()))));
    Look(())
}

impl Drop for Look {
    fn drop(&mut self) {
        list().lookers.send_modify(|lookers| *lookers -= 1);
    }
}

/// The list now, and each change of it.
pub fn listing() -> watch::Receiver<Listing> {
    list().listing.subscribe()
}

fn list() -> &'static List {
    static LIST: OnceLock<List> = OnceLock::new();
    LIST.get_or_init(|| List { lookers: watch::Sender::default(), listing: watch::Sender::default() })
}

async fn keep(list: &'static List) {
    let mut plugged = usb::phones();
    let mut lookers = list.lookers.subscribe();
    let mut retry = FIRST_RETRY;
    loop {
        while !worth(&mut lookers, &mut plugged) {
            list.listing.send_if_modified(|listing| std::mem::take(listing) != Listing::Unknown);
            changed(&mut lookers, &mut plugged).await;
        }
        tokio::select! {
            ended = follow(list) => {
                match ended {
                    Ok(()) => retry = FIRST_RETRY,
                    Err(err) => tracing::debug!("adb's list: {err:#}"),
                }
                sleep(retry).await;
                retry = (retry * 2).min(LAST_RETRY);
            }
            () = async {
                while worth(&mut lookers, &mut plugged) {
                    changed(&mut lookers, &mut plugged).await;
                }
            } => {}
        }
    }
}

/// Whether anybody looks, and there may be something to see.
fn worth(lookers: &mut watch::Receiver<usize>, plugged: &mut watch::Receiver<Vec<usb::Plugged>>) -> bool {
    let there = plugged.borrow_and_update().iter().any(|phone| phone.debugging && phone.driver) || std::env::var_os(ANY_PHONE).is_some();
    *lookers.borrow_and_update() > 0 && there
}

async fn changed(lookers: &mut watch::Receiver<usize>, plugged: &mut watch::Receiver<Vec<usb::Plugged>>) {
    // Neither ends while Orither runs.
    tokio::select! {
        _ = lookers.changed() => {}
        _ = plugged.changed() => {}
    }
}

/// Tells of each list the server sends, until it ends.
async fn follow(list: &List) -> Result<()> {

    let version = match version().await {
        Ok(version) => version,
        // Nothing listens there: start one.
        Err(_) => {
            let started = run(&["start-server"]).await?;
            ensure!(started.status.success(), "{NAME} start-server: {}", String::from_utf8_lossy(&started.stderr).trim());
            version().await?
        }
    };
    if !use_one_that_speaks(version).await {
        list.listing.send_replace(Listing::Foreign);
        sleep(LAST_RETRY).await;
        return Ok(());
    }
    let mut server = ask("host:track-devices-l").await?;
    loop {
        let listed = message(&mut server).await?;
        let listing = Listing::Listed(parse(&listed));
        list.listing.send_if_modified(|known| {
            let changed = *known != listing;
            *known = listing;
            changed
        });
    }
}

/// The version of the protocol the running server speaks.
async fn version() -> Result<u32> {
    let mut server = ask("host:version").await?;
    let said = timeout(ANSWERS_WITHIN, message(&mut server)).await??;
    u32::from_str_radix(said.trim(), 16).context("adb's version")
}

/// Asks the server for a service, and returns the line once it agreed.
async fn ask(service: &str) -> Result<TcpStream> {
    let mut server = TcpStream::connect((Ipv4Addr::LOCALHOST, server_port())).await?;
    server.write_all(format!("{:04x}{service}", service.len()).as_bytes()).await?;
    let mut answer = [0; 4];
    timeout(ANSWERS_WITHIN, server.read_exact(&mut answer)).await.context("adb did not answer")??;
    match &answer {
        b"OKAY" => Ok(server),
        b"FAIL" => bail!("adb: {}", message(&mut server).await?),
        _ => bail!("something else than adb answers on port {}", server_port()),
    }
}

/// One message, after its length in four hexadecimal digits.
async fn message(server: &mut TcpStream) -> Result<String> {
    let mut length = [0; 4];
    server.read_exact(&mut length).await?;
    let length = usize::from_str_radix(std::str::from_utf8(&length)?, 16)?;
    let mut text = vec![0; length];
    server.read_exact(&mut text).await?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// What adb lists, one phone a line: its serial, its state, and then what else it knows.
fn parse(listed: &str) -> Vec<Listed> {
    listed
        .lines()
        .filter_map(|line| {
            let (serial, rest) = line.trim().split_once(char::is_whitespace)?;
            let rest = rest.trim_start();
            let state = match rest.split_whitespace().next()? {
                "device" => State::Ready,
                "unauthorized" => State::Unauthorized,
                "no" if rest.starts_with("no permissions") => State::Barred,
                _ => State::Offline,
            };
            let port = rest.split_whitespace().find_map(|word| word.strip_prefix("usb:")).map(str::to_owned);
            Some(Listed { serial: serial.to_owned(), state, port })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_adb_lists() {
        let listed = parse(
            "8f1c2d3e               device usb:1-9 product:onyx model:25053PC47G device:onyx transport_id:1\n\
             4b1e9e01               unauthorized usb:1-4.2 transport_id:3\n\
             5d2f0c11               no permissions (missing udev rules? user is in the plugdev group); see [http://developer.android.com/tools/device.html] usb:3-1 transport_id:4\n\
             7c00aa11               offline usb:1-2 transport_id:5\n\
             emulator-5670          device product:sdk_gphone64_x86_64 model:sdk_gphone64_x86_64 device:emu64xa transport_id:2\n\
             192.168.1.20:5555      device product:onyx transport_id:6\n\
             adb-18a0c3f2-Xy._adb-tls-connect._tcp device transport_id:7\n",
        );
        let short: Vec<_> = listed.iter().map(|phone| (phone.serial.as_str(), phone.state, phone.port.as_deref())).collect();
        assert_eq!(
            short[..5],
            [
                ("8f1c2d3e", State::Ready, Some("1-9")),
                ("4b1e9e01", State::Unauthorized, Some("1-4.2")),
                ("5d2f0c11", State::Barred, Some("3-1")),
                ("7c00aa11", State::Offline, Some("1-2")),
                ("emulator-5670", State::Ready, None),
            ]
        );
        assert_eq!(listed.iter().filter(|phone| phone.networked()).count(), 2);
    }
}
