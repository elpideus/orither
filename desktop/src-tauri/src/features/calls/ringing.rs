//! A phone that rings, as a notification of this computer with Answer and Decline. Orither's
//! window shows its calls itself, but it may be closed to the tray, minimized or behind others,
//! so the notification is there for as long as the phone rings and the window is not in front.
//! A notification leaves the keyboard with whatever the person types in.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use anyhow::Result;
use orither_link::{PeerId, Session};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{Manager, async_runtime};
use tokio::{
    io::AsyncReadExt,
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    time::{sleep, timeout},
};

use super::super::{
    Phone,
    notifications::{Button, Own, OwnNote, Rings, opens},
    screen,
};
use crate::link::Link;

/// The caller's number, and with it the name, comes a moment after the phone starts to ring.
const NAMED_WITHIN: Duration = Duration::from_millis(300);
/// How long the caller's picture and the like may hold the notification up.
const FETCH_WITHIN: Duration = Duration::from_millis(1500);
/// How often it is looked whether the window came to the front, or left it, while a phone rings.
const LOOKS_EVERY: Duration = Duration::from_millis(500);
/// More than a caller's picture needs, which the phone sends small.
const MAX_PICTURE: u64 = 1024 * 1024;
/// The start of these notifications' keys, before the phone's id and the call's.
const NOTE: &str = "call/";
/// The buttons, and what the phone calls the same.
const ANSWER: &str = "answer";
const DECLINE: &str = "decline";

/// A call that rings, as the phone describes it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Caller {
    id: String,
    source: String,
    app: String,
    app_label: String,
    name: String,
    number: Option<String>,
    picture: bool,
    video: bool,
    can: Can,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
struct Can {
    answer: bool,
    decline: bool,
}

impl Caller {
    fn who(&self) -> &str {
        let number = self.number.as_deref().unwrap_or_default();
        [self.name.as_str(), number].into_iter().find(|name| !name.is_empty()).unwrap_or("Unknown caller")
    }

    fn says(&self) -> String {
        let kind = if self.video { "video call" } else { "call" };
        if self.source == "cellular" { format!("Incoming {kind}") } else { format!("Incoming {} {kind}", self.app_label) }
    }

    /// What can be pressed. `here` is whether the call can sound on this computer.
    fn buttons(&self, here: bool) -> Vec<Button> {
        let answer = Button { id: ANSWER, label: if here { "Answer" } else { "Answer on your phone" } };
        let decline = Button { id: DECLINE, label: "Decline" };
        [(self.can.answer, answer), (self.can.decline, decline)].into_iter().filter_map(|(can, button)| can.then_some(button)).collect()
    }
}

/// The calls that ring among those a phone lists.
fn callers(calls: &Value) -> Vec<Caller> {
    let calls = calls["calls"].as_array().map(Vec::as_slice).unwrap_or_default();
    calls.iter().filter(|call| call["state"] == "ringing").filter_map(|call| Caller::deserialize(call).ok()).collect()
}

/// A call by its phone and its id there.
type Key = (PeerId, String);

fn note_key((peer, id): &Key) -> String {
    format!("{NOTE}{peer}/{id}")
}

fn key_of(note: &str) -> Option<Key> {
    let (peer, id) = note.strip_prefix(NOTE)?.split_once('/')?;
    Some((peer.parse().ok()?, id.to_owned()))
}

/// The calls that ring now, and those that show as a notification.
#[derive(Default)]
struct Board {
    ringing: HashMap<Key, Caller>,
    shown: HashMap<Key, Caller>,
}

impl Board {
    /// These ring on `peer`, and no others.
    fn told(&mut self, (peer, callers): (PeerId, Vec<Caller>)) {
        self.ringing.retain(|(phone, _), _| *phone != peer);
        self.ringing.extend(callers.into_iter().map(|caller| ((peer, caller.id.clone()), caller)));
    }

    /// Those whose notification has to go, which counts as gone from now on.
    fn over(&mut self, in_front: bool) -> Vec<Key> {
        let over: Vec<Key> = self.shown.keys().filter(|key| in_front || !self.ringing.contains_key(*key)).cloned().collect();
        self.shown.retain(|key, _| !over.contains(key));
        over
    }

    /// One that does not show yet, or not as it is now.
    fn due(&self, in_front: bool) -> Option<Key> {
        let due = |(key, caller): &(&Key, &Caller)| self.shown.get(*key) != Some(*caller);
        self.ringing.iter().filter(|_| !in_front).find(due).map(|(key, _)| key.clone())
    }
}

/// Follows the phones' calls and shows those that ring.
pub struct Ringing(UnboundedSender<(PeerId, Vec<Caller>)>);

