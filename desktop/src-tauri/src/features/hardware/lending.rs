//! Which phone lends its devices, and those that run now, each as a task of its own. One only
//! starts once the one before it under the same name has let go of everything, and one that was
//! stopped has no say any more.

use std::{
    collections::HashMap,
    future::Future,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use orither_link::PeerId;
use tauri::async_runtime::{self, JoinHandle};

/// The task, and its number, which no other has.
type Running = Arc<Mutex<HashMap<String, (u64, JoinHandle<()>)>>>;

#[derive(Default)]
pub struct Lending {
    /// The phone the devices belong to while they run. Only one lends them at a time.
    lender: Mutex<Option<PeerId>>,
    running: Running,
    /// Held by the one that has a device's name, until all of it is gone.
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    next: AtomicU64,
}

impl Lending {
    pub fn lender(&self) -> Option<PeerId> {
        *self.lender.lock().unwrap()
    }

    pub fn runs(&self, id: &str) -> bool {
        self.running.lock().unwrap().contains_key(id)
    }

    /// Makes room for a phone that connects, and returns whether its devices are to start now.
    /// `theirs` says whether it may lend them while no other phone does.
    pub fn connected(&self, phone: PeerId, theirs: bool) -> bool {
        // It connects anew before its old connection was missed, as after an update of its app or
        // when its cable is plugged in. What runs holds the old one, used or not.
        let back = self.lender() == Some(phone);
        if back {
            self.stop_all();
        }
        (back || theirs) && self.running.lock().unwrap().is_empty()
    }

    /// Runs `work` with a device of `phone`, unless the device runs already. `ended` hears how it
    /// went, but not of one that was stopped.
    pub fn start<W>(&self, id: &str, phone: PeerId, work: W, ended: impl FnOnce(W::Output) + Send + 'static)
    where
        W: Future<Output: Send> + Send + 'static,
    {
        // Held until the task is in the list, so that even one that ends at once finds itself there.
        let mut running = self.running.lock().unwrap();
        if running.contains_key(id) {
            return;
        }
        *self.lender.lock().unwrap() = Some(phone);
        let turn = self.turns.lock().unwrap().entry(id.to_owned()).or_default().clone();
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let (name, others) = (id.to_owned(), self.running.clone());
        let task = async_runtime::spawn(async move {
            let _turn = turn.lock_owned().await;
            let end = work.await;
            let mine = {
                let mut others = others.lock().unwrap();
                let mine = others.get(&name).is_some_and(|(now, _)| *now == number);
                if mine {
                    others.remove(&name);
                }
                mine
            };
            if mine {
                ended(end);
            }
        });
        running.insert(id.to_owned(), (number, task));
    }

    pub fn stop(&self, id: &str) {
        if let Some((_, task)) = self.running.lock().unwrap().remove(id) {
            task.abort();
        }
    }

    pub fn stop_all(&self) {
        self.running.lock().unwrap().drain().for_each(|(_, (_, task))| task.abort());
        *self.lender.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc, thread::sleep, time::Duration};

    use orither_link::{Event, Session};
    use serde_json::json;
    use tokio::{
        io::duplex,
        sync::{mpsc::UnboundedReceiver, watch},
        time::{interval, timeout},
    };

    use super::*;
    use crate::features::linked::{Events, computer_and_phone};

    const MICROPHONE: &str = "microphone";
    const SOON: Duration = Duration::from_secs(5);

    fn phone() -> PeerId {
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a".parse().unwrap()
    }

    /// Says when it is let go of, and takes its time.
    struct Device(&'static str, mpsc::Sender<String>);

    impl Drop for Device {
        fn drop(&mut self) {
            sleep(Duration::from_millis(100));
            let _ = self.1.send(format!("{} gone", self.0));
        }
    }

    /// A device that says it is there, and works until `end` comes.
    async fn work(name: &'static str, say: mpsc::Sender<String>, end: tokio::sync::oneshot::Receiver<()>) {
        let device = Device(name, say);
        device.1.send(format!("{name} there")).unwrap();
        let _ = end.await;
    }

    #[test]
    fn one_waits_until_the_one_before_it_is_gone() {
        let (lending, (say, said)) = (Lending::default(), mpsc::channel());
        let (_old, ending) = tokio::sync::oneshot::channel();
        lending.start(MICROPHONE, phone(), work("old", say.clone(), ending), |()| ());
        assert_eq!(said.recv_timeout(SOON).unwrap(), "old there");
        lending.stop(MICROPHONE);
        let (_new, ending) = tokio::sync::oneshot::channel();
        lending.start(MICROPHONE, phone(), work("new", say, ending), |()| ());
        assert_eq!([(); 2].map(|()| said.recv_timeout(SOON).unwrap()), ["old gone", "new there"]);
        assert!(lending.runs(MICROPHONE));
    }

    #[test]
    fn the_end_of_a_stopped_one_is_not_told_and_leaves_the_next_alone() {
        let (lending, (say, said)) = (Lending::default(), mpsc::channel());
        let ((reaches, reached), (go, goes)) = (mpsc::channel(), mpsc::channel::<()>());
        // It ends by itself, but is stopped before it can say so.
        let old = async move {
            reaches.send(()).unwrap();
            goes.recv().unwrap();
        };
        let tell = say.clone();
        lending.start(MICROPHONE, phone(), old, move |()| tell.send("old ended".into()).unwrap());
        reached.recv_timeout(SOON).unwrap();
        lending.stop(MICROPHONE);
        let (end, ending) = tokio::sync::oneshot::channel();
        let tell = say.clone();
        lending.start(MICROPHONE, phone(), work("new", say, ending), move |()| tell.send("new ended".into()).unwrap());
        go.send(()).unwrap();
        assert_eq!(said.recv_timeout(SOON).unwrap(), "new there");
        assert!(lending.runs(MICROPHONE));

        end.send(()).unwrap();
        assert_eq!([(); 2].map(|()| said.recv_timeout(SOON).unwrap()), ["new gone", "new ended"]);
        assert!(!lending.runs(MICROPHONE));
    }

    #[test]
    fn one_that_ends_at_once_is_not_kept() {
        let (lending, (say, said)) = (Lending::default(), mpsc::channel());
        for _ in 0..50 {
            let say = say.clone();
            lending.start(MICROPHONE, phone(), async {}, move |()| say.send(()).unwrap());
            said.recv_timeout(SOON).unwrap();
            assert!(!lending.runs(MICROPHONE));
        }
    }

    /// Lends a device as the phone's are lent: `used` says whether a program uses it, and only
    /// then does it open a stream, over which sound goes until the connection ends.
    async fn lend(name: &'static str, session: Session, mut used: watch::Receiver<bool>) -> anyhow::Result<()> {
        used.wait_for(|used| *used).await?;
        let mut sound = session.open("test", name, json!(session.on_cable())).await?.send;
        let mut due = interval(Duration::from_millis(10));
        loop {
            due.tick().await;
            sound.write_all(&[7; 64]).await?;
        }
    }

    /// The devices whose sound the phone hears, each time it begins, and whether over the cable.
    fn hear(mut events: Events) -> UnboundedReceiver<(String, bool)> {
        let (heard, hears) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                let Event::Stream(mut stream) = event else { continue };
                let heard = heard.clone();
                tokio::spawn(async move {
                    if stream.stream.recv.read_exact(&mut [0; 640]).await.is_ok() {
                        let _ = heard.send((stream.method, stream.body == true));
                    }
                    while stream.stream.recv.read_exact(&mut [0; 64]).await.is_ok() {}
                });
            }
        });
        hears
    }

    /// Whether they are in use when the connection changes, or only later, as the camera here.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_devices_of_a_phone_that_connects_anew_go_on() {
        const DEVICES: [&str; 3] = [MICROPHONE, "speaker", "camera"];
        let folder = std::env::temp_dir().join(format!("orither-lending-{}", std::process::id()));
        let [(computer, mut events), (phone, phone_events)] = computer_and_phone(&folder).await;
        let mut hears = hear(phone_events);
        let lending = Arc::new(Lending::default());
        let uses = DEVICES.map(|name| watch::Sender::new(name != "camera"));

        // What the app does as a phone connects. Whether it hears first that the old connection is
        // gone depends on which of the two lets go of that sooner, so here it never does.
        let (node, lends, used) = (computer.clone(), lending.clone(), uses.each_ref().map(watch::Sender::subscribe));
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                let Event::Connected(peer) = event else { continue };
                let Some(session) = node.session(&peer.id) else { continue };
                if lends.connected(peer.id, true) {
                    for (name, used) in DEVICES.into_iter().zip(&used) {
                        lends.start(name, peer.id, lend(name, session.clone(), used.clone()), |_| ());
                    }
                }
            }
        });

        let (near, far) = duplex(1 << 16);
        let (one, two) = tokio::join!(computer.add_nearby(near), phone.add_nearby(far));
        one.and(two).unwrap();
        let mut heard = async |names: &[&str], over_cable| {
            let mut missing = names.to_vec();
            while !missing.is_empty() {
                let (name, cable) = timeout(SOON, hears.recv()).await.unwrap_or_else(|_| panic!("no {missing:?}")).unwrap();
                missing.retain(|missing| *missing != name || cable != over_cable);
            }
        };
        heard(&[MICROPHONE, "speaker"], false).await;

        // The cable is another connection, which takes the first one's place while both are up.
        let (near, far) = duplex(1 << 16);
        let (one, two) = tokio::join!(computer.add_cable(near), phone.add_cable(far));
        one.and(two).unwrap();
        heard(&[MICROPHONE, "speaker"], true).await;
        // One that nobody used meanwhile must not have kept the old connection either.
        uses[2].send_replace(true);
        heard(&["camera"], true).await;

        assert!(DEVICES.iter().all(|name| lending.runs(name)));
        lending.stop_all();
        computer.shutdown().await;
        phone.shutdown().await;
        let _ = std::fs::remove_dir_all(&folder);
    }
}
