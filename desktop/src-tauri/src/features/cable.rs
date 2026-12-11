//! A USB cable as the best route to a phone. A linked phone plugged in with USB debugging on
//! is reached through adb's forwarding (`adb forward tcp:0 tcp:47184`) to the port Orither's
//! app listens on, and the link carries everything over it, encrypted as always: quicker and
//! steadier than Wi-Fi, which the screen, the monitor and the computer's screens make the
//! most of. Unplugging ends the stream, and the link goes back to its other routes.
//!
//! adb runs for this only while a linked phone has no cable, and on Linux only while the
//! system shows a phone with an adb interface on USB, so a computer without one never starts
//! adb's server for it.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use orither_link::PeerId;
use tokio::{net::TcpStream, time::timeout};

use super::{Feature, Phone};
use crate::adb;

/// Where the phone listens, beside its helper's 47183.
const PHONE_PORT: u16 = 47184;
const LOOK_EVERY: Duration = Duration::from_secs(3);
/// A phone whose app does not answer (an older version, or not started yet) is tried this much later.
const AFTER_FAILURE: Duration = Duration::from_secs(10);
const JOIN_WITHIN: Duration = Duration::from_secs(10);
/// Looks for phones without the USB check, for the test emulator, which has no USB.
const ANY_DEVICE: &str = "ORITHER_TEST_CABLE";

/// A phone on adb, and the cable to it.
struct Plugged {
    /// The phone at the other end, once the link knows it.
    peer: Option<PeerId>,
    /// The computer's end of adb's forwarding, to take away when the cable ends.
    port: Option<u16>,
    /// When to try again after a failure.
    retry_at: Instant,
}

pub struct Cable {
    phone: Phone,
    plugged: Mutex<HashMap<String, Plugged>>,
}

impl Cable {
    pub fn start(phone: Phone) -> Arc<dyn Feature> {
        let cable = Arc::new(Self { phone, plugged: Mutex::default() });
        tauri::async_runtime::spawn(cable.clone().keep_looking());
        cable
    }

    async fn keep_looking(self: Arc<Self>) {
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            if !self.worth_looking() {
                continue;
            }
            let serials = match devices().await {
                Ok(serials) => serials,
                Err(err) => {
                    tracing::debug!("no adb devices for a cable: {err:#}");
                    continue;
                }
            };
            self.unplugged(&serials).await;
            for serial in serials {
                if let Err(err) = self.plug(&serial).await {
                    tracing::debug!("no cable over {serial}: {err:#}");
                }
            }
        }
    }

    /// Whether a linked phone has no cable yet, and one might be plugged in.
    fn worth_looking(&self) -> bool {
        let node = &self.phone.node;
        let peers = node.peers();
        if peers.is_empty() || peers.iter().all(|status| node.has_cable(&status.peer.id)) {
            return false;
        }
        if std::env::var_os(ANY_DEVICE).is_some() {
            return true;
        }
        if cfg!(target_os = "linux") { !adb::usb_phones().is_empty() } else { adb::available() }
    }

    /// Forgets phones adb no longer lists, and cables that ended.
    async fn unplugged(&self, serials: &[String]) {
        let ended: Vec<(String, Option<u16>)> = {
            let node = &self.phone.node;
            let mut plugged = self.plugged.lock().unwrap();
            let gone: Vec<String> = plugged
                .iter()
                .filter(|(serial, cable)| !serials.contains(serial) || cable.peer.is_some_and(|peer| !node.has_cable(&peer)))
                .map(|(serial, _)| serial.clone())
                .collect();
            gone.into_iter().filter_map(|serial| plugged.remove(&serial).map(|cable| (serial, cable.port))).collect()
        };
        for (serial, port) in ended {
            tracing::info!("the cable over {serial} ended");
            if let Some(port) = port {
                unforward(&serial, port).await;
            }
        }
    }

    async fn plug(&self, serial: &str) -> Result<()> {
        if let Some(cable) = self.plugged.lock().unwrap().get(serial)
            && (cable.peer.is_some() || Instant::now() < cable.retry_at)
        {
            return Ok(());
        }
        let port = forward(serial).await?;
        match self.join(port).await {
            Ok(peer) => {
                tracing::info!("cable to {} over {serial}", peer.fmt_short());
                let cable = Plugged { peer: Some(peer), port: Some(port), retry_at: Instant::now() };
                self.plugged.lock().unwrap().insert(serial.to_owned(), cable);
                Ok(())
            }
            Err(err) => {
                unforward(serial, port).await;
                let cable = Plugged { peer: None, port: None, retry_at: Instant::now() + AFTER_FAILURE };
                self.plugged.lock().unwrap().insert(serial.to_owned(), cable);
                Err(err)
            }
        }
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
}

/// The phones adb can use: plugged in and allowed. Phones adb reaches over the network are
/// left out, since the link reaches them better itself.
async fn devices() -> Result<Vec<String>> {
    let listed = adb::run(&["devices"]).await?;
    if !listed.status.success() {
        bail!("adb devices: {}", String::from_utf8_lossy(&listed.stderr).trim());
    }
    Ok(usb_devices(&String::from_utf8_lossy(&listed.stdout)))
}

fn usb_devices(listed: &str) -> Vec<String> {
    listed
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (serial, state) = (words.next()?, words.next()?);
            let networked = serial.contains(':') || serial.contains("._adb-tls-");
            (state == "device" && !networked).then(|| serial.to_owned())
        })
        .collect()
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
        let listed = "List of devices attached\n\
                      18a0c3f2\tdevice\n\
                      4b1e9e01\tunauthorized\n\
                      emulator-5580\tdevice\n\
                      192.168.1.20:5555\tdevice\n\
                      adb-18a0c3f2-Xy._adb-tls-connect._tcp\tdevice\n\
                      7c00aa11\toffline\n";
        assert_eq!(usb_devices(listed), ["18a0c3f2", "emulator-5580"]);
    }
}
