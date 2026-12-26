//! A computer and a phone for tests, that know each other with no network at all.

use std::path::Path;

use orither_link::{Device, DeviceKind, Event, Node, NodeConfig, Peer};
use tokio::{io::duplex, sync::mpsc::UnboundedReceiver};

pub type Events = UnboundedReceiver<Event>;

pub async fn computer_and_phone(folder: &Path) -> [(Node, Events); 2] {
    let start = async |name: &str, kind| {
        let device = Device { name: name.into(), kind };
        Node::start(NodeConfig { data_dir: folder.join(name), device, offline: true }).await.unwrap()
    };
    let both = async || [start("computer", DeviceKind::Desktop).await, start("phone", DeviceKind::Phone).await];
    let known = both().await.map(|(node, _)| node);
    let [computer, phone] = &known;
    for (one, other) in [(computer, phone), (phone, computer)] {
        let peers = [Peer { id: other.id(), device: other.device().clone(), paired_at: 0 }];
        std::fs::write(folder.join(&one.device().name).join("peers.json"), serde_json::to_vec(&peers).unwrap()).unwrap();
    }
    for node in known {
        node.shutdown().await;
    }
    both().await
}

/// The same two, connected, as the computer has heard.
pub async fn connected(folder: &Path) -> [(Node, Events); 2] {
    let [(computer, mut events), (phone, phone_events)] = computer_and_phone(folder).await;
    let (near, far) = duplex(1 << 16);
    let (one, two) = tokio::join!(computer.add_nearby(near), phone.add_nearby(far));
    one.and(two).unwrap();
    while !matches!(events.recv().await.unwrap(), Event::Connected(_)) {}
    [(computer, events), (phone, phone_events)]
}
