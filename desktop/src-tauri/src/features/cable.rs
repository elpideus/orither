//! A USB cable as the best route to a phone. A linked phone plugged in with USB debugging on
//! is reached through adb's forwarding (`adb forward tcp:0 tcp:47184`) to the port Orither's
//! app listens on, and the link carries everything over it, encrypted as always: quicker and
//! steadier than Wi-Fi, which the screen, the monitor and the computer's screens make the
//! most of. Unplugging ends the stream, and the link goes back to its other routes.
//!
//! Setup also links a phone over its cable ([`offer`]), with no network at all.
//!
//! adb runs for this only while a linked phone has no cable, or setup wants one, and USB shows a
//! phone with debugging on, so a computer without one never starts adb's server for it. adb tells
//! of each phone that comes or goes, so nothing asks it again and again.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use orither_link::{PeerId, Session};
use tokio::{
    net::TcpStream,
    sync::{Notify, watch},
    time::{Instant, sleep_until, timeout},
};

use super::{Feature, Phone};
use crate::adb::{self, Listed, Listing, State};

/// Where the phone listens, beside its helper's 47183.
const PHONE_PORT: u16 = 47184;
/// A phone whose app does not answer (an older version, or not started yet), or is somebody
/// else's, is tried again after this, and each next time twice as late.
const FIRST_RETRY: Duration = Duration::from_secs(10);
const LAST_RETRY: Duration = Duration::from_secs(5 * 60);
/// While setup waits for the phone, whose app has only just started.
const OFFER_RETRY: Duration = Duration::from_millis(300);
/// How often it is looked whether a cable that setup uses is still there.
const OFFER_CHECK: Duration = Duration::from_secs(1);
const JOIN_WITHIN: Duration = Duration::from_secs(10);

/// The phones that setup is linking, by serial.
static OFFERS: LazyLock<watch::Sender<Vec<String>>> = LazyLock::new(watch::Sender::default);
/// Who is at the end of each cable, by serial, linked or not.
static ENDS: LazyLock<watch::Sender<HashMap<String, PeerId>>> = LazyLock::new(watch::Sender::default);

/// Who is at the end of each cable now, and each change of it.
pub fn ends() -> watch::Receiver<HashMap<String, PeerId>> {
    ENDS.subscribe()
}

/// The phones on the cables that let this computer in, by serial, with or without Orither.
pub fn plugged() -> Vec<String> {
    ready(&adb::listing().borrow())
}

/// Keeps a cable to a phone for as long as it is held, linked or not.
pub struct Offer(String);

/// Offers the phone that adb knows as `serial` a cable to link over.
pub fn offer(serial: &str) -> Offer {
    OFFERS.send_modify(|offers| offers.push(serial.to_owned()));
    Offer(serial.to_owned())
}

impl Drop for Offer {
    fn drop(&mut self) {
        OFFERS.send_modify(|offers| {
            if let Some(at) = offers.iter().position(|serial| *serial == self.0) {
                offers.remove(at);
            }
        });
    }
}

/// A phone on adb, and the cable to it.
enum Plugged {
    /// Who is at the other end, and this computer's end of adb's forwarding, to take away when the cable ends.
    Cable { peer: PeerId, port: u16 },
    /// It did not take one, and when to try again.
    Refused { again: Instant, waits: Duration },
}

pub struct Cable {
    phone: Phone,
    plugged: Mutex<HashMap<String, Plugged>>,
    /// A phone connected or went away, and with it perhaps its cable.
    changed: Notify,
}

impl Cable {
    pub fn start(phone: Phone) -> Arc<dyn Feature> {
        let cable = Arc::new(Self { phone, plugged: Mutex::default(), changed: Notify::new() });
        tauri::async_runtime::spawn(cable.clone().keep_up());
        cable
    }

    async fn keep_up(self: Arc<Self>) {
        let mut listing = adb::listing();
        let mut offers = OFFERS.subscribe();
        let mut look = None;
        loop {
            let offered = offers.borrow_and_update().clone();
            if !offered.is_empty() || self.lacks_a_cable() {
                look.get_or_insert_with(adb::look);
            } else {
                look = None;
            }
            let ready = ready(&listing.borrow_and_update());
            self.unplugged(&ready).await;
            for serial in &ready {
                if let Err(err) = self.plug(serial, offered.contains(serial)).await {
                    tracing::debug!("no cable over {serial}: {err:#}");
                }
            }
            let again = self.again(&ready, &offered);
            tokio::select! {
                _ = listing.changed() => {}
                _ = offers.changed() => {}
                () = self.changed.notified() => {}
                () = sleep_until(again.unwrap_or_else(Instant::now)), if again.is_some() => {}
            }
        }
    }

    /// Whether some linked phone has no cable.
    fn lacks_a_cable(&self) -> bool {
        let node = &self.phone.node;
        node.peers().iter().any(|status| !node.has_cable(&status.peer.id))
    }

    /// When the next phone that refused is to be tried again. A cable that setup links over is looked
    /// at too: nothing tells of its end while the phone is not linked.
    fn again(&self, ready: &[String], offered: &[String]) -> Option<Instant> {
        let plugged = self.plugged.lock().unwrap();
        ready.iter().filter_map(|serial| Some((serial, plugged.get(serial)?))).filter_map(|(serial, cable)| match cable {
            Plugged::Refused { again, .. } => Some(*again),
            Plugged::Cable { .. } => offered.contains(serial).then(|| Instant::now() + OFFER_CHECK),
        }).min()
    }

