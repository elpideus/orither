//! Reaches the phone over Bluetooth when no local network connects the two. The
//! computer makes the call because a phone takes it without asking anyone, while
//! a computer would stop to ask its user. So the two are never paired over
//! Bluetooth, and the link on top keeps the connection encrypted by itself.

#[cfg(target_os = "linux")]
#[path = "nearby/linux.rs"]
mod bluetooth;
#[cfg(not(target_os = "linux"))]
#[path = "nearby/unsupported.rs"]
mod bluetooth;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::Result;
use orither_link::{Peer, PeerId, PeerStatus, Route};
use serde_json::Value;
use tokio::{sync::Notify, time::timeout};

use super::{Feature, Phone};
use crate::preferences;

/// Calling a phone that is out of range keeps the radio busy for seconds.
const RECHECK: Duration = Duration::from_secs(120);
const ADDRESSES: &str = "nearby-phones";

pub struct Nearby {
    phone: Phone,
    addresses: Mutex<HashMap<String, String>>,
    wake: Notify,
}

impl Nearby {
    pub fn start(phone: Phone) -> Arc<dyn Feature> {
        let addresses = preferences::read(&phone.app, ADDRESSES).unwrap_or_default();
        let nearby = Arc::new(Self { phone, addresses: Mutex::new(addresses), wake: Notify::new() });
        tauri::async_runtime::spawn(nearby.clone().keep_calling());
        nearby
    }

    async fn keep_calling(self: Arc<Self>) {
        loop {
            let node = &self.phone.node;
            let due = worth_calling(&node.peers(), |peer| node.has_nearby(peer), &self.addresses.lock().unwrap());
            for address in due {
                match self.call(&address).await {
                    Ok(peer) => tracing::info!("Bluetooth link to {}", peer.fmt_short()),
                    Err(err) => tracing::debug!("no Bluetooth link: {err:#}"),
                }
            }
            let _ = timeout(RECHECK, self.wake.notified()).await;
        }
    }


    async fn call(&self, address: &str) -> Result<PeerId> {
        self.phone.node.add_nearby(bluetooth::dial(address).await?).await
    }
}

/// The addresses of the phones with no Bluetooth link yet, except where a local network or a cable does better.
fn worth_calling(phones: &[PeerStatus], has_link: impl Fn(&PeerId) -> bool, addresses: &HashMap<String, String>) -> Vec<String> {
    let missing = phones.iter().filter(|phone| !matches!(phone.route, Some(Route::Local | Route::Cable)) && !has_link(&phone.peer.id));
    missing.filter_map(|phone| addresses.get(&phone.peer.id.to_string()).cloned()).collect()
}

#[async_trait::async_trait]
impl Feature for Nearby {
    fn id(&self) -> &'static str {
        "nearby"
    }

    fn disconnected(&self, _peer: &PeerId) {
        self.wake.notify_one();
    }

    fn replaced(&self, old: &PeerId, new: &Peer) {
        let mut addresses = self.addresses.lock().unwrap();
        if preferences::hand_over(&mut addresses, old, &new.id) {
            preferences::write(&self.phone.app, ADDRESSES, &*addresses);
        }
    }

    fn notice(&self, peer: &PeerId, method: &str, body: &Value) -> bool {
        let Some(address) = body["address"].as_str().filter(|_| method == "address") else {
            return false;
        };
        let mut addresses = self.addresses.lock().unwrap();
        if addresses.insert(peer.to_string(), address.to_owned()).as_deref() != Some(address) {
            preferences::write(&self.phone.app, ADDRESSES, &*addresses);
        }
        self.wake.notify_one();
        true
    }
}

#[cfg(test)]
mod tests {
    use orither_link::{Device, DeviceKind};

    use super::*;

    #[test]
    fn a_phone_is_called_however_near_another_one_is() {
        let ids = [
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
        ];
        let addresses = HashMap::from(ids.map(|id| (id.parse::<PeerId>().unwrap().to_string(), id[..4].to_owned())));
        let calls = |routes: [Option<Route>; 2], linked: bool| {
            let phones = ids.iter().zip(routes).map(|(id, route)| {
                let device = Device { name: "Phone".into(), kind: DeviceKind::Phone };
                PeerStatus { peer: Peer { id: id.parse().unwrap(), device, paired_at: 0 }, online: route.is_some(), route }
            });
            worth_calling(&phones.collect::<Vec<_>>(), |_| linked, &addresses).join(" ")
        };
        assert_eq!(calls([Some(Route::Local), None], false), "3d40");
        assert_eq!(calls([Some(Route::Relay), Some(Route::Cable)], false), "d75a");
        assert_eq!(calls([None, None], false), "d75a 3d40");
        assert_eq!(calls([None, None], true), "");
    }
}
