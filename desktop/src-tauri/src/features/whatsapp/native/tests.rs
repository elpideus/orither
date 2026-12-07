//! The client against the helper's stand-in: nothing reaches WhatsApp.

use std::sync::atomic::{AtomicBool, Ordering};

use super::{helper::StandIn, *};

const CHARLES: &str = "15550002@s.whatsapp.net";
const MARY: &str = "15550003@s.whatsapp.net";
const GROUP: &str = "120363000000000001@g.us";

#[derive(Default)]
struct Seen {
    told: Mutex<Vec<(String, Value)>>,
    notes: Mutex<Vec<(String, String, String)>>,
    unnoted: Mutex<Vec<String>>,
    went_native: AtomicBool,
}

impl Outside for Seen {
    fn tell(&self, method: &str, body: Value) {
        self.told.lock().unwrap().push((method.to_owned(), body));
    }

    fn notify(&self, note: Note) {
        self.notes.lock().unwrap().push((note.chat, note.title, note.text));
    }

    fn unnotify(&self, chat: &str) {
        self.unnoted.lock().unwrap().push(chat.to_owned());
    }

    fn went_native(&self) {
        self.went_native.store(true, Ordering::Relaxed);
    }
}

struct World {
    client: Arc<Client>,
    seen: Arc<Seen>,
    stand_in: Arc<StandIn>,
    folder: PathBuf,
}

impl World {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("orither-wa-client-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        Self::at(folder)
    }

    fn at(folder: PathBuf) -> Self {
        let (seen, stand_in) = (Arc::new(Seen::default()), Arc::new(StandIn::default()));
        let client = Client::new(
            folder.join("data"),
            folder.join("cache"),
            folder.join("settings.json"),
            Way::StandIn(stand_in.clone()),
            seen.clone(),
        );
        Self { client, seen, stand_in, folder }
    }

    fn asked(&self, what: &str) -> Vec<Value> {
        self.stand_in.asked.lock().unwrap().iter().filter(|order| order["do"] == what).cloned().collect()
    }

    fn chat(&self, id: &str) -> Value {
        let list = self.client.list();
        list["chats"].as_array().unwrap().iter().find(|chat| chat["id"] == id).cloned().unwrap_or(Value::Null)
    }

    async fn linked(&self) {
        until(|| {
            self.client.linked()
                && self.client.lock().state == State::Online
                && self.chat(CHARLES)["last"]["id"] == "m2"
        })
        .await;
    }
}