    /// Forgets the cables that ended, and phones that adb no longer lists.
    async fn unplugged(&self, ready: &[String]) {
        let mut ended = Vec::new();
        self.plugged.lock().unwrap().retain(|serial, cable| match cable {
            Plugged::Cable { peer, port } => {
                let lasts = self.phone.node.has_cable(peer);
                if !lasts {
                    ended.push((serial.clone(), *port));
                }
                lasts
            }
            Plugged::Refused { .. } => ready.contains(serial),
        });
        for (serial, port) in ended {
            ENDS.send_modify(|ends| _ = ends.remove(&serial));
            tracing::info!("the cable over {serial} ended");
            unforward(&serial, port).await;
        }
    }

    async fn plug(&self, serial: &str, offered: bool) -> Result<()> {
        let waits = match self.plugged.lock().unwrap().get(serial) {
            Some(Plugged::Cable { .. }) => return Ok(()),
            // An offer starts at once, whatever this phone said before it.
            Some(Plugged::Refused { again, waits }) if Instant::now() < *again && !(offered && *waits > OFFER_RETRY) => return Ok(()),
            Some(Plugged::Refused { waits, .. }) if *waits >= FIRST_RETRY => (*waits * 2).min(LAST_RETRY),
            _ => FIRST_RETRY,
        };
        if !offered && !self.lacks_a_cable() {
            return Ok(());
        }
        let reached = async {
            let port = forward(serial).await?;
            match self.join(port).await {
                Ok(peer) => Ok((peer, port)),
                Err(err) => {
                    unforward(serial, port).await;
                    Err(err)
                }
            }
        };
        let (now, failed) = match reached.await {
            Ok((peer, port)) => {
                tracing::info!("cable to {} over {serial}", peer.fmt_short());
                ENDS.send_modify(|ends| _ = ends.insert(serial.to_owned(), peer));
                (Plugged::Cable { peer, port }, None)
            }
            Err(err) => {
                let waits = if offered { OFFER_RETRY } else { waits };
                (Plugged::Refused { again: Instant::now() + waits, waits }, Some(err))
            }
        };
        self.plugged.lock().unwrap().insert(serial.to_owned(), now);
        failed.map_or(Ok(()), Err)
    }

    async fn join(&self, port: u16) -> Result<PeerId> {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.context("adb's forwarding")?;
        stream.set_nodelay(true)?;
        timeout(JOIN_WITHIN, self.phone.node.add_cable(stream)).await.context("the phone did not answer")?
    }
}

#[async_trait::async_trait]
impl Feature for Cable {
    fn id(&self) -> &'static str {
        "cable"
    }

    fn connected(&self, _session: &Session) {
        self.changed.notify_one();
    }

    fn disconnected(&self, _peer: &PeerId) {
        self.changed.notify_one();
    }
}

/// The phones adb can use: plugged in and allowed. Phones adb reaches over the network are
/// left out, since the link reaches them better itself.
fn ready(listing: &Listing) -> Vec<String> {
    let Listing::Listed(phones) = listing else { return Vec::new() };
    let usable = |phone: &&Listed| phone.state == State::Ready && !phone.networked();
    phones.iter().filter(usable).map(|phone| phone.serial.clone()).collect()
}

/// Asks adb for a port on this computer that reaches the phone's, and returns it.
async fn forward(serial: &str) -> Result<u16> {
    let phone = format!("tcp:{PHONE_PORT}");
    let done = adb::run(&["-s", serial, "forward", "tcp:0", &phone]).await?;
    if !done.status.success() {
        bail!("adb forward: {}", String::from_utf8_lossy(&done.stderr).trim());
    }
    String::from_utf8_lossy(&done.stdout).trim().parse().context("adb forward gave no port")
}

async fn unforward(serial: &str, port: u16) {
    let local = format!("tcp:{port}");
    if let Err(err) = adb::run(&["-s", serial, "forward", "--remove", &local]).await {
        tracing::debug!("removing adb's forwarding {local}: {err:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_phones_on_usb_that_allowed_this_computer() {
        let phone = |serial: &str, state| Listed { serial: serial.into(), state, port: None };
        let listing = Listing::Listed(vec![
            phone("18a0c3f2", State::Ready),
            phone("4b1e9e01", State::Unauthorized),
            phone("emulator-5580", State::Ready),
            phone("192.168.1.20:5555", State::Ready),
            phone("adb-18a0c3f2-Xy._adb-tls-connect._tcp", State::Ready),
            phone("7c00aa11", State::Offline),
        ]);
        assert_eq!(ready(&listing), ["18a0c3f2", "emulator-5580"]);
        assert!(ready(&Listing::Foreign).is_empty());
    }

    #[test]
    fn an_offer_lasts_as_long_as_it_is_held() {
        let one = offer("a");
        let other = offer("b");
        assert_eq!(*OFFERS.borrow(), ["a", "b"]);
        drop(one);
        assert_eq!(*OFFERS.borrow(), ["b"]);
        drop(other);
        assert!(OFFERS.borrow().is_empty());
    }
}