impl Ringing {
    pub fn start(phone: Phone, notes: Own) -> Self {
        let (said, hearing) = unbounded_channel();
        async_runtime::spawn(follow(phone, notes, hearing));
        Self(said)
    }

    /// The phone says which calls it has.
    pub fn told(&self, peer: PeerId, calls: &Value) {
        let _ = self.0.send((peer, callers(calls)));
    }

    /// The phone is not connected any more.
    pub fn gone(&self, peer: PeerId) {
        let _ = self.0.send((peer, Vec::new()));
    }
}

async fn follow(phone: Phone, notes: Own, mut hearing: UnboundedReceiver<(PeerId, Vec<Caller>)>) {
    let mut board = Board::default();
    loop {
        if board.ringing.is_empty() {
            let Some(said) = hearing.recv().await else { return };
            board.told(said);
        } else if let Ok(said) = timeout(LOOKS_EVERY, hearing.recv()).await {
            let Some(said) = said else { return };
            board.told(said);
        }
        settle(&phone, &notes, &mut board, &mut hearing).await;
    }
}

/// Makes the notifications match the calls that ring.
async fn settle(phone: &Phone, notes: &Own, board: &mut Board, hearing: &mut UnboundedReceiver<(PeerId, Vec<Caller>)>) {
    let mut catch_up = |board: &mut Board| {
        while let Ok(said) = hearing.try_recv() {
            board.told(said);
        }
    };
    loop {
        catch_up(board);
        let in_front = !board.ringing.is_empty() && crate::window_in_front(&phone.app);
        board.over(in_front).iter().for_each(|key| notes.close(note_key(key)));
        let Some(key) = board.due(in_front) else { return };
        let again = board.shown.contains_key(&key);
        if !again {
            sleep(NAMED_WITHIN).await;
            catch_up(board);
        }
        let Some(caller) = board.ringing.get(&key).cloned() else { continue };
        let rings = describe(phone, &key, &caller, again).await;
        catch_up(board);
        // It may have stopped meanwhile.
        if board.ringing.contains_key(&key) {
            notes.ring(rings);
            board.shown.insert(key, caller);
        }
    }
}

async fn describe(phone: &Phone, key: &Key, caller: &Caller, again: bool) -> Rings {
    let peer = &key.0;
    let session = phone.session_of(peer).ok();
    let icon = async { screen::app_icon(phone, session.as_ref()?, &caller.app).await.ok() };
    let picture = async { picture(session.as_ref().filter(|_| caller.picture)?, &caller.id).await.ok() };
    let here = async { phone.app.try_state::<Link>()?.call("calls", "audio", json!({ "peer": peer.to_string() })).await.ok()?["here"].as_bool() };
    let (icon, picture, here) = tokio::join!(timeout(FETCH_WITHIN, icon), timeout(FETCH_WITHIN, picture), timeout(FETCH_WITHIN, here));
    let note = OwnNote {
        key: note_key(key),
        app: opens("calls"),
        label: caller.app_label.clone(),
        title: caller.who().to_owned(),
        text: caller.says(),
        icon: icon.ok().flatten(),
        conversation: None,
    };
    let buttons = caller.buttons(here.ok().flatten().unwrap_or(true));
    Rings { note, origin: phone.name(peer), picture: picture.ok().flatten(), buttons, again }
}

async fn picture(session: &Session, id: &str) -> Result<Vec<u8>> {
    let stream = session.open("calls", "picture", json!({ "id": id })).await?;
    let mut png = Vec::new();
    stream.recv.take(MAX_PICTURE).read_to_end(&mut png).await?;
    Ok(png)
}

/// Somebody pressed a button of the notification `note`.
pub fn pressed(phone: &Phone, note: &str, button: &str) {
    let Some((peer, id)) = key_of(note) else { return };
    let method = match button {
        ANSWER => ANSWER,
        DECLINE => DECLINE,
        _ => return,
    };
    let phone = phone.clone();
    async_runtime::spawn(async move {
        // On Windows the press can be what starts Orither, before the phone is back.
        let waited = Instant::now();
        while phone.session_of(&peer).is_err() && waited.elapsed() < crate::PHONE_APPEARS_IN {
            sleep(Duration::from_millis(250)).await;
        }
        let done = act(&phone, &peer, &id, method).await;
        if let Err(err) = &done {
            tracing::warn!("a call could not be told to {method}: {err:#}");
        }
        // A call taken here goes on in the window, which can end it. One that could not be
        // declined still rings there.
        if method == ANSWER || done.is_err() {
            crate::show_window(&phone.app);
        }
    });
}

