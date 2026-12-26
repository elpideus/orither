//! Introducing two devices that have never met, over the cable between them.
//!
//! The computer makes a key for the phone at the other end of its cable, and setup hands it to
//! that phone by adb. Each side then proves to the other that it holds the key. On a cable both
//! use their permanent identity from the first byte, so a proof can only be about the device
//! that gives it, and is of no use to anybody who sees it.
//!
//! The order of saving matters: the host saves before it replies and the joiner
//! saves before it hangs up. Each side starts dialing only after the other has
//! saved, so neither can be refused as a stranger during the handover.

use std::{collections::HashSet, fmt, sync::Arc, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use iroh::{
    Endpoint, EndpointAddr, TransportAddr,
    endpoint::{Connection, ConnectionError, SendStream, VarInt},
};
use rand::Rng;
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, sleep, timeout};

use crate::{
    frame,
    nearby::Nearby,
    place::Place,
    store::{Device, PeerId},
};

pub(crate) const ALPN: &[u8] = b"orither/pair/2";
const CONTEXT: &str = "orither 2026-12-25 linking over a cable";
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// 130 bits, so nobody has to count guesses.
const KEY_LEN: usize = 26;

/// How long a phone looks for the computer whose key it was given.
const JOIN_WITHIN: Duration = Duration::from_secs(30);
/// How long a joiner may take over its part, so that one that went quiet holds up nobody.
const EXCHANGE_WITHIN: Duration = Duration::from_secs(10);
/// A cable answers in milliseconds, or was pulled out.
const ATTEMPT_WITHIN: Duration = Duration::from_secs(5);
/// How long a joiner that was turned down waits for another computer. Then it says so, and the
/// setup that gave it the key makes another.
const OTHERS_WITHIN: Duration = Duration::from_secs(2);
/// How often a joiner looks for a computer that was plugged in meanwhile.
const CABLE_CHECK: Duration = Duration::from_millis(250);
/// What a joiner hangs up with once it has saved the host.
pub(crate) const PAIRED: &[u8] = b"paired";
/// What a host hangs up with that turned the joiner down.
const WRONG_KEY: VarInt = VarInt::from_u32(1);
const NO_KEY: VarInt = VarInt::from_u32(2);

pub(crate) type Mac = [u8; 32];

/// Another key each time, as setup hands it to the phone.
pub(crate) fn random_key() -> String {
    let mut rng = rand::rng();
    (0..KEY_LEN).map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char).collect()
}

/// What the proofs are made with.
pub(crate) fn mac_of(key: &str) -> Mac {
    blake3::derive_key(CONTEXT, key.as_bytes())
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Introduction {
    pub id: PeerId,
    pub device: Device,
    proof: String,
    /// Where the device is. Only the host says so here, in answer to a proof: the first
    /// session needs it, before either has told the other.
    #[serde(default, skip_serializing_if = "Place::is_empty")]
    pub at: Place,
}

impl Introduction {
    pub(crate) fn new(id: PeerId, device: &Device, mac: &Mac) -> Self {
        Self { id, device: device.clone(), proof: proof(mac, &id).to_hex().to_string(), at: Place::default() }
    }

    pub(crate) fn proves(&self, mac: &Mac) -> bool {
        blake3::Hash::from_hex(&self.proof).is_ok_and(|given| given == proof(mac, &self.id))
    }
}

/// Bound to who gives it, so that what one device said is no proof for another.
fn proof(mac: &Mac, id: &PeerId) -> blake3::Hash {
    blake3::keyed_hash(mac, id.as_bytes())
}

/// Persists a newly introduced device, and where it is as far as it said.
pub(crate) type Save = Arc<dyn Fn(PeerId, Device, Place) + Send + Sync>;

/// Why a host turned a joiner down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TurnedDown {
    /// It does not hold the key that was made for it.
    WrongKey,
    /// There is none for it, or none any more.
    NoKey,
}

impl TurnedDown {
    pub(crate) fn hang_up(self, conn: &Connection) {
        match self {
            Self::WrongKey => conn.close(WRONG_KEY, b"wrong key"),
            Self::NoKey => conn.close(NO_KEY, b"no key"),
        }
    }

    /// What a host that ended `conn` meant by it.
    fn said_on(conn: &Connection) -> Option<Self> {
        let Some(ConnectionError::ApplicationClosed(close)) = conn.close_reason() else { return None };
        [(WRONG_KEY, Self::WrongKey), (NO_KEY, Self::NoKey)].into_iter().find(|(code, _)| *code == close.error_code).map(|(_, why)| why)
    }
}

impl fmt::Display for TurnedDown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WrongKey => "the computer turned the key down",
            Self::NoKey => "the computer has no key for this phone",
        })
    }
}

impl std::error::Error for TurnedDown {}

/// How the visit of a joiner that proved the key ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Visit {
    Paired,
    /// The connection broke before the joiner said that it saved this device.
    Unsure,
}

/// Hears who a joiner says it is, and where the answer to that goes.
pub(crate) async fn introduced(conn: &Connection) -> Result<(SendStream, Introduction)> {
    let introduced = async {
        let (send, mut recv) = conn.accept_bi().await?;
        anyhow::Ok((send, frame::read_small(&mut recv).await?))
    };
    timeout(EXCHANGE_WITHIN, introduced).await.context("the joiner went quiet")?
}

