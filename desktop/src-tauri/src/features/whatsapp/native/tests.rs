//! The client against the helper's stand-in: nothing reaches WhatsApp.

use std::{
    collections::{BTreeMap, HashSet},
    sync::atomic::{AtomicBool, Ordering},
};

use sha2::{Digest, Sha256};

use super::{
    stand_in::{ADA, BIKES, LANDLORD, CHARLES, GROUP, MARY, StandIn, painted},
    *,
};

#[derive(Default)]
struct Seen {
    told: Mutex<Vec<(String, Value)>>,
    notes: Mutex<Vec<(Option<String>, String, String)>>,
    unnoted: Mutex<Vec<String>>,
    went_native: AtomicBool,
    /// What the connected phones answer when asked for a file, with the file they give, and what they were asked for.
    phones: Mutex<Option<(OnPhones, Vec<u8>)>>,
    looked: Mutex<Vec<(String, u64, String)>>,
}

#[async_trait]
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

    async fn search_phones(&self, lost: &Lost, to: &Path) -> OnPhones {
        self.looked.lock().unwrap().push((lost.kind.clone(), lost.size, lost.sha256.clone()));
        let Some((found, file)) = self.phones.lock().unwrap().clone() else { return OnPhones::NoPhone };
        if found == OnPhones::Found {
            fs::write(to, file).unwrap();
        }
        found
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
        let stand_in = Arc::new(StandIn::default());
        Self::with(folder, Way::StandIn(stand_in.clone()), stand_in)
    }

    fn with(folder: PathBuf, way: Way, stand_in: Arc<StandIn>) -> Self {
        let seen = Arc::new(Seen::default());
        let (data, cache) = (folder.join("data"), folder.join("cache"));
        let client = Client::new(data, cache, folder.join("settings.json"), way, seen.clone());
        Self { client, seen, stand_in, folder }
    }

    /// Linked, with the history here and the voice message that came after it told of.
    async fn linked(name: &str) -> Self {
        let w = Self::new(name);
        w.client.choose(true, true).unwrap();
        until(|| w.client.is_online() && !w.notes().is_empty()).await;
        w
    }

    fn asked(&self, what: &str) -> Vec<Value> {
        self.stand_in.asked.lock().unwrap().iter().filter(|order| order["do"] == what).cloned().collect()
    }

    fn chat(&self, id: &str) -> Value {
        let list = self.client.list();
        let found = list["chats"].as_array().unwrap().iter().find(|chat| chat["ids"].as_array().unwrap().contains(&json!(id)));
        found.cloned().unwrap_or(Value::Null)
    }

    fn lines(&self, chat: &str) -> Vec<Value> {
        self.client.messages(chat, &Want::Newest)["lines"].as_array().unwrap().clone()
    }

    fn line(&self, chat: &str, id: &str) -> Value {
        self.lines(chat).into_iter().find(|line| line["id"] == id).unwrap_or(Value::Null)
    }

    /// Waits until the window was told that this many chats are unread, which is what its list shows too.
    async fn counts(&self, unread: u64) {
        let told = || {
            let told = self.seen.told.lock().unwrap();
            told.iter().rev().find(|(method, _)| method == "client").and_then(|(_, body)| body["unread"].as_u64())
        };
        for _ in 0..500 {
            if told() == Some(unread) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let list = self.client.list();
        let waits = |chat: &&Value| {
            chat["archived"] == false && chat["muted"] == false && (chat["unread"] != 0 || chat["marked"] == true)
        };
        let listed = list["chats"].as_array().unwrap().iter().filter(waits).count() as u64;
        assert_eq!((told(), listed), (Some(unread), unread));
    }

    fn notes(&self) -> Vec<(Option<String>, String, String)> {
        self.seen.notes.lock().unwrap().clone()
    }

    fn arrives(&self, chat: &str, id: &str, more: Value) {
        let kind = if chat == GROUP || chat == BIKES { "group" } else { "direct" };
        let mut message = json!({ "event": "message", "chat": chat, "kind": kind, "id": id, "from_id": MARY, "from_name": "", "mine": false, "text": id, "at": now() });
        for (key, value) in more.as_object().into_iter().flatten() {
            message[key] = value.clone();
        }
        self.client.heard(message);
    }

    fn refuse(&self, what: &str, errors: &[&str]) {
        let errors = errors.iter().map(|error| (*error).to_owned()).collect();
        self.stand_in.refuses.lock().unwrap().insert(what.to_owned(), errors);
    }

    /// Once everything that came is told of, or was found to be nothing to tell of.
    async fn gathered(&self) {
        until(|| self.client.announcer().is_quiet()).await;
    }

    /// The notifications as they show: a chat's next takes the place of the one before.
    fn shown(&self) -> BTreeMap<Option<String>, (String, String)> {
        self.notes().into_iter().map(|(chat, title, text)| (chat, (title, text))).collect()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        self.client.stop_helper();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

async fn until(done: impl Fn() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("waited in vain");
}

/// A new person has the client's page, and nothing runs or reaches WhatsApp until they tick.
#[tokio::test]
async fn for_a_new_person_nothing_runs_until_they_tick() {
    let w = World::new("new");
    w.client.start();
    let status = w.client.status();
    assert_eq!((&status["mode"], &status["understood"], &status["state"]), (&json!("native"), &json!(false), &json!("off")));
    assert!(w.client.native() && !w.client.active());
    // Neither choosing the client, nor asking it to link or to connect, starts the helper without the tick.
    w.client.choose(true, false).unwrap();
    assert!(w.client.link(None).is_err());
    assert!(w.client.link(Some("+1 555 0009")).is_err());
    w.client.connect();
    assert!(w.client.lock().orders.is_none());
    assert_eq!((w.client.status()["state"].clone(), w.asked("send")), (json!("off"), vec![]));
    assert!(!w.folder.join("data").exists());
}

#[tokio::test]
async fn whatsapp_web_chosen_by_hand_is_kept_and_left_again_by_hand() {
    let w = World::new("web");
    let kept = || serde_json::from_slice::<Value>(&fs::read(w.folder.join("settings.json")).unwrap()).unwrap();
    w.client.choose(false, false).unwrap();
    assert_eq!(kept()["mode"], "web");
    assert_eq!(World::at(w.folder.join("elsewhere")).client.status()["mode"], "native");
    // It stays chosen at the next start.
    let again = Client::new(w.folder.join("data"), w.folder.join("cache"), w.folder.join("settings.json"), Way::StandIn(w.stand_in.clone()), w.seen.clone());
    again.start();
    assert!(!again.native() && again.lock().orders.is_none());
    // And back: the client's first page again, which still asks first.
    again.choose(true, false).unwrap();
    assert_eq!((kept()["mode"].clone(), again.status()["understood"].clone()), (json!("native"), json!(false)));
    assert!(w.seen.went_native.load(Ordering::Relaxed) && again.lock().orders.is_none());
}

#[tokio::test]
async fn it_links_only_after_the_tick_then_shows_the_chats_as_whatsapp_keeps_them() {
    let w = World::new("link");
    w.client.choose(true, true).unwrap();
    assert!(w.seen.went_native.load(Ordering::Relaxed), "WhatsApp Web stops");
    until(|| !w.notes().is_empty()).await;
    // Linking showed a QR code first.
    let told = w.seen.told.lock().unwrap().clone();
    assert!(told.iter().any(|(method, body)| method == "client" && body["step"]["kind"] == "qr"));
    assert_eq!(w.client.status()["me"]["name"], "Ada");

    let list = w.client.list();
    let chats = list["chats"].as_array().unwrap();
    // Pinned first, and one chat with Charles, though WhatsApp named him by two ids.
    assert_eq!((&chats[0]["id"], &chats[0]["title"], &chats[0]["unread"]), (&json!(CHARLES), &json!("Charles"), &json!(1)));
    assert_eq!(chats.len(), 5);
    assert_eq!(chats[0]["last"]["kind"], "voice");
    // Named by the address book, with WhatsApp's own count.
    let mary = w.chat(MARY);
    assert_eq!((mary["title"].as_str(), mary["unread"].as_u64()), (Some("Mary"), Some(2)));
    assert_eq!((w.chat(GROUP)["title"].as_str(), w.chat(BIKES)["muted"].as_bool()), (Some("Heron Watch"), Some(true)));
    // The badge counts Charles, Mary and the group; not the muted club, nor the archived landlord.
    assert_eq!(w.client.status()["unread"], 3);

    // A conversation: who wrote in a group, what a message carries, reactions, replies, votes.
    assert_eq!(w.line(GROUP, "g1")["from"], "Mary");
    assert_eq!(w.line(GROUP, "g2")["reactions"], json!([{ "emoji": "😍", "mine": false, "from": "Mary" }]));
    assert_eq!(w.line(GROUP, "p1")["votes"][0]["from"], "Mary");
    assert_eq!(w.line(GROUP, "n1")["mentions"][0]["name"], "You");
    assert_eq!(w.line(GROUP, "w1")["waiting"], true);
    let quote = w.line(CHARLES, "m2")["quote"].clone();
    assert_eq!((&quote["text"], &quote["from"]), (&json!("Tea at four?"), &json!("Charles")));
    // An album's pictures all come, each saying which album, the first in its better copy.
    let album: Vec<Value> = w.lines(GROUP).into_iter().filter(|line| line["album"] == "ALBUM1").collect();
    assert_eq!((album.len(), &album[0]["media"]["width"]), (6, &json!(4000)));

    // Only the voice message is new since linking, and it was told of.
    assert_eq!(w.notes(), vec![(Some(CHARLES.to_owned()), "Charles".to_owned(), "Voice message".to_owned())]);
    // The group's details: people by their names, the person first.
    let about = w.client.about(GROUP);
    let people: Vec<&str> = about["people"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(people, ["You", "Charles", "Mary"]);
}

#[tokio::test]
async fn nothing_old_is_told_of_after_a_start_and_what_the_phone_read_is_read() {
    let w = World::linked("restart").await;
    w.client.read(CHARLES).await;
    w.client.stopping();
    let again = World::at(w.folder.clone());
    assert!(again.client.active());
    assert_eq!(again.chat(MARY)["title"], "Mary");
    again.client.start();
    // Twenty-nine messages waited.
    until(|| !again.line(BIKES, "boff").is_null() && again.chat(CHARLES)["unread"] == 0).await;
    again.gathered().await;
    assert_eq!(again.notes(), []);
    // Charles's twenty were read on the phone, by his other id; the group's eight were not.
    assert_eq!(again.line(CHARLES, "off19")["text"], "Heron number 19");
    assert_eq!((&again.chat(CHARLES)["unread"], &again.chat(GROUP)["unread"]), (&json!(0), &json!(9)));
    // What comes now is news.
    again.arrives(MARY, "Still there?", json!({}));
    until(|| again.notes().len() == 1).await;
    again.client.stop_helper();
    std::mem::forget(again);
}

#[tokio::test]
async fn after_a_lost_connection_one_notification_says_what_came() {
    let w = World::linked("reconnect").await;
    // Long since Orither started, so that what waited is news.
    w.client.heard(json!({ "event": "connecting" }));
    assert_eq!(w.client.status()["state"], "connecting");
    w.client.announcer().started_long_ago();
    for n in 0..12 {
        w.arrives(if n % 2 == 0 { MARY } else { GROUP }, &format!("away {n}"), json!({ "offline": true }));
    }
    w.arrives(BIKES, "muted", json!({ "offline": true }));
    w.client.heard(json!({ "event": "caught_up" }));
    assert_eq!(w.notes().len(), 2);
    assert_eq!(w.notes()[1], (None, "WhatsApp".into(), "12 new messages in 2 chats".into()));
}

#[tokio::test]
async fn messages_that_come_together_are_one_notification_for_each_chat() {
    let w = World::linked("burst").await;
    for n in 0..30 {
        w.arrives(MARY, &format!("line {n}"), json!({}));
    }
    w.arrives(GROUP, "seen", json!({}));
    w.gathered().await;
    let shown = w.shown();
    assert_eq!(shown.len(), 3, "{shown:?}");
    assert_eq!(shown[&Some(GROUP.to_owned())], ("Heron Watch".into(), "Mary: seen".into()));
    let (title, text) = &shown[&Some(MARY.to_owned())];
    assert_eq!((title.as_str(), text.lines().last()), ("Mary (30 messages)", Some("line 29")));
}

#[tokio::test]
async fn messages_that_come_after_a_notification_are_told_of_with_those_before() {
    let w = World::linked("trickle").await;
    let mary = || w.shown().remove(&Some(MARY.to_owned())).unwrap_or_default();
    w.arrives(MARY, "one", json!({}));
    w.gathered().await;
    assert_eq!(mary(), ("Mary".into(), "one".into()));
    w.arrives(MARY, "two", json!({}));
    w.arrives(MARY, "three", json!({}));
    w.gathered().await;
    assert_eq!(mary(), ("Mary (3 messages)".into(), "one\ntwo\nthree".into()));
    // What was read meanwhile is not told of again.
    w.client.read(MARY).await;
    w.arrives(MARY, "four", json!({}));
    w.gathered().await;
    assert_eq!(mary(), ("Mary".into(), "four".into()));
}

#[tokio::test]
async fn messages_that_do_not_stop_are_told_of_all_the_same() {
    let w = World::linked("no-end").await;
    let before = w.notes().len();
    let start = std::time::Instant::now();
    let mut n = 0;
    while w.notes().len() == before {
        assert!(start.elapsed() < Duration::from_secs(9), "nobody was told");
        w.arrives(MARY, &format!("line {n}"), json!({}));
        n += 1;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    w.gathered().await;
    assert_eq!(w.shown()[&Some(MARY.to_owned())].0, format!("Mary ({n} messages)"));
}

#[tokio::test]
async fn read_on_the_phone_before_it_was_told_of_it_is_not_told_of() {
    let w = World::linked("read-in-time").await;
    w.arrives(MARY, "hello", json!({}));
    w.client.heard(json!({ "event": "read_elsewhere", "chat": "999@lid", "ids": ["hello"], "at": now() }));
    w.gathered().await;
    assert_eq!((w.notes().len(), &w.chat(MARY)["unread"]), (1, &json!(0)));
    assert!(w.seen.unnoted.lock().unwrap().contains(&MARY.to_owned()));
}

#[tokio::test]
async fn the_chat_in_front_is_not_notified_nor_a_muted_one_unless_it_speaks_to_the_person() {
    let w = World::linked("quiet").await;
    w.client.viewing(true, Some(MARY.to_owned()));
    w.arrives(MARY, "x1", json!({}));
    w.arrives(BIKES, "x2", json!({}));
    w.gathered().await;
    assert_eq!(w.notes().len(), 1, "only the voice message at linking");
    w.client.viewing(true, None);
    w.arrives(MARY, "Still there?", json!({}));
    w.arrives(BIKES, "@777 lights?", json!({ "mentions": ["777@lid"] }));
    w.gathered().await;
    let told: HashSet<String> = w.notes().into_iter().skip(1).map(|(_, title, _)| title).collect();
    assert_eq!(told, HashSet::from(["Mary".to_owned(), "Bike club".to_owned()]));
    // A notification from the phone about Mary finds her chat, by id or by name.
    assert_eq!(w.client.find(Some("999@lid"), "", |a, b| a == b).as_deref(), Some(MARY));
    assert_eq!(w.client.find(None, "Mary", |a, b| a == b).as_deref(), Some(MARY));
}

#[tokio::test]
async fn sending_shows_at_once_and_reading_tells_the_people_who_wrote() {
    let w = World::linked("send").await;
    let sent = w.client.send(CHARLES, &json!({ "text": "See you at four.\n", "quote": "m1" })).await.unwrap();
    let id = sent["ids"][0].as_str().unwrap().to_owned();
    assert_eq!(w.line(CHARLES, &id)["text"], "See you at four.");
    until(|| w.line(CHARLES, &id)["state"] == "delivered").await;
    let order = &w.asked("send")[0];
    assert_eq!((&order["id"], &order["text"]), (&json!(id), &json!("See you at four.")));
    // What the helper needs to quote it: the message as it came.
    assert_eq!((&order["quote"]["id"], &order["quote"]["raw"]), (&json!("m1"), &json!("raw-m1")));

    // Read: a receipt for the voice message, and the notification gone.
    w.client.read(CHARLES).await;
    let read = &w.asked("read")[0];
    assert_eq!((&read["messages"], &read["tell"]), (&json!([{ "id": "m2", "from_id": "222@lid" }]), &json!(true)));
    assert_eq!(w.chat(CHARLES)["unread"], 0);
    assert!(w.seen.unnoted.lock().unwrap().contains(&CHARLES.to_owned()));
    // Charles's phone says he read the answer.
    until(|| w.chat(CHARLES)["last"]["state"] == "read").await;
    // Nothing unread: nothing to tell.
    w.client.read(CHARLES).await;
    assert_eq!(w.asked("read").len(), 1);

    // With read receipts off, only the person's own devices are told.
    w.client.options(Some(false), None);
    w.client.read(GROUP).await;
    assert_eq!(w.asked("read")[1]["tell"], false);
    // And the settings stay.
    assert!(!World::at(w.folder.clone()).client.lock().settings.receipts);
}

#[tokio::test]
async fn without_a_connection_messages_wait_and_go_once_in_their_order() {
    let w = World::linked("wait").await;
    w.client.heard(json!({ "event": "connecting" }));
    for text in ["one", "two"] {
        w.client.send(CHARLES, &json!({ "text": text })).await.unwrap();
    }
    w.client.read(MARY).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(w.chat(CHARLES)["last"]["state"], "sending");
    assert!(w.asked("send").is_empty() && w.asked("read").is_empty());
    // The connection is back, and goes once more as the first is being sent.
    w.refuse("send", &["offline: no socket"]);
    w.client.heard(json!({ "event": "linked", "id": ADA, "name": "Ada", "phone": "+15550009" }));
    until(|| w.asked("send").len() == 3).await;
    let sent = w.asked("send");
    let texts: Vec<&str> = sent.iter().map(|order| order["text"].as_str().unwrap()).collect();
    assert_eq!(texts, ["one", "one", "two"]);
    assert_eq!(sent[0]["id"], sent[1]["id"], "the same message, not a second one");
    // What was read meanwhile is told of too.
    until(|| w.asked("read").len() == 1).await;
}

/// The ids of a send.
fn ids(sent: &Value) -> Vec<String> {
    sent["ids"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_owned()).collect()
}

fn online_again(w: &World) {
    w.client.heard(json!({ "event": "linked", "id": ADA, "name": "Ada", "phone": "+15550009" }));
}

/// Three pictures and a voice message, chosen to send.
fn chosen(w: &World) -> Value {
    let photo = w.folder.join("heron.jpg");
    fs::write(&photo, b"not really a photo").unwrap();
    let mut files = w.client.files().attach_paths(&[photo.clone(), photo.clone(), photo]).unwrap();
    files.push(w.client.files().attach_voice(record::encode(&[0; 4_800]).unwrap()).unwrap());
    json!({ "files": files })
}

#[tokio::test]
async fn what_is_deleted_while_it_waits_never_goes() {
    let w = World::linked("taken-back").await;
    w.client.heard(json!({ "event": "connecting" }));
    let mut words = Vec::new();
    for text in ["one", "two", "three"] {
        words.extend(ids(&w.client.send(CHARLES, &json!({ "text": text })).await.unwrap()));
    }
    let files = ids(&w.client.send(CHARLES, &chosen(&w)).await.unwrap());
    let album = ids(&w.client.send(MARY, &chosen(&w)).await.unwrap());
    // The first of each is next to go, and the others are behind it.
    for id in [&words[0], &words[2], &files[0], &files[3]] {
        w.client.delete(CHARLES, id, false).await.unwrap();
    }
    for id in &album {
        w.client.delete(MARY, id, false).await.unwrap();
    }
    online_again(&w);
    until(|| w.line(CHARLES, &files[2])["state"] == "delivered").await;
    let went = w.stand_in.went.lock().unwrap().iter().cloned().collect::<HashSet<_>>();
    assert_eq!(went, HashSet::from([words[1].clone(), files[1].clone(), files[2].clone()]));
    // The album says how many pictures come, and one without any is none.
    let albums = w.asked("album");
    assert_eq!(albums.iter().map(|album| &album["images"]).collect::<Vec<_>>(), [&json!(2)]);
}

#[tokio::test]
async fn what_is_deleted_does_not_go_after_the_helper_or_orither_starts_again() {
    let stand_in = Arc::new(StandIn { upload: Duration::from_millis(300), ..StandIn::default() });
    let folder = std::env::temp_dir().join(format!("orither-wa-client-restarts-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let w = World::with(folder, Way::StandIn(stand_in.clone()), stand_in);
    w.client.choose(true, true).unwrap();
    until(|| w.client.is_online()).await;
    let files = ids(&w.client.send(CHARLES, &chosen(&w)).await.unwrap());
    // The helper ends in the middle of an upload, and is asked for it anew when it runs again.
    until(|| w.asked("send").len() == 1).await;
    w.client.stop_helper();
    w.client.delete(CHARLES, &files[0], false).await.unwrap();
    w.client.run_helper(None);
    until(|| w.line(CHARLES, &files[1])["state"] == "delivered").await;
    assert!(!w.stand_in.went.lock().unwrap().contains(&files[0]));

    // Orither ends with one that waits, and one that was deleted as it waited.
    w.client.heard(json!({ "event": "connecting" }));
    let waits = ids(&w.client.send(MARY, &json!({ "text": "waits" })).await.unwrap()).remove(0);
    let deleted = ids(&w.client.send(MARY, &json!({ "text": "deleted" })).await.unwrap()).remove(0);
    w.client.delete(MARY, &deleted, false).await.unwrap();
    w.client.stopping();
    let again = World::at(w.folder.clone());
    again.client.start();
    until(|| again.client.is_online()).await;
    assert_eq!(again.line(MARY, &waits)["state"], "failed");
    assert!(again.line(MARY, &deleted).is_null());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(again.asked("send").is_empty());
}

#[tokio::test]
async fn a_file_deleted_while_it_uploads_does_not_go_and_one_that_went_is_taken_from_everybody() {
    let stand_in = Arc::new(StandIn { upload: Duration::from_millis(300), ..StandIn::default() });
    let folder = std::env::temp_dir().join(format!("orither-wa-client-uploads-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let w = World::with(folder, Way::StandIn(stand_in.clone()), stand_in);
    w.client.choose(true, true).unwrap();
    until(|| w.client.is_online()).await;
    let files = ids(&w.client.send(CHARLES, &chosen(&w)).await.unwrap());
    let uploads = |id: &str| w.asked("send").iter().any(|order| order["id"] == id);
    until(|| uploads(&files[0])).await;
    w.client.delete(CHARLES, &files[0], false).await.unwrap();
    // It is too late for this one: it goes in the same moment.
    until(|| uploads(&files[1])).await;
    w.refuse("take_back", &["too late"]);
    w.client.delete(CHARLES, &files[1], false).await.unwrap();
    until(|| w.line(CHARLES, &files[3])["state"] == "delivered").await;
    assert_eq!(*w.stand_in.went.lock().unwrap(), files[1..]);
    until(|| !w.asked("delete").is_empty()).await;
    let taken = w.asked("delete");
    assert_eq!((taken.len(), &taken[0]["id"], &taken[0]["mine"], &taken[0]["for_me"]), (1, &json!(files[1]), &json!(true), &Value::Null));
    assert!(w.line(CHARLES, &files[0]).is_null() && w.line(CHARLES, &files[1]).is_null());
}

#[tokio::test]
async fn a_message_whatsapp_refuses_says_why_and_can_be_sent_again() {
    let w = World::linked("refused").await;
    w.refuse("send", &["not on WhatsApp"]);
    let sent = w.client.send(CHARLES, &json!({ "text": "Hello?" })).await.unwrap();
    let id = sent["ids"][0].as_str().unwrap().to_owned();
    until(|| w.line(CHARLES, &id)["state"] == "failed").await;
    assert_eq!(w.line(CHARLES, &id)["error"], "WhatsApp did not do it: not on WhatsApp");
    w.client.again(CHARLES, &id).unwrap();
    until(|| w.line(CHARLES, &id)["state"] == "delivered").await;
    assert_eq!(w.asked("send")[1]["id"], json!(id));
    assert!(w.client.again(CHARLES, &id).is_err());
}

#[tokio::test]
async fn a_file_is_fetched_once_and_one_that_is_gone_says_so() {
    let w = World::linked("files").await;
    // Shown in its chat and in the viewer at once.
    let (one, two) = tokio::join!(w.client.file(GROUP, "g2"), w.client.file(GROUP, "g2"));
    let (path, mime) = one.unwrap();
    assert_eq!((path.clone(), mime.as_deref()), (two.unwrap().0, Some("image/png")));
    assert!(fs::read(&path).unwrap().starts_with(b"\x89PNG"));
    assert_eq!(w.asked("download").len(), 1);
    assert_eq!(w.client.file_name(GROUP, "g2").unwrap(), "WhatsApp image g2.png");

    let gone = w.client.file(CHARLES, "x1").await.unwrap_err().to_string();
    assert_eq!(gone, "WhatsApp no longer has it, and neither does your phone.");
    // The phone was asleep, and gives it once it is not.
    let asleep = w.client.file(MARY, "x2").await.unwrap_err().to_string();
    assert_eq!(asleep, "WhatsApp no longer has it. Connect your phone to Orither and try again to get it from there.");
    assert!(w.client.file(MARY, "x2").await.is_ok());
}

#[tokio::test]
async fn a_file_the_servers_no_longer_have_comes_from_the_phones_storage() {
    let w = World::linked("lost").await;
    let answers = |found, file: &[u8]| *w.seen.phones.lock().unwrap() = Some((found, file.to_vec()));
    let why = async || w.client.file(MARY, "x2").await.unwrap_err().to_string();
    let photo = painted("x2");
    // Another file of the same size, one that broke off, and none: WhatsApp is not asked to put it back.
    let mut another = photo.clone();
    another[60] ^= 1;
    for (found, file) in [(OnPhones::Found, &another[..]), (OnPhones::Found, &photo[..99]), (OnPhones::Nowhere, &[][..])] {
        answers(found, file);
        assert_eq!(why().await, "WhatsApp no longer has it, and neither does your phone.");
    }
    assert!(w.asked("put_back").is_empty());
    // Files is off for the phone. What is put back comes locked, and is not asked for again today.
    answers(OnPhones::NotAllowed, b"");
    w.refuse("put_back", &["locked: invalid MAC signature"]);
    for _ in 0..3 {
        assert_eq!(why().await, "WhatsApp no longer has it. Turn on Files for your phone and try again to get it from there.");
    }
    assert_eq!(w.asked("put_back").len(), 1);
    // Tried again once it is on.
    answers(OnPhones::Found, &photo);
    let (path, mime) = w.client.file(MARY, "x2").await.unwrap();
    assert_eq!((fs::read(path).unwrap() == photo, mime.as_deref()), (true, Some("image/png")));
    let hash = format!("{:x}", Sha256::digest(&photo));
    assert_eq!(w.seen.looked.lock().unwrap().last(), Some(&("image".to_owned(), photo.len() as u64, hash)));
}

#[tokio::test]
async fn a_file_put_back_locked_is_put_back_again_a_day_later() {
    let w = World::linked("locked").await;
    w.refuse("put_back", &["locked: invalid MAC signature"]);
    assert!(w.client.file(MARY, "x2").await.is_err() && w.client.file(MARY, "x2").await.is_err());
    assert_eq!(w.asked("put_back").len(), 1);
    let files = fs::read_dir(w.folder.join("cache/files")).unwrap().map(|file| file.unwrap().path());
    let locked = files.into_iter().find(|file| file.extension().is_some_and(|end| end == "locked")).unwrap();
    let yesterday = SystemTime::now() - Duration::from_secs(25 * 60 * 60);
    fs::File::options().write(true).open(locked).unwrap().set_modified(yesterday).unwrap();
    assert!(w.client.file(MARY, "x2").await.is_ok());
}

#[tokio::test]
async fn pictures_sent_together_are_an_album_and_show_from_here() {
    let w = World::linked("album").await;
    let photo = w.folder.join("heron.jpg");
    fs::write(&photo, b"not really a photo").unwrap();
    let plan = w.folder.join("plan.pdf");
    fs::write(&plan, b"a plan").unwrap();
    let files = w.client.files().attach_paths(&[photo.clone(), photo.clone(), plan]).unwrap();
    let mut going: Vec<Value> = files.iter().map(|file| json!({ "token": file["token"], "width": 4, "height": 3 })).collect();
    going[0]["caption"] = json!("The nest");
    let sent = w.client.send(GROUP, &json!({ "files": going })).await.unwrap();
    let ids: Vec<String> = sent["ids"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_owned()).collect();
    until(|| ids.iter().all(|id| w.line(GROUP, id)["state"] != "sending")).await;

    let album = &w.asked("album")[0];
    assert_eq!((&album["images"], &album["videos"]), (&json!(2), &json!(0)));
    let orders = w.asked("send");
    assert_eq!((&orders[0]["album"], &orders[1]["album"], &orders[2]["album"]), (&album["id"], &album["id"], &Value::Null));
    assert_eq!((&orders[0]["text"], &orders[2]["file"]["kind"]), (&json!("The nest"), &json!("document")));
    assert_eq!(w.line(GROUP, &ids[0])["media"]["width"], 4);
    // Shown from here, never fetched back.
    let (kept, _) = w.client.file(GROUP, &ids[1]).await.unwrap();
    assert_eq!(fs::read(kept).unwrap(), b"not really a photo");
    assert!(w.asked("download").is_empty());
    assert!(photo.is_file(), "the person's own file stays");
}

#[tokio::test]
async fn reactions_edits_votes_and_deletions_go_out_and_show_here() {
    let w = World::linked("changes").await;
    w.client.react(CHARLES, "m1", "👍").await.unwrap();
    assert_eq!(w.line(CHARLES, "m1")["reactions"][0]["mine"], true);
    // One WhatsApp does not take goes back to what it was.
    w.refuse("react", &["too late"]);
    assert!(w.client.react(CHARLES, "m1", "😮").await.is_err());
    assert_eq!(w.line(CHARLES, "m1")["reactions"][0]["emoji"], "👍");

    w.client.edit(CHARLES, "m0", "Back from the weir").await.unwrap();
    let edited = w.line(CHARLES, "m0");
    assert_eq!((&edited["text"], &edited["edited"]), (&json!("Back from the weir"), &json!(true)));
    assert!(w.client.edit(CHARLES, "m1", "Not mine").await.is_err());

    w.client.vote(GROUP, "p1", vec!["The weir".into()]).await.unwrap();
    // Someone else's vote is read with the poll kept here, in place of their old one.
    w.client.heard(json!({ "event": "vote", "chat": GROUP, "id": "p1", "voter": "999@lid", "mine": false, "payload": "AA==", "iv": "AA==" }));
    until(|| w.line(GROUP, "p1")["votes"][0]["mine"] == true).await;
    assert_eq!(w.line(GROUP, "p1")["votes"][1]["answers"], json!(["The weir"]));

    w.client.delete(CHARLES, "m0", true).await.unwrap();
    assert_eq!((w.line(CHARLES, "m0")["deleted"].as_bool(), &w.asked("delete")[0]["for_me"]), (Some(true), &json!(false)));
    w.client.delete(CHARLES, "m1", false).await.unwrap();
    assert!(w.line(CHARLES, "m1").is_null());

    w.client.forward(GROUP, "g2", &[MARY.to_owned()]).await.unwrap();
    assert_eq!(w.chat(MARY)["last"]["mine"], true);
    assert_eq!(w.asked("forward")[0]["raw"], "raw-g2");
}

#[tokio::test]
async fn a_chat_is_pinned_and_marked_here_as_on_the_phone_and_older_messages_come() {
    let w = World::linked("chats").await;
    w.client.set_chat(MARY, &json!({ "pinned": true, "marked": true })).await.unwrap();
    let mary = w.chat(MARY);
    assert_eq!((&mary["pinned"], &mary["marked"]), (&json!(true), &json!(true)));
    w.client.older(CHARLES).await.unwrap();
    until(|| w.seen.told.lock().unwrap().iter().any(|(method, _)| method == "older")).await;
    assert_eq!(w.lines(CHARLES)[0]["text"], "Long ago, 3");
    assert_eq!(w.chat(CHARLES)["unread"], 1, "older messages are not new");
    let found = w.client.search("HERON", None);
    assert!(found["found"].as_array().unwrap().iter().any(|line| line["id"] == "h2"));
    w.client.draft(MARY, "And the");
    assert_eq!(w.chat(MARY)["draft"], "And the");
}

#[tokio::test]
async fn whatsapp_web_again_keeps_the_link_and_unlinking_removes_orither_from_the_phone() {
    let w = World::linked("unlink").await;
    w.client.choose(false, false).unwrap();
    assert_eq!((w.client.native(), w.client.lock().state), (false, State::Off));
    assert!(w.client.linked());
    // Back again, no tick needed this time, and it connects.
    w.client.choose(true, false).unwrap();
    until(|| w.client.lock().state == State::Online).await;

    let unlinked = w.client.unlink().await.unwrap();
    assert_eq!(unlinked["confirmed"], true);
    assert!(w.stand_in.signed_out.load(Ordering::Relaxed));
    // Still the client's page, which asks again before it links anew.
    assert!(!w.client.linked() && w.client.native());
    assert_eq!(w.client.status()["understood"], false);
    assert!(w.client.link(None).is_err());
    assert!(w.client.list()["chats"].as_array().unwrap().is_empty());
    assert!(!w.folder.join("data").exists());
}

#[tokio::test]
async fn a_session_whatsapp_ended_says_why_and_starts_again_when_asked() {
    let w = World::linked("ended").await;
    w.client.heard(json!({ "event": "stopped", "why": "WhatsApp was opened with this link somewhere else." }));
    let status = w.client.status();
    assert_eq!((&status["state"], &status["linked"]), (&json!("failed"), &json!(true)));
    assert_eq!(status["error"], "WhatsApp was opened with this link somewhere else.");
    w.client.connect();
    until(|| w.client.is_online()).await;
    assert_eq!(w.client.status()["error"], Value::Null);
}

#[tokio::test]
async fn unlinked_on_the_phone_it_forgets_the_account_and_sends_nothing_from_the_next() {
    let w = World::linked("gone").await;
    w.client.heard(json!({ "event": "connecting" }));
    w.client.send(CHARLES, &json!({ "text": "Never sent" })).await.unwrap();
    w.client.heard(json!({ "event": "gone", "why": "Orither was unlinked on your phone." }));
    let status = w.client.status();
    assert_eq!((&status["linked"], &status["state"]), (&json!(false), &json!("off")));
    assert_eq!(status["error"], "Orither was unlinked on your phone.");
    // Still chosen, to link again.
    assert!(w.client.native());
    until(|| !w.folder.join("data").exists()).await;
    w.client.link(None).unwrap();
    until(|| w.client.is_online()).await;
    w.gathered().await;
    assert!(w.asked("send").is_empty());
}

#[tokio::test]
async fn linking_by_a_code_typed_on_the_phone_shows_the_code() {
    let w = World::new("code");
    w.client.save_settings(|s| {
        s.mode = Mode::Native;
        s.understood = true;
    });
    assert!(w.client.link(Some("12")).is_err());
    w.client.link(Some("+1 555 0009")).unwrap();
    let code = json!({ "kind": "pair_code", "code": "HERO-N123" });
    until(|| w.seen.told.lock().unwrap().iter().any(|(_, body)| body["step"] == code)).await;
    until(|| w.client.linked()).await;
    assert!(w.client.link(None).is_err(), "linked already");
}

#[tokio::test]
async fn a_code_that_does_not_come_is_said_and_shows_if_it_comes_after_all() {
    let stand_in = Arc::new(StandIn { silent: CODE_WITHIN * 3, linger: Duration::from_secs(60), ..StandIn::default() });
    let folder = std::env::temp_dir().join(format!("orither-wa-client-silent-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let w = World::with(folder, Way::StandIn(stand_in.clone()), stand_in);
    let error = || w.client.status()["error"].clone();
    w.client.choose(true, true).unwrap();
    assert_eq!(error(), Value::Null);
    until(|| error() == NO_ANSWER).await;
    assert_eq!(w.client.status()["state"], "linking", "it goes on trying");
    // Trying again waits as long once more.
    w.client.link(None).unwrap();
    assert_eq!(error(), Value::Null);
    until(|| error() == NO_ANSWER).await;
    until(|| w.client.status()["step"]["kind"] == "qr").await;
    assert_eq!(error(), Value::Null);
}

#[cfg(unix)]
#[tokio::test]
async fn linking_again_leaves_no_second_helper() {
    let w = World::new("alone");
    fs::create_dir_all(&w.folder).unwrap();
    let (starts, alone) = (w.folder.join("starts"), w.folder.join("alone"));
    let does = format!("mkdir '{0}' && echo alone >> '{1}' || echo crowded >> '{1}'\ncat\nrmdir '{0}'\n", alone.display(), starts.display());
    let program = script(&w.folder, &does);
    let w = World::with(w.folder.clone(), Way::Helper(Some(program)), Arc::default());
    let started = || fs::read_to_string(&starts).unwrap_or_default();
    w.client.choose(true, true).unwrap();
    until(|| started().lines().count() == 1).await;
    w.client.link(None).unwrap();
    w.client.link(None).unwrap();
    until(|| started().lines().count() == 2).await;
    w.client.link(Some("+1 555 0009")).unwrap();
    until(|| started().lines().count() == 3).await;
    assert_eq!(started(), "alone\nalone\nalone\n");
    w.client.stop_helper();
    until(|| !alone.exists()).await;
}

/// A program in place of the helper, which does this.
#[cfg(unix)]
fn script(folder: &Path, does: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let program = folder.join("helper");
    fs::write(&program, format!("#!/bin/sh\n{does}")).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    program
}

#[cfg(unix)]
#[tokio::test]
async fn a_helper_that_cannot_start_is_tried_a_few_times_then_left_to_the_person() {
    ends_at_once("no-start", "").await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_helper_that_only_names_the_account_and_ends_is_left_to_the_person_too() {
    let account = json!({ "event": "account", "id": "15550009@s.whatsapp.net", "name": "Ada", "phone": "+15550009" });
    ends_at_once("names-only", &format!("echo '{account}'\n")).await;
}

/// A linked account whose helper does this and ends, each time it is started.
#[cfg(unix)]
async fn ends_at_once(name: &str, does: &str) {
    let linked = World::linked(name).await;
    linked.client.stop_helper();
    linked.client.store().flush();
    let (folder, starts) = (linked.folder.clone(), linked.folder.join("starts"));
    let program = script(&folder, &format!("echo once >> '{}'\n{does}exit 53\n", starts.display()));
    let w = World::with(folder, Way::Helper(Some(program)), Arc::default());
    let count = || fs::read_to_string(&starts).unwrap_or_default().lines().count();

    w.client.start();
    until(|| w.client.status()["state"] == "failed").await;
    assert_eq!(count(), STARTS as usize);
    assert_eq!(w.client.status()["error"], NO_START);
    // By itself it is not tried again; by the person, once each time.
    w.gathered().await;
    assert_eq!(count(), STARTS as usize);
    w.client.connect();
    until(|| count() == STARTS as usize + 1 && w.client.status()["state"] == "failed").await;
}

/// The file that says who is linked was lost, the keys were not.
#[tokio::test]
async fn an_account_whose_chats_were_lost_is_still_linked() {
    let w = World::new("chats-lost");
    fs::create_dir_all(w.folder.join("data")).unwrap();
    fs::write(w.folder.join("data/whatsapp.db"), b"keys").unwrap();
    w.client.save_settings(|s| s.mode = Mode::Native);
    w.client.heard(json!({ "event": "account", "id": ADA, "name": "Ada", "phone": "+15550009" }));
    assert_eq!((w.client.linked(), w.client.lock().state), (true, State::Connecting));
    w.client.cancel().await;
    assert!(w.folder.join("data/whatsapp.db").is_file(), "Cancel is for linking only");
}

/// Linked, by a helper whose guard allows the chats on this list only.
async fn guarded_to(name: &str, only_to: &[&str]) -> World {
    let folder = std::env::temp_dir().join(format!("orither-wa-client-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let only_to = Some(only_to.iter().map(|chat| (*chat).to_owned()).collect());
    let stand_in = Arc::new(StandIn { only_to, ..StandIn::default() });
    let w = World::with(folder, Way::StandIn(stand_in.clone()), stand_in);
    w.client.choose(true, true).unwrap();
    until(|| w.client.is_online() && !w.notes().is_empty()).await;
    w
}

async fn guarded(name: &str) -> World {
    guarded_to(name, &[GROUP]).await
}

/// Does in a chat everything that others would see or that changes the account, and says what went through.
async fn everything_in(w: &World, chat: &str) -> Vec<String> {
    let me = if chat == GROUP { "777@lid" } else { "15550009@s.whatsapp.net" };
    let poll = json!({ "kind": "poll", "question": "When?", "answers": ["Now", "Later"], "multiple": false });
    w.arrives(chat, "theirs", json!({ "text": "Words of the heron", "raw": "raw-theirs" }));
    w.arrives(chat, "mine", json!({ "mine": true, "from_id": me, "state": "sent", "text": "Words of mine", "raw": "raw-mine" }));
    w.arrives(chat, "poll", json!({ "media": poll, "raw": "raw-poll" }));
    w.arrives(chat, "voice", json!({ "media": { "kind": "voice", "mime": "audio/ogg", "seconds": 1, "size": 9 }, "raw": "raw-voice" }));
    let (client, mut went) = (&w.client, Vec::new());
    let mut note = |what: &str, result: Result<()>| match result {
        Ok(()) => went.push(what.to_owned()),
        Err(err) => assert!(err.to_string().contains("for tries"), "{what}: {err:#}"),
    };
    let sent = client.send(chat, &json!({ "text": "Words that go" })).await.unwrap()["ids"][0].as_str().unwrap().to_owned();
    until(|| w.line(chat, &sent)["state"] != "sending").await;
    let line = w.line(chat, &sent);
    note("send", if line["state"] == "failed" { Err(anyhow::anyhow!("{}", line["error"])) } else { Ok(()) });
    note("react", client.react(chat, "theirs", "👍").await);
    note("vote", client.vote(chat, "poll", vec!["Now".into()]).await);
    note("edit", client.edit(chat, "mine", "Other words").await);
    note("played", client.played(chat, "voice").await);
    for change in [json!({ "archived": true }), json!({ "muted_until": -1 }), json!({ "pinned": true }), json!({ "marked": true })] {
        note(change.as_object().unwrap().keys().next().unwrap(), client.set_chat(chat, &change).await);
    }
    note("forward", client.forward(chat, "theirs", &[chat.to_owned()]).await);
    note("delete", client.delete(chat, "mine", true).await);
    note("delete for me", client.delete(chat, "theirs", false).await);
    // What the client does without telling the person if it fails, and what it has no order for.
    client.options(Some(true), None);
    let messages = json!([{ "id": "theirs", "from_id": MARY }]);
    for order in [
        json!({ "do": "read", "chat": chat, "messages": messages, "tell": true }), json!({ "do": "typing", "chat": chat, "state": "composing" }),
        json!({ "do": "typing", "chat": chat, "state": "recording" }), json!({ "do": "watch", "id": chat }),
        json!({ "do": "present", "here": true }), json!({ "do": "present", "here": false }), json!({ "do": "album", "chat": chat, "images": 2, "videos": 0 }),
    ] {
        note(order["do"].as_str().unwrap(), client.ask(order.clone()).await.map(drop));
    }
    if chat != GROUP {
        note("call_answer", client.ask(json!({ "do": "call_answer", "chat": chat, "id": "CALL1" })).await.map(drop));
    }
    went
}

/// What the guard refuses of [`everything_in`] where the chat is not on its list.
const REFUSED: [(&str, u32); 14] = [
    ("album", 1), ("call_answer", 1), ("chat_set", 4), ("delete", 2), ("edit", 1), ("forward", 1), ("played", 1), ("present", 2), ("react", 1),
    ("read", 1), ("send", 1), ("typing", 2), ("vote", 1), ("watch", 1),
];

#[tokio::test]
async fn under_the_guard_a_chat_not_on_the_list_gets_nothing_and_each_refusal_is_a_kind_and_a_count() {
    let w = guarded("guard").await;
    for chat in [MARY, CHARLES, LANDLORD] {
        w.stand_in.refusals.lock().unwrap().clear();
        assert_eq!(everything_in(&w, chat).await, Vec::<String>::new(), "to {chat}");
        let refused = w.stand_in.refusals.lock().unwrap().clone();
        assert_eq!(refused, REFUSED.map(|(kind, count)| (kind.to_owned(), count)).into(), "to {chat}");
    }
    // Words of another chat do not go to one that is allowed, nor the other way round.
    assert!(w.client.forward(MARY, "h1", &[GROUP.to_owned()]).await.is_err() && w.client.forward(GROUP, "g1", &[MARY.to_owned()]).await.is_err());
    // Read here: nobody is told, neither now nor at the next connection.
    w.arrives(MARY, "unread", json!({}));
    w.client.read(MARY).await;
    assert!(w.client.store().untold().iter().any(|(chat, _)| chat == MARY));

    w.stand_in.refusals.lock().unwrap().clear();
    let went = everything_in(&w, GROUP).await;
    let expected = [
        "send", "react", "vote", "edit", "played", "archived", "muted_until", "pinned", "marked", "forward", "delete", "delete for me", "read",
        "typing", "typing", "watch", "album",
    ];
    assert_eq!(went, expected);
    assert_eq!(*w.stand_in.refusals.lock().unwrap(), [("present".to_owned(), 2)].into());
}

#[tokio::test]
async fn under_the_guard_nothing_goes_anywhere_without_a_list_or_with_names_on_it() {
    let names = &["Heron Watch", "Mary", "Heron Watch@g.us", "120363000000000001"][..];
    for (name, list, chats) in [("nobody", &[][..], &[GROUP, BIKES, MARY][..]), ("names", names, &[GROUP, MARY])] {
        let w = guarded_to(name, list).await;
        for chat in chats {
            assert_eq!(everything_in(&w, chat).await, Vec::<String>::new(), "to {chat} with the list {list:?}");
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_copy_for_tries_acts_in_the_chats_allowed_and_nowhere_else() {
    let w = guarded("tries").await;
    let ask = |what: &'static str, v: Value| {
        let client = w.client.clone();
        async move { client.try_out(what, &v).await }
    };
    // By its exact name, or not at all.
    let found = ask("find", json!({ "name": "Heron Watch" })).await.unwrap();
    assert_eq!((&found["matches"], &found["ids"], &found["kind"]), (&json!(1), &json!([GROUP]), &json!("group")));
    assert_eq!((&found["people"], &found["others"]), (&json!(3), &json!(2)));
    let mary = ask("find", json!({ "name": "Mary" })).await.unwrap();
    assert_eq!((&mary["matches"], mary["ids"].as_array().map(Vec::len)), (&json!(1), Some(2)), "{mary}");
    // A group whose members are not known yet does not pass for an empty one.
    w.client.heard(json!({ "event": "chat", "id": "120363000000000008@g.us", "name": "Marsh", "kind": "group" }));
    let marsh = ask("find", json!({ "name": "Marsh" })).await.unwrap();
    assert_eq!((&marsh["matches"], marsh.get("others")), (&json!(1), Some(&Value::Null)));
    let almost = ask("find", json!({ "name": "heron watch " })).await.unwrap();
    assert_eq!(almost, json!({ "matches": 0, "alike": 1 }));
    assert_eq!(ask("find", json!({ "name": "" })).await.unwrap()["matches"], 0);
    w.client.heard(json!({ "event": "chat", "id": "120363000000000009@g.us", "name": "Heron Watch", "kind": "group" }));
    assert_eq!(ask("find", json!({ "name": "Heron Watch" })).await.unwrap(), json!({ "matches": 2, "alike": 0 }));

    let proof = ask("prove", json!({})).await.unwrap();
    assert_eq!(proof["guard_holds"], true, "{proof}");

    // Each kind to the group, as whoever sends it says.
    let file = |name: &str, bytes: &[u8]| {
        let path = w.folder.join(name);
        fs::write(&path, bytes).unwrap();
        path
    };
    let tone: Vec<u8> = (0..48_000).flat_map(|n| (((n as f32 / 20.0).sin() * 9_000.0) as i16).to_le_bytes()).collect();
    let (jpg, webp, raw, pdf) = (file("a.jpg", b"jpg"), file("a.webp", b"webp"), file("a.raw", &tone), file("a.pdf", b"pdf"));
    let mp4 = file("a.mp4", b"mp4");
    let cases = [
        (json!({ "text": "Hello" }), vec!["text"]),
        (json!({ "text": "Yes", "quote": "g1" }), vec!["text"]),
        (json!({ "files": [{ "path": jpg, "caption": "One" }] }), vec!["image"]),
        (json!({ "files": [{ "path": jpg, "caption": "One" }, { "path": mp4, "caption": "Two" }] }), vec!["image", "video"]),
        (json!({ "files": [{ "path": mp4, "caption": "One", "seconds": 3 }] }), vec!["video"]),
        (json!({ "files": [{ "path": pdf, "as": "document" }] }), vec!["document"]),
        (json!({ "files": [{ "path": webp, "as": "sticker" }] }), vec!["sticker"]),
        (json!({ "files": [{ "path": raw, "as": "voice" }] }), vec!["voice"]),
    ];
    let mut first = Value::Null;
    for (what, kinds) in cases {
        let mut to = what.clone();
        to["chat"] = json!(GROUP);
        let sent = ask("send", to.clone()).await.unwrap();
        let messages = sent["messages"].as_array().unwrap();
        assert_eq!(messages.iter().map(|line| line["kind"].as_str().unwrap()).collect::<Vec<_>>(), kinds, "{sent}");
        assert!(messages.iter().all(|line| line["error"].is_null() && line["state"] != "failed"), "{sent}");
        assert_eq!(messages[0]["answers"], what["quote"].is_string());
        assert_eq!(messages[0]["album"], kinds.len() > 1);
        if first.is_null() {
            first = messages[0]["id"].clone();
        }
        to["chat"] = json!(CHARLES);
        assert!(ask("send", to).await.unwrap_err().to_string().contains("does not allow"));
    }
    let on = |more: Value| {
        let mut v = json!({ "chat": GROUP, "id": first });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    };
    assert_eq!(ask("react", on(json!({ "emoji": "👍" }))).await.unwrap()["reactions"], 1);
    assert_eq!(ask("edit", on(json!({ "text": "Hello!" }))).await.unwrap()["edited"], true);
    assert_eq!(ask("delete", on(json!({}))).await.unwrap()["kind"], "deleted");
    assert_eq!(ask("last", json!({ "chat": GROUP, "count": 3 })).await.unwrap()["messages"].as_array().unwrap().len(), 3);
    for what in ["last", "state", "react", "edit", "delete"] {
        let other = json!({ "chat": MARY, "id": "h1", "emoji": "👍", "text": "Hello" });
        assert!(ask(what, other).await.unwrap_err().to_string().contains("does not allow"), "{what}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_copy_for_tries_counts_everything_and_tells_nothing_of_it() {
    let w = guarded("shapes").await;
    let fetched = w.client.try_out("fetch", &json!({ "kind": "image", "count": 25 })).await.unwrap();
    assert_eq!(fetched["asked"], fetched["not_here_before"]);
    assert_eq!((&fetched["came"]["gone"], &fetched["came"]["phone"]), (&json!(1), &json!(1)), "{fetched}");
    let shapes = w.client.try_out("shapes", &json!({})).await.unwrap();
    let images = &shapes["files"]["image"];
    assert_eq!((&images["failed: gone"], &images["failed: phone"], &images["here"]), (&json!(1), &json!(1), &fetched["came"]["came"]), "{shapes}");
    assert_eq!((&shapes["chats"], &shapes["badge"]), (&json!({ "direct": 3, "group": 2 }), &w.client.status()["unread"]));
    assert_eq!((&shapes["unread"]["chats, muted"], &shapes["unread"]["chats, archived"]), (&json!(1), &json!(1)));
    assert_eq!(shapes["on_the_phone_only"], json!({ "View once message": 1 }));
    // It is asked for the person's own messages to be read by nobody: not who, not what, not where from.
    let told = format!("{shapes}{fetched}");
    for secret in ["Charles", "Mary", "Heron", "heron", "Tea", "@", "1555", "12036", "example.org"] {
        assert!(!told.contains(secret), "{secret} in {told}");
    }
    let people = w.client.try_out("fetch", &json!({ "kind": "people", "count": 2 })).await.unwrap();
    assert_eq!(people["came"], json!({ "none to show": 2 }));
}

/// The number beside WhatsApp in the sidebar. The window has it from what it is told alone.
#[tokio::test]
async fn the_window_is_told_how_many_chats_are_unread_at_every_change() {
    let w = World::linked("count").await;
    let on_the_phone = |event: &str, chat: &str, more: Value| {
        let mut said = json!({ "event": event, "chat": chat, "id": chat });
        said.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        w.client.heard(said);
    };
    // Just linked: Charles, Mary and the group. The bike club is muted, the landlord archived.
    w.counts(3).await;

    // Read here, and a new message.
    w.client.read(MARY).await;
    w.counts(2).await;
    w.arrives(MARY, "n1", json!({}));
    w.counts(3).await;
    // Read, or answered, on the phone.
    on_the_phone("read_elsewhere", MARY, json!({ "ids": ["n1"], "at": now() }));
    w.counts(2).await;
    w.arrives(CHARLES, "p1", json!({ "from_id": ADA, "mine": true }));
    w.counts(1).await;
    // Marked unread on the phone, and here.
    on_the_phone("chat_state", CHARLES, json!({ "marked": true }));
    w.counts(2).await;
    w.client.read(CHARLES).await;
    w.counts(1).await;
    w.client.set_chat(CHARLES, &json!({ "marked": true })).await.unwrap();
    w.counts(2).await;
    w.client.read(CHARLES).await;
    w.counts(1).await;
    // Muted or archived, a chat asks for no attention.
    for (away, back) in [(json!({ "muted_until": -1 }), json!({ "muted_until": 0 })), (json!({ "archived": true }), json!({ "archived": false }))] {
        w.client.set_chat(GROUP, &away).await.unwrap();
        w.counts(0).await;
        w.client.set_chat(GROUP, &back).await.unwrap();
        w.counts(1).await;
        on_the_phone("chat_state", GROUP, away);
        w.counts(0).await;
        on_the_phone("chat_state", GROUP, back);
        w.counts(1).await;
    }
    // Deleted by who wrote it, by the person on their phone, or gone by itself.
    for event in ["deleted", "deleted_for_me"] {
        w.arrives(MARY, event, json!({}));
        w.counts(2).await;
        on_the_phone(event, MARY, json!({ "id": event }));
        w.counts(1).await;
    }
    w.arrives(MARY, "brief", json!({ "at": now() + 5_000, "expires": 1 }));
    w.counts(2).await;
    let gone = w.client.store().disappear(now() + 7_000);
    w.client.changed(gone.into_iter().map(|(chat, _)| (chat, Lines::All)).collect());
    w.counts(1).await;
    // The chat was emptied on the phone.
    on_the_phone("cleared", GROUP, json!({ "delete": false }));
    w.counts(0).await;
    // Muted for a while, and the while is over: nothing happens in the chat, the clock says so.
    w.client.heard(json!({ "event": "chat_state", "id": BIKES, "muted_until": now() + 400 }));
    w.counts(0).await;
    until(|| w.client.store().total_unread(now()) == 1).await;
    w.client.tell_count();
    w.counts(1).await;
    // Unlinked.
    w.client.unlink().await.unwrap();
    w.counts(0).await;
}