impl Drop for World {
    fn drop(&mut self) {
        self.client.stop_helper();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

async fn until(done: impl Fn() -> bool) {
    for _ in 0..250 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("waited in vain");
}

#[tokio::test]
async fn it_links_only_after_the_tick_then_shows_the_chats_as_whatsapp_keeps_them() {
    let w = World::new("link");
    assert!(w.client.choose(true, false).is_err());
    assert!(!w.client.native());
    w.client.choose(true, true).unwrap();
    assert!(w.seen.went_native.load(Ordering::Relaxed), "WhatsApp Web stops");
    w.linked().await;
    // Linking showed a QR code first.
    let told = w.seen.told.lock().unwrap().clone();
    assert!(told.iter().any(|(method, body)| method == "client" && body["step"]["kind"] == "qr"));
    assert_eq!(w.client.status()["me"]["name"], "Ada");

    let list = w.client.list();
    let chats = list["chats"].as_array().unwrap();
    // Pinned first.
    assert_eq!(chats[0]["id"], CHARLES);
    // The address book's name, not the one Charles gave himself.
    assert_eq!(chats[0]["title"], "Charles");
    assert_eq!(chats[0]["unread"], 1);
    assert_eq!(chats[0]["last"]["kind"], "voice");
    // Named by the address book under its other id, with WhatsApp's own count.
    let mary = w.chat(MARY);
    assert_eq!((mary["title"].as_str(), mary["unread"].as_u64()), (Some("Mary"), Some(2)));
    assert_eq!(w.chat(GROUP)["title"], "Heron Watch");
    assert_eq!(w.chat("15550004@s.whatsapp.net")["muted"], true);
    assert_eq!(w.chat("15550005@s.whatsapp.net")["archived"], true);

    // A conversation: who wrote in a group, what a message carries, reactions, replies.
    let group = w.client.messages(GROUP, None);
    let group = group.as_array().unwrap();
    assert_eq!(group[0]["from"], "Mary");
    assert_eq!(group[1]["media"]["kind"], "image");
    assert_eq!(group[1]["reactions"], json!([{ "emoji": "😍", "mine": false }]));
    let charles = w.client.messages(CHARLES, None);
    let voice = charles.as_array().unwrap().last().unwrap().clone();
    assert_eq!(voice["quote"]["text"], "Tea at four?");
    assert_eq!(voice["quote"]["from"], "Charles");

    // Only the voice message is new since linking, and it was told of.
    let notes = w.seen.notes.lock().unwrap().clone();
    assert_eq!(notes, vec![(CHARLES.to_owned(), "Charles".to_owned(), "Voice message".to_owned())]);
}

#[tokio::test]
async fn sending_answers_and_reading_tells_the_people_who_wrote() {
    let w = World::new("send");
    w.client.choose(true, true).unwrap();
    w.linked().await;

    w.client.send(CHARLES, "See you at four.\n", Some("m1"), None).await.unwrap();
    let sent = w.asked("send");
    assert_eq!(sent[0]["text"], "See you at four.");
    assert_eq!(sent[0]["quote"]["id"], "m1");
    // What the helper needs to quote it: the message as it came.
    assert_eq!(sent[0]["quote"]["raw"], "cmF3");
    assert_eq!(w.chat(CHARLES)["last"]["text"], "See you at four.");
    assert_eq!(w.chat(CHARLES)["last"]["state"], "sent");

    // Read: a receipt for the voice message, the chat read on the phone, and the notification gone.
    w.client.read(CHARLES).await.unwrap();
    let read = w.asked("read");
    assert_eq!(read[0]["messages"], json!([{ "id": "m2", "from_id": CHARLES }]));
    assert_eq!(w.chat(CHARLES)["unread"], 0);
    assert!(w.seen.unnoted.lock().unwrap().contains(&CHARLES.to_owned()));
    // Charles's phone says he read the answer.
    until(|| w.chat(CHARLES)["last"]["state"] == "read").await;
    // Nothing unread: nothing to tell.
    w.client.read(CHARLES).await.unwrap();
    assert_eq!(w.asked("read").len(), 1);

    // With read receipts off, the chat is read on the phone, and nobody is told.
    w.client.options(Some(false), None);
    w.client.read(GROUP).await.unwrap();
    assert_eq!(w.asked("read").len(), 1);
    assert_eq!(
        w.asked("chat_set")[0],
        json!({ "do": "chat_set", "chat": GROUP, "marked": false, "n": w.asked("chat_set")[0]["n"] })
    );
    // And the settings stay.
    assert!(!World::at(w.folder.clone()).client.lock().settings.receipts);
}

#[tokio::test]
async fn a_file_is_fetched_once_and_a_file_sent_goes_with_its_kind() {
    let w = World::new("files");
    w.client.choose(true, true).unwrap();
    w.linked().await;
    let (path, mime) = w.client.file(GROUP, "g2").await.unwrap();
    assert_eq!(mime.as_deref(), Some("image/jpeg"));
    assert_eq!(fs::read(&path).unwrap(), b"OggS stand-in");
    w.client.file(GROUP, "g2").await.unwrap();
    assert_eq!(w.asked("download").len(), 1);
    assert_eq!(w.client.file_name(GROUP, "g2").unwrap(), "WhatsApp image g2.jpg");

    let photo = w.folder.join("heron.jpg");
    fs::write(&photo, b"not really a photo").unwrap();
    w.client.send(GROUP, "The nest", None, Some(&photo)).await.unwrap();
    let file = &w.asked("send")[0]["file"];
    assert_eq!(
        (file["kind"].as_str(), file["mime"].as_str(), file["name"].as_str()),
        (Some("image"), Some("image/jpeg"), Some("heron.jpg"))
    );
    // Shown from here, never fetched back.
    let id = w.chat(GROUP)["last"]["id"].as_str().unwrap().to_owned();
    let (kept, _) = w.client.file(GROUP, &id).await.unwrap();
    assert_eq!(fs::read(kept).unwrap(), b"not really a photo");
    assert_eq!(w.asked("download").len(), 1);
}

#[tokio::test]
async fn the_chat_in_front_is_not_notified_nor_a_muted_one() {
    let w = World::new("quiet");
    w.client.choose(true, true).unwrap();
    w.linked().await;
    let arrives = |chat: &str, id: &str| json!({ "event": "message", "chat": chat, "kind": "direct", "id": id, "from_id": chat, "from_name": "", "mine": false, "text": "Still there?", "at": now() });
    w.client.viewing(Some(MARY.to_owned()));
    w.client.heard(arrives(MARY, "x1"));
    w.client.heard(arrives("15550004@s.whatsapp.net", "x2"));
    assert_eq!(w.seen.notes.lock().unwrap().len(), 1, "only the voice message at linking");
    w.client.viewing(None);
    w.client.heard(arrives(MARY, "x3"));
    assert_eq!(
        w.seen.notes.lock().unwrap().last().unwrap(),
        &(MARY.to_owned(), "Mary".to_owned(), "Still there?".to_owned())
    );
    // A notification from the phone about Mary finds her chat, by id or by name.
    assert_eq!(w.client.find(Some("999@lid"), "", |a, b| a == b).as_deref(), Some(MARY));
    assert_eq!(w.client.find(None, "Mary", |a, b| a == b).as_deref(), Some(MARY));
}

#[tokio::test]
async fn what_was_kept_is_there_after_a_restart_and_it_connects_by_itself() {
    let w = World::new("restart");
    w.client.choose(true, true).unwrap();
    w.linked().await;
    w.client.stopping();
    let again = World::at(w.folder.clone());
    assert!(again.client.active());
    assert_eq!(again.chat(MARY)["title"], "Mary");
    assert_eq!(again.client.messages(CHARLES, None).as_array().unwrap().len(), 3);
    again.client.start();
    again.linked().await;
    // History again from the phone counts nothing twice.
    assert_eq!(again.chat(CHARLES)["unread"], 1);
    assert_eq!(again.client.messages(CHARLES, None).as_array().unwrap().len(), 3);
    again.client.stop_helper();
    std::mem::forget(again);
}

#[tokio::test]
async fn whatsapp_web_again_keeps_the_link_and_unlinking_removes_orither_from_the_phone() {
    let w = World::new("unlink");
    w.client.choose(true, true).unwrap();
    w.linked().await;
    w.client.choose(false, false).unwrap();
    assert_eq!((w.client.native(), w.client.lock().state), (false, State::Off));
    assert!(w.client.linked());
    // Back again, no tick needed this time, and it connects.
    w.client.choose(true, false).unwrap();
    until(|| w.client.lock().state == State::Online).await;

    let unlinked = w.client.unlink().await.unwrap();
    assert_eq!(unlinked["confirmed"], true);
    assert!(w.stand_in.signed_out.load(Ordering::Relaxed));
    assert!(!w.client.linked() && !w.client.native());
    assert!(w.client.list()["chats"].as_array().unwrap().is_empty());
    assert!(!w.folder.join("data").exists());
}

#[tokio::test]
async fn unlinked_on_the_phone_it_forgets_the_account_and_says_why() {
    let w = World::new("gone");
    w.client.choose(true, true).unwrap();
    w.linked().await;
    w.client.heard(json!({ "event": "gone", "why": "WhatsApp unlinked Orither (on the phone, under Linked devices, or for a reason of its own). Link it again." }));
    let status = w.client.status();
    assert_eq!(status["linked"], false);
    assert_eq!(status["state"], "off");
    assert!(status["error"].as_str().unwrap().starts_with("WhatsApp unlinked Orither"));
    // Still chosen, to link again.
    assert!(w.client.native());
    until(|| !w.folder.join("data").exists()).await;
}

#[tokio::test]
async fn linking_by_a_code_typed_on_the_phone_shows_the_code() {
    let w = World::new("code");
    w.client.save_settings(|s| {
        s.mode = Mode::Native;
        s.understood = true;
    });
    assert!(w.client.link(Some("12")).is_err());
    w.client.link(Some("+1 555 0001")).unwrap();
    until(|| {
        w.seen
            .told
            .lock()
            .unwrap()
            .iter()
            .any(|(_, body)| body["step"] == json!({ "kind": "pair_code", "code": "HERO-N123" }))
    })
    .await;
    w.linked().await;
    assert!(w.client.link(None).is_err(), "linked already");
}

#[test]
fn files_go_as_what_they_are() {
    assert_eq!(kind_of(Path::new("a/Heron.JPG")), ("image", "image/jpeg"));
    assert_eq!(kind_of(Path::new("plan.pdf")), ("document", "application/pdf"));
    assert_eq!(kind_of(Path::new("clip.mp4")).0, "video");
    assert_eq!(kind_of(Path::new("notes")), ("document", "application/octet-stream"));
    assert_eq!(extension_of("audio/ogg; codecs=opus"), "ogg");
}
