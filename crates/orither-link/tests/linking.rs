//! Linking as setup does it, through nothing but the crate's own calls. In a file of its own,
//! since what a process logs is one for all its tests.

use std::{
    io,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use orither_link::{Device, DeviceKind, Event, Node, NodeConfig};
use tokio::{io::duplex, sync::mpsc::UnboundedReceiver, time::timeout};

async fn start(dir: &Path, name: &str, kind: DeviceKind) -> (Node, UnboundedReceiver<Event>) {
    let device = Device { name: name.into(), kind };
    Node::start(NodeConfig { data_dir: dir.join(name), device, offline: true }).await.unwrap()
}

/// Everything that is logged, down to iroh's traces.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl io::Write for Log {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(line);
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn a_phone_is_linked_for_good_and_its_key_never_logged() {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_writer(move || writer.clone()).init();

    let dir = tempfile::tempdir().unwrap();
    let (computer, mut events) = start(dir.path(), "computer", DeviceKind::Desktop).await;
    let (phone, phone_events) = start(dir.path(), "phone", DeviceKind::Phone).await;
    let linking = computer.start_linking();
    let (near, far) = duplex(1 << 16);
    let (at_computer, at_phone) = tokio::join!(computer.add_cable(near), phone.add_cable(far));
    assert_eq!((at_computer.unwrap(), at_phone.unwrap()), (phone.id(), computer.id()));

    // Of two keys only the last one works, and either could end up in a log.
    let keys = [linking.key(&phone.id()).unwrap(), linking.key(&phone.id()).unwrap()];
    assert!(timeout(Duration::from_secs(1), phone.join(&keys[0])).await.is_err());
    let (near, far) = duplex(1 << 16);
    let (one, two) = tokio::join!(computer.add_cable(near), phone.add_cable(far));
    one.and(two).unwrap();
    let joined = timeout(Duration::from_secs(10), phone.join(&keys[1])).await.unwrap().unwrap();
    assert_eq!((joined.id, joined.device.name.as_str()), (computer.id(), "computer"));
    let paired = async { while !matches!(events.recv().await, Some(Event::Paired(peer)) if peer.id == phone.id()) {} };
    timeout(Duration::from_secs(10), paired).await.expect("the computer says so too");

    // At once, as a test program ends them: each has the other on disk.
    computer.shutdown().await;
    phone.shutdown().await;
    drop((linking, computer, events, phone, phone_events));
    for (name, kind, other) in [("computer", DeviceKind::Desktop, "phone"), ("phone", DeviceKind::Phone, "computer")] {
        let (node, _events) = start(dir.path(), name, kind).await;
        assert_eq!(node.peers().iter().map(|status| status.peer.device.name.clone()).collect::<Vec<_>>(), [other]);
        node.shutdown().await;
    }

    let logged = String::from_utf8_lossy(&log.0.lock().unwrap()).into_owned();
    assert!(logged.contains("did not link"), "this looks at the wrong log");
    assert!(keys.iter().all(|key| !logged.contains(key)));
}