/// Introduces this device to a joiner that proved the key and is saved.
pub(crate) async fn reply(conn: &Connection, mut send: SendStream, me: Introduction) -> Visit {
    let goodbye = async {
        frame::write(&mut send, &me).await?;
        send.finish()?;
        // The joiner hangs up once it has saved us too.
        anyhow::Ok(conn.closed().await)
    };
    match timeout(EXCHANGE_WITHIN, goodbye).await {
        Ok(Ok(ConnectionError::ApplicationClosed(close))) if close.reason == PAIRED => Visit::Paired,
        _ => Visit::Unsure,
    }
}

/// The phone that was given a key.
pub(crate) struct Joiner {
    device: Device,
    save: Save,
    mac: Mac,
}

impl Joiner {
    pub(crate) fn new(key: &str, device: Device, save: Save) -> Result<Self> {
        let whole = key.len() == KEY_LEN && key.bytes().all(|byte| ALPHABET.contains(&byte));
        ensure!(whole, "this is not a key from Orither on a computer");
        Ok(Self { device, save, mac: mac_of(key) })
    }

    /// Links with the computer that made the key, over whatever cable is plugged in, now or
    /// while this waits.
    pub(crate) async fn join(&self, endpoint: &Endpoint, cable: &Nearby) -> Result<PeerId> {
        timeout(JOIN_WITHIN, self.over_cable(endpoint, cable)).await.context("no computer on a cable took the key")?
    }

    async fn over_cable(&self, endpoint: &Endpoint, cable: &Nearby) -> Result<PeerId> {
        // Computers that turned the key down, and will again: they did not make it, or no longer
        // know it. Whatever else is plugged in can say so too, so this gives the right one time.
        let mut others = HashSet::new();
        let mut turned_down: Option<(TurnedDown, Instant)> = None;
        loop {
            others.retain(|host| cable.has_link(host));
            if let Some((why, since)) = turned_down
                && since.elapsed() >= OTHERS_WITHIN
                && cable.linked().iter().all(|host| others.contains(host))
            {
                bail!(why);
            }
            for host in cable.linked() {
                if others.contains(&host) {
                    continue;
                }
                let unplugged = async {
                    while cable.has_link(&host) {
                        sleep(CABLE_CHECK).await;
                    }
                };
                tokio::select! {
                    attempt = timeout(ATTEMPT_WITHIN, self.redeem(endpoint, cable, host)) => match attempt {
                        Ok(Ok(())) => return Ok(host),
                        Ok(Err(err)) => {
                            tracing::info!("linking over the cable: {err:#}");
                            if let Some(why) = err.downcast_ref::<TurnedDown>() {
                                others.insert(host);
                                // The first says most: a key that ended for it is unknown from then on.
                                turned_down.get_or_insert((*why, Instant::now()));
                            }
                        }
                        Err(_) => tracing::info!("the computer on the cable did not answer"),
                    },
                    () = unplugged => tracing::info!("the cable went away while linking"),
                }
            }
            sleep(CABLE_CHECK).await;
        }
    }

    /// Proves the key to `host`, and links with it if it proves the same.
    pub(crate) async fn redeem(&self, endpoint: &Endpoint, cable: &Nearby, host: PeerId) -> Result<()> {
        let address = EndpointAddr::new(host).with_addrs([TransportAddr::Custom(cable.address(&host))]);
        let conn = endpoint.connect(address, ALPN).await?;
        let exchange = async {
            let (mut send, mut recv) = conn.open_bi().await?;
            frame::write(&mut send, &Introduction::new(endpoint.id(), &self.device, &self.mac)).await?;
            anyhow::Ok(frame::read_small::<Introduction>(&mut recv).await?)
        };
        let reply = match exchange.await {
            Ok(reply) => reply,
            Err(err) => match TurnedDown::said_on(&conn) {
                Some(why) => bail!(why),
                None => return Err(err),
            },
        };
        // What this device says about itself proves the key too, and could come back to it.
        if reply.id != host || !reply.proves(&self.mac) {
            bail!(TurnedDown::WrongKey);
        }
        (self.save)(reply.id, reply.device, reply.at);
        conn.close(0u32.into(), PAIRED);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DeviceKind;

    #[test]
    fn a_proof_takes_the_key_and_is_about_one_device() {
        let (mac, other) = (mac_of(&random_key()), mac_of(&random_key()));
        let device = Device { name: "x".into(), kind: DeviceKind::Phone };
        let id = || iroh::SecretKey::generate().public();
        let mut joiner = Introduction::new(id(), &device, &mac);
        assert!(joiner.proves(&mac) && !joiner.proves(&other));
        joiner.id = id();
        assert!(!joiner.proves(&mac), "somebody else's proof");
        joiner.proof = "not hex".into();
        assert!(!joiner.proves(&mac));
    }

    #[test]
    fn only_a_whole_key_is_tried() {
        let joiner = |key: &str| Joiner::new(key, Device { name: "x".into(), kind: DeviceKind::Phone }, Arc::new(|_, _, _| {})).is_ok();
        let key = random_key();
        assert!(joiner(&key));
        assert_ne!(key, random_key());
        // The codes and links of 0.6.5 among them.
        for wrong in ["", &key[1..], &format!("{key}A"), &key.to_lowercase(), "K7QM-2XPD", &format!("orither://pair/{key}")] {
            assert!(!joiner(wrong), "{wrong}");
        }
    }
}