async fn act(phone: &Phone, peer: &PeerId, id: &str, method: &str) -> Result<()> {
    let link = phone.app.state::<Link>();
    let peer = peer.to_string();
    // The sound goes first where the person talks when they answer here, as in the window.
    if method == ANSWER {
        link.call("calls", "talk", json!({ "peer": peer })).await?;
    }
    link.call_on(Some(&peer), "calls", method, json!({ "id": id })).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phones() -> (PeerId, PeerId) {
        // The public keys of RFC 8032's first two Ed25519 test vectors.
        let first = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a".parse().unwrap();
        let second = "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c".parse().unwrap();
        (first, second)
    }

    fn call(id: &str, state: &str, name: &str) -> Value {
        json!({
            "id": id, "source": "cellular", "app": "com.android.dialer", "appLabel": "Phone", "name": name, "number": null,
            "picture": false, "video": false, "state": state, "since": 1, "can": { "answer": true, "decline": true, "hangup": false },
        })
    }

    fn listed(calls: &[Value]) -> Vec<Caller> {
        callers(&json!({ "calls": calls }))
    }

    /// Takes the notifications of `board` as far as they go, and says what was done.
    fn settled(board: &mut Board, in_front: bool) -> Vec<String> {
        let mut done: Vec<String> = board.over(in_front).iter().map(|(_, id)| format!("close {id}")).collect();
        while let Some(key) = board.due(in_front) {
            let caller = board.ringing[&key].clone();
            let what = if board.shown.contains_key(&key) { "change" } else { "show" };
            done.push(format!("{what} {} {}", key.1, caller.who()));
            board.shown.insert(key, caller);
        }
        done
    }

    #[test]
    fn a_phone_that_rings_shows_until_it_stops() {
        let (phone, _) = phones();
        let mut board = Board::default();
        board.told((phone, listed(&[call("cellular:1", "ringing", "")])));
        assert_eq!(settled(&mut board, false), ["show cellular:1 Unknown caller"]);
        assert!(settled(&mut board, false).is_empty());
        // The name comes a moment later, and nothing pops up again for it.
        board.told((phone, listed(&[call("cellular:1", "ringing", "Ada")])));
        assert_eq!(settled(&mut board, false), ["change cellular:1 Ada"]);
        for state in ["active", "ended"] {
            let mut board = Board { ringing: board.ringing.clone(), shown: board.shown.clone() };
            board.told((phone, listed(&[call("cellular:1", state, "Ada")])));
            assert_eq!(settled(&mut board, false), ["close cellular:1"]);
        }
    }

    #[test]
    fn the_window_in_front_shows_it_instead() {
        let (phone, _) = phones();
        let mut board = Board::default();
        board.told((phone, listed(&[call("cellular:1", "ringing", "Ada")])));
        assert!(settled(&mut board, true).is_empty());
        // Closed to the tray, minimized or covered while the phone still rings, and back.
        assert_eq!(settled(&mut board, false), ["show cellular:1 Ada"]);
        assert_eq!(settled(&mut board, true), ["close cellular:1"]);
    }

    #[test]
    fn each_phone_rings_for_itself() {
        let (work, personal) = phones();
        let mut board = Board::default();
        board.told((work, listed(&[call("cellular:1", "ringing", "Ada")])));
        board.told((personal, listed(&[call("cellular:1", "ringing", "Bo"), call("cellular:0", "active", "Cy")])));
        assert_eq!(settled(&mut board, false).len(), 2);
        // One is not connected any more.
        board.told((work, Vec::new()));
        assert_eq!(settled(&mut board, false), ["close cellular:1"]);
        assert_eq!(board.shown.keys().collect::<Vec<_>>(), [&(personal, "cellular:1".to_owned())]);
    }

    #[test]
    fn a_notification_names_its_phone_and_call() {
        let (phone, _) = phones();
        let key = (phone, "app:0|com.whatsapp|23|a/b|10234".to_owned());
        assert_eq!(key_of(&note_key(&key)), Some(key));
        assert_eq!(key_of("files/1"), None);
        assert_eq!(key_of("call/nobody/1"), None);
    }

    #[test]
    fn says_who_calls_and_offers_what_the_phone_can_do() {
        let mut caller = listed(&[call("cellular:1", "ringing", "")]).remove(0);
        caller.number = Some("+39 000 000".into());
        assert_eq!((caller.who(), caller.says().as_str()), ("+39 000 000", "Incoming call"));
        let labels = |caller: &Caller, here| caller.buttons(here).iter().map(|button| button.label).collect::<Vec<_>>();
        assert_eq!(labels(&caller, true), ["Answer", "Decline"]);
        assert_eq!(labels(&caller, false), ["Answer on your phone", "Decline"]);
        caller = Caller { source: "app".into(), app_label: "WhatsApp".into(), video: true, can: Can { answer: false, decline: true }, ..caller };
        assert_eq!(caller.says(), "Incoming WhatsApp video call");
        assert_eq!(labels(&caller, true), ["Decline"]);
    }
}
