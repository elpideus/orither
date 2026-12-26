//! Streams between two linked devices, through nothing but the crate's own calls.

use std::{
    io,
    path::Path,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use orither_link::{Device, DeviceKind, Event, Node, NodeConfig, Session};
use serde_json::json;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt, ReadBuf, duplex, split},
    sync::mpsc::UnboundedReceiver,
    time::timeout,
};

const SOON: Duration = Duration::from_secs(10);

async fn start(dir: &Path, name: &str, kind: DeviceKind) -> (Node, UnboundedReceiver<Event>) {
    let device = Device { name: name.into(), kind };
    Node::start(NodeConfig { data_dir: dir.join(name), device, offline: true }).await.unwrap()
}

/// A computer and a phone, linked over a cable, with the computer's session.
async fn linked(dir: &Path) -> (Node, Node, UnboundedReceiver<Event>, Session) {
    let (computer, _events) = start(dir, "computer", DeviceKind::Desktop).await;
    let (phone, phone_events) = start(dir, "phone", DeviceKind::Phone).await;
    let linking = computer.start_linking();
    let (near, far) = duplex(1 << 16);
    let (one, two) = tokio::join!(computer.add_cable(near), phone.add_cable(far));
    one.and(two).unwrap();
    timeout(SOON, phone.join(&linking.key(&phone.id()).unwrap())).await.unwrap().unwrap();
    let session = timeout(SOON, async {
        loop {
            match computer.session(&phone.id()) {
                Some(session) => break session,
                None => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
    });
    let session = session.await.expect("the two are connected");
    (computer, phone, phone_events, session)
}

#[tokio::test]
async fn a_call_after_the_link_ended_fails_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (computer, phone, _phone_events, session) = linked(dir.path()).await;
    phone.shutdown().await;
    timeout(SOON, async {
        while session.is_alive() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the computer hears of it");
    // Its own tasks have heard of it too by then.
    tokio::time::sleep(Duration::from_millis(200)).await;

    let answer = timeout(SOON, session.call("screen", "stop", json!({}))).await;
    assert!(answer.expect("it does not wait for an answer").is_err());
    computer.shutdown().await;
}

/// Gives a part of a file, and then what a memory card says that was pulled out.
struct Failing(bool);

impl AsyncRead for Failing {
    fn poll_read(mut self: Pin<&mut Self>, _: &mut Context<'_>, into: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        if std::mem::replace(&mut self.0, true) {
            return Poll::Ready(Err(io::Error::other("the card is gone")));
        }
        into.put_slice(b"half");
        Poll::Ready(Ok(()))
    }
}

#[tokio::test]
async fn whoever_gets_a_file_can_tell_whether_it_is_whole() {
    let dir = tempfile::tempdir().unwrap();
    let (computer, phone, mut phone_events, session) = linked(dir.path()).await;
    let mut asked = async || {
        let (ours, theirs) = tokio::join!(session.open("files", "read", json!({})), async {
            loop {
                if let Some(Event::Stream(incoming)) = phone_events.recv().await {
                    break incoming.stream;
                }
            }
        });
        (ours.unwrap().recv, theirs)
    };

    let (mut file, stream) = asked().await;
    let giving = tokio::spawn(stream.give_whole(&b"the file"[..]));
    assert_eq!(timeout(SOON, file.read_to_end(64)).await.unwrap().unwrap(), b"the file");
    timeout(SOON, giving).await.unwrap().unwrap().unwrap();

    let (mut file, stream) = asked().await;
    let giving = tokio::spawn(stream.give_whole(Failing(false)));
    assert!(timeout(SOON, file.read_to_end(64)).await.unwrap().is_err(), "a part looks like the whole file");
    assert!(timeout(SOON, giving).await.unwrap().unwrap().is_err());

    // Somebody closes it on the phone, in the middle.
    let (mut file, stream) = asked().await;
    let (mut disk, reads) = duplex(64);
    disk.write_all(b"half").await.unwrap();
    let giving = tokio::spawn(stream.give_whole(reads));
    timeout(SOON, file.read_exact(&mut [0; 4])).await.unwrap().unwrap();
    giving.abort();
    assert!(timeout(SOON, file.read_to_end(64)).await.unwrap().is_err(), "a part looks like the whole file");

    computer.shutdown().await;
    phone.shutdown().await;
}

#[tokio::test]
async fn a_stream_that_is_broken_off_ends_for_the_one_who_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let (computer, phone, mut phone_events, session) = linked(dir.path()).await;

    let mut stream = session.open("files", "write", json!({ "size": 100 })).await.unwrap();
    stream.send.write_all(b"half").await.unwrap();
    let incoming = timeout(SOON, async {
        loop {
            if let Some(Event::Stream(incoming)) = phone_events.recv().await {
                break incoming.stream;
            }
        }
    });
    let incoming = incoming.await.unwrap();
    let (app, socket) = duplex(1 << 16);
    let (reader, writer) = split(socket);
    let bridge = tokio::spawn(incoming.bridge(reader, writer));
    let (mut from_computer, mut to_computer) = split(app);
    let mut got = [0; 4];
    timeout(SOON, from_computer.read_exact(&mut got)).await.unwrap().unwrap();

    stream.send.reset(1u32.into()).unwrap();
    let mut rest = Vec::new();
    timeout(SOON, from_computer.read_to_end(&mut rest)).await.expect("it ends").unwrap();
    assert!(rest.is_empty());
    // The other direction still works: the phone says what it made of that.
    to_computer.write_all(b"not saved").await.unwrap();
    to_computer.shutdown().await.unwrap();
    let said = timeout(SOON, stream.recv.read_to_end(64)).await.unwrap().unwrap();
    assert_eq!(said, b"not saved");
    assert!(timeout(SOON, bridge).await.unwrap().unwrap().is_err());

    computer.shutdown().await;
    phone.shutdown().await;
}
