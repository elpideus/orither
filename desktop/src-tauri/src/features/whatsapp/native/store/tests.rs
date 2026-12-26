use super::*;

const ANA: &str = "15550001@s.whatsapp.net";
const ANA_PRIVATE: &str = "999@lid";
const BEN: &str = "15550002@s.whatsapp.net";
const ME: &str = "15550009@s.whatsapp.net";
const GROUP: &str = "120363000000000001@g.us";

fn store(name: &str) -> (Store, PathBuf) {
    let folder = std::env::temp_dir().join(format!("orither-wa-store-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let mut store = Store::open(folder.clone());
    store.set_me(Me { id: ME.into(), name: "Ada".into(), phone: "+15550009".into() });
    (store, folder)
}

fn message(chat: &str, id: &str, from: &str, text: &str, at: i64, old: bool) -> Value {
    let kind = if chat == GROUP { "group" } else { "direct" };
    json!({ "event": "message", "chat": chat, "kind": kind, "id": id, "from_id": from, "from_name": "", "mine": from == ME, "text": text, "at": at, "old": old })
}

fn unread(s: &Store, chat: &str) -> u32 {
    s.chat(chat).unwrap().unread()
}

fn lines(s: &mut Store, chat: &str) -> Vec<Value> {
    s.view(chat, &Want::Newest)["lines"].as_array().unwrap().clone()
}

fn ids(lines: &[Value]) -> Vec<&str> {
    lines.iter().map(|line| line["id"].as_str().unwrap()).collect()
}

#[test]
fn names_follow_the_address_book_by_both_ids() {
    let (mut s, _) = store("names");
    s.apply(&message(ANA_PRIVATE, "x0", ANA_PRIVATE, "Hello", 4, true));
    // A name someone gave themselves only fills in.
    s.apply(&json!({ "event": "name", "ids": [ANA_PRIVATE], "name": "Mazza", "weak": true }));
    assert_eq!(s.list(0)[0]["title"], "Mazza");
    // The address book names the person by their number and their private id.
    let applied = s.apply(&json!({ "event": "name", "ids": [ANA, ANA_PRIVATE], "name": "Ana" }));
    assert_eq!(applied.changed, vec![(ANA_PRIVATE.to_owned(), Lines::None)]);
    s.apply(&json!({ "event": "name", "ids": [ANA_PRIVATE], "name": "Mazza again", "weak": true }));
    let listed = s.list(0);
    assert_eq!((&listed[0]["title"], &listed[0]["number"]), (&json!("Ana"), &json!("+15550001")));
    // A message under the other id lands in the same chat.
    s.apply(&message(ANA, "x1", ANA, "Hi", 5, false));
    assert_eq!((s.list(0).len(), unread(&s, ANA)), (1, 1));
    // Nobody named: the number, or not even that.
    s.apply(&message("15550008@s.whatsapp.net", "y", "15550008@s.whatsapp.net", "Hi", 1, true));
    s.apply(&message("123@lid", "z", "123@lid", "Hi", 1, true));
    let titles: Vec<String> = s.list(0).iter().map(|chat| chat["title"].as_str().unwrap().to_owned()).collect();
    assert!(titles.contains(&"+15550008".into()) && titles.contains(&"Not in your contacts".into()), "{titles:?}");
}

#[test]
fn a_person_kept_under_two_ids_becomes_one_chat() {
    let (mut s, folder) = store("same");
    s.apply(&message(ANA, "a1", ANA, "One", 1_000, false));
    s.apply(&message(ANA_PRIVATE, "a2", ANA_PRIVATE, "Two", 2_000, false));
    s.apply(&json!({ "event": "chat_state", "id": ANA, "pinned": true }));
    s.flush();
    assert_eq!(s.list(0).len(), 2);
    let applied = s.apply(&json!({ "event": "same", "ids": [ANA, ANA_PRIVATE] }));
    assert_eq!(applied.changed, vec![(ANA_PRIVATE.to_owned(), Lines::All)]);
    let listed = s.list(0);
    assert_eq!(listed.len(), 1);
    assert_eq!((&listed[0]["pinned"], &listed[0]["unread"]), (&json!(true), &json!(2)));
    assert_eq!(ids(&lines(&mut s, ANA)), ["a1", "a2"]);
    // Read on the phone under the number, it is read under the private id.
    let applied = s.apply(&json!({ "event": "read_elsewhere", "chat": ANA, "ids": ["a2"], "at": 9_000 }));
    assert_eq!((applied.read.as_deref(), unread(&s, ANA_PRIVATE)), (Some(ANA_PRIVATE), 0));
    // And the file of the one that went is gone.
    s.flush();
    assert_eq!(fs::read_dir(folder.join("messages")).unwrap().count(), 1);
}

#[test]
fn history_is_kept_not_counted_and_new_messages_are() {
    let (mut s, _) = store("count");
    assert_eq!(s.apply(&message(ANA, "h1", ANA, "old", 1, true)).new, None);
    assert_eq!(unread(&s, ANA), 0);
    assert_eq!(s.apply(&message(ANA, "n1", ANA, "new", 2, false)).new, Some((ANA.into(), "n1".into())));
    // The same message twice counts once.
    assert_eq!(s.apply(&message(ANA, "n1", ANA, "new", 2, false)).new, None);
    assert_eq!(unread(&s, ANA), 1);
    assert_eq!(s.list(0)[0]["last"]["text"], "new");
    assert_eq!(s.view(ANA, &Want::Newest)["unread_from"], "n1");
    assert_eq!(s.mark_read(ANA), Some(vec![Unseen { id: "n1".into(), from: ANA.into(), at: 2 }]));
    assert_eq!(unread(&s, ANA), 0);
    assert_eq!(s.mark_read(ANA), None);
}

#[test]
fn a_count_from_history_holds_until_the_chat_is_read_and_not_after() {
    let (mut s, _) = store("history-count");
    let history = json!({ "event": "chat", "id": ANA, "kind": "direct", "unread": 2 });
    s.apply(&history);
    for (id, at) in [("a", 1), ("b", 2), ("c", 3)] {
        s.apply(&message(ANA, id, ANA, id, at, true));
    }
    assert_eq!(unread(&s, ANA), 2);
    let read: Vec<String> = s.mark_read(ANA).unwrap().into_iter().map(|unseen| unseen.id).collect();
    assert_eq!(read, ["b", "c"]);
    // The history comes in parts, for minutes: a later part does not bring the count back.
    s.apply(&history);
    assert_eq!(unread(&s, ANA), 0);
}

#[test]
fn a_chat_read_before_its_messages_came_stays_read() {
    let (mut s, _) = store("read-empty");
    let history = json!({ "event": "chat", "id": ANA, "kind": "direct", "unread": 2 });
    s.apply(&history);
    assert_eq!(s.mark_read(ANA).map(|unseen| unseen.len()), Some(0));
    s.apply(&history);
    assert_eq!(unread(&s, ANA), 0);
}

#[test]
fn a_new_message_that_a_late_part_of_the_history_has_too_still_counts() {
    let (mut s, _) = store("late-part");
    s.apply(&message(ANA, "a", ANA, "a", 5, false));
    s.mark_read(ANA).unwrap();
    s.apply(&message(ANA, "b", ANA, "b", 6, false));
    s.apply(&json!({ "event": "chat", "id": ANA, "kind": "direct", "unread": 1 }));
    s.apply(&message(ANA, "b", ANA, "b", 6, true));
    assert_eq!(unread(&s, ANA), 1);
}

#[test]
fn a_message_in_the_history_is_not_counted_beside_the_historys_count() {
    let (mut s, _) = store("both");
    s.apply(&message(ANA, "a", ANA, "a", 5, false));
    s.apply(&json!({ "event": "chat", "id": ANA, "kind": "direct", "unread": 1 }));
    s.apply(&message(ANA, "a", ANA, "a", 5, true));
    assert_eq!(unread(&s, ANA), 1);
}

#[test]
fn written_on_the_phone_or_read_there_is_read_here() {
    let (mut s, _) = store("elsewhere");
    s.apply(&message(ANA, "n1", ANA, "hi", 1_000, false));
    assert_eq!(s.apply(&message(ANA, "n2", ME, "hello", 2_000, false)).read.as_deref(), Some(ANA));
    assert_eq!(unread(&s, ANA), 0);
    for (id, at) in [("n3", 3_000), ("n4", 4_000), ("n5", 4_000)] {
        s.apply(&message(ANA, id, ANA, id, at, false));
    }
    // Read up to the fourth: the fifth, of the same second, is not.
    let applied = s.apply(&json!({ "event": "read_elsewhere", "chat": ANA, "ids": ["n4"], "at": 9_000 }));
    assert_eq!((applied.read, unread(&s, ANA)), (None, 1));
    // Marked read by hand on the phone, by time alone.
    let applied = s.apply(&json!({ "event": "read_elsewhere", "chat": ANA, "ids": [], "at": 9_000 }));
    assert_eq!((applied.read.as_deref(), unread(&s, ANA)), (Some(ANA), 0));
}

#[test]
fn read_on_the_phone_before_it_came_here_is_never_new() {
    let (mut s, _) = store("early");
    s.apply(&message(ANA, "n0", ANA, "hi", 1_000, true));
    // A connection catching up brings the read before the messages.
    s.apply(&json!({ "event": "read_elsewhere", "chat": ANA, "ids": ["n1", "n2"], "at": 5_000 }));
    assert_eq!(s.apply(&message(ANA, "n1", ANA, "one", 2_000, false)).new, None);
    assert_eq!(s.apply(&message(ANA, "n2", ANA, "two", 5_000, false)).new, None);
    assert_eq!(unread(&s, ANA), 0);
    assert!(s.apply(&message(ANA, "n3", ANA, "three", 6_000, false)).new.is_some());
}

#[test]
fn chats_that_cannot_be_read_are_put_aside() {
    let (_, folder) = store("unreadable");
    write(&folder.join("chats.json"), b"{ cut sho").unwrap();
    let mut s = Store::open(folder.clone());
    assert!(!s.linked());
    s.set_me(Me::default());
    s.flush();
    assert_eq!(fs::read(folder.join("chats.unreadable.json")).unwrap(), b"{ cut sho");
}

#[test]
fn receipts_reactions_edits_and_deletions_change_the_message() {
    let (mut s, _) = store("changes");
    s.apply(&message(ANA, "m1", ANA, "Tea at four?", 1, true));
    s.add_mine(ANA, Line { id: "s1".into(), mine: true, text: "Yes".into(), at: 2, state: Some("sent".into()), ..Line::default() });
    let receipt = |state: &str| json!({ "event": "receipt", "chat": ANA, "ids": ["s1"], "from_id": ANA, "state": state });
    s.apply(&receipt("read"));
    // A late "delivered" does not take "read" back.
    s.apply(&receipt("delivered"));
    let reaction = |from: &str, emoji: &str| json!({ "event": "reaction", "chat": ANA, "id": "m1", "from_id": from, "mine": from == ME, "emoji": emoji });
    s.apply(&json!({ "event": "same", "ids": [ANA, ANA_PRIVATE] }));
    s.apply(&reaction(ANA, "👍"));
    // The same person by their other id: one reaction, the newer.
    s.apply(&reaction(ANA_PRIVATE, "❤️"));
    s.apply(&reaction(ME, "😮"));
    s.apply(&json!({ "event": "edit", "chat": ANA, "id": "m1", "text": "Tea at five?" }));
    let shown = lines(&mut s, ANA);
    assert_eq!(shown[1]["state"], "read");
    let emoji: Vec<&str> = shown[0]["reactions"].as_array().unwrap().iter().map(|r| r["emoji"].as_str().unwrap()).collect();
    assert_eq!(emoji, ["❤️", "😮"]);
    assert_eq!((&shown[0]["text"], &shown[0]["edited"]), (&json!("Tea at five?"), &json!(true)));
    s.apply(&reaction(ME, ""));
    assert_eq!(lines(&mut s, ANA)[0]["reactions"].as_array().unwrap().len(), 1);
    s.apply(&json!({ "event": "deleted", "chat": ANA, "id": "s1" }));
    assert_eq!(lines(&mut s, ANA)[1]["deleted"], true);
    assert_eq!(s.list(0)[0]["last"]["deleted"], true);
}

#[test]
fn a_message_deleted_before_it_was_read_is_not_unread() {
    let (mut s, _) = store("deleted");
    s.apply(&message(ANA, "m1", ANA, "Oops", 1, false));
    s.apply(&json!({ "event": "deleted", "chat": ANA, "id": "m1" }));
    assert_eq!(unread(&s, ANA), 0);
}

#[test]
fn a_group_message_is_read_once_everyone_read_it() {
    let (mut s, _) = store("group-ticks");
    s.apply(&json!({ "event": "chat", "id": GROUP, "name": "Marsh", "kind": "group", "members": [
        { "id": ANA_PRIVATE, "ids": [ANA_PRIVATE, ANA, null], "admin": true }, { "id": BEN, "ids": [BEN] }, { "id": ME, "ids": [ME] },
    ] }));
    s.add_mine(GROUP, Line { id: "s1".into(), mine: true, text: "Seven?".into(), at: 2, state: Some("sent".into()), ..Line::default() });
    let mut receipt = |from: &str, state: &str| {
        s.apply(&json!({ "event": "receipt", "chat": GROUP, "ids": ["s1"], "from_id": from, "state": state }));
        lines(&mut s, GROUP)[0]["state"].as_str().unwrap().to_owned()
    };
    assert_eq!(receipt(ANA, "delivered"), "sent");
    // Ana again, by her other id: still not Ben.
    assert_eq!(receipt(ANA_PRIVATE, "read"), "sent");
    assert_eq!(receipt(BEN, "delivered"), "delivered");
    assert_eq!(receipt(BEN, "read"), "read");
}

#[test]
fn disappearing_messages_go_when_their_time_is_over() {
    let (mut s, folder) = store("disappearing");
    s.apply(&message(ANA, "m1", ANA, "Stays", 1_000, false));
    let mut short = message(ANA, "m2", ANA, "Goes", 2_000, false);
    short["expires"] = json!(60);
    s.apply(&short);
    assert_eq!(s.chat(ANA).unwrap().disappears, 60);
    s.flush();
    let mut s = Store::open(folder);
    assert!(s.disappear(61_999).is_empty());
    let gone = s.disappear(62_000);
    assert_eq!((gone[0].0.as_str(), gone[0].1[0].id.as_str()), (ANA, "m2"));
    assert_eq!((ids(&lines(&mut s, ANA)), unread(&s, ANA)), (vec!["m1"], 1));
    assert_eq!(s.list(0)[0]["last"]["text"], "Stays");
    assert!(s.disappear(i64::MAX).is_empty());
}

#[test]
fn an_unreadable_message_waits_and_is_new_once_it_can_be_read() {
    let (mut s, _) = store("waiting");
    let mut unreadable = message(ANA, "m1", ANA, "", 5, false);
    unreadable["unread_yet"] = json!(true);
    assert_eq!(s.apply(&unreadable).new, None);
    assert_eq!((unread(&s, ANA), lines(&mut s, ANA)[0]["waiting"].as_bool()), (0, Some(true)));
    assert!(s.apply(&message(ANA, "m1", ANA, "Tea?", 5, false)).new.is_some());
    // And stays readable, however often WhatsApp says it was not.
    s.apply(&unreadable);
    assert_eq!((unread(&s, ANA), lines(&mut s, ANA)[0]["text"].as_str()), (1, Some("Tea?")));
}

#[test]
fn the_better_copy_of_a_picture_takes_its_place() {
    let (mut s, _) = store("better");
    let mut picture = message(ANA, "p1", ANA, "The nest", 5, false);
    picture["media"] = json!({ "kind": "image", "width": 640, "thumb": "abc" });
    picture["album"] = json!("ALBUM");
    s.apply(&picture);
    s.apply(&json!({ "event": "better", "chat": ANA, "id": "p1", "media": { "kind": "image", "width": 4000, "thumb": null }, "raw": "aGQ=" }));
    let shown = lines(&mut s, ANA);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["media"], json!({ "kind": "image", "width": 4000, "thumb": "abc", "better": true }));
    assert_eq!((&shown[0]["text"], &shown[0]["album"]), (&json!("The nest"), &json!("ALBUM")));
    assert_eq!(s.line(ANA, "p1").unwrap().raw.as_deref(), Some("aGQ="));
}

#[test]
fn a_reply_shows_what_it_answers_and_older_messages_come_in_pages() {
    let (mut s, _) = store("quote");
    s.apply(&json!({ "event": "name", "ids": [ANA], "name": "Ana" }));
    s.apply(&message(ANA, "m1", ANA, "Tea at four?", 1, true));
    let mut voice = message(ANA, "m2", ANA, "", 2, false);
    voice["media"] = json!({ "kind": "voice", "seconds": 4 });
    voice["quote"] = json!({ "id": "m1", "from_id": ANA, "text": "Tea at four?" });
    s.apply(&voice);
    let quote = lines(&mut s, ANA)[1]["quote"].clone();
    assert_eq!((&quote["from"], &quote["text"], &quote["here"]), (&json!("Ana"), &json!("Tea at four?"), &json!(true)));

    for at in 0..150 {
        s.apply(&message(BEN, &format!("b{at}"), BEN, "x", at, true));
    }
    let newest = s.view(BEN, &Want::Newest);
    assert_eq!((newest["lines"].as_array().unwrap().len(), &newest["more"]), (60, &json!(true)));
    let before = s.view(BEN, &Want::Before("b90".into()));
    assert_eq!((ids(before["lines"].as_array().unwrap())[0], before["more"].as_bool()), ("b30", Some(true)));
    // To a message found: everything from before it to now, with no gap.
    let around = s.view(BEN, &Want::Around("b20".into()));
    assert_eq!((around["lines"].as_array().unwrap().len(), &around["more"]), (150, &json!(false)));
    let one = s.view(BEN, &Want::These(HashSet::from(["b7".into()])));
    assert_eq!(ids(one["lines"].as_array().unwrap()), ["b7"]);
}

#[test]
fn votes_count_once_for_each_person() {
    let (mut s, _) = store("votes");
    let mut poll = message(GROUP, "p1", ANA, "", 1, false);
    poll["media"] = json!({ "kind": "poll", "question": "Lunch?", "answers": ["Soup", "Salad"], "multiple": false });
    s.apply(&poll);
    s.vote(GROUP, "p1", BEN, false, vec!["Soup".into()]);
    s.vote(GROUP, "p1", BEN, false, vec!["Salad".into()]);
    s.vote(GROUP, "p1", ME, true, vec!["Soup".into()]);
    s.vote(GROUP, "p1", ME, true, vec![]);
    let votes = lines(&mut s, GROUP)[0]["votes"].clone();
    assert_eq!(votes, json!([{ "from": "+15550002", "mine": false, "answers": ["Salad"] }]));
}

#[test]
fn mentions_and_answers_to_me_are_known_and_named() {
    let (mut s, _) = store("mentions");
    s.apply(&json!({ "event": "same", "ids": [ME, "777@lid"] }));
    s.apply(&json!({ "event": "name", "ids": [BEN], "name": "Ben" }));
    let mut named = message(GROUP, "g1", ANA, "@777 and @15550002, look", 1, false);
    named["mentions"] = json!(["777@lid", BEN]);
    s.apply(&named);
    let line = s.line(GROUP, "g1").unwrap();
    assert!(s.speaks_to_me(&line));
    let mentions = lines(&mut s, GROUP)[0]["mentions"].clone();
    assert_eq!((&mentions[0]["name"], &mentions[1]["name"], &mentions[1]["user"]), (&json!("You"), &json!("Ben"), &json!("15550002")));
    assert_eq!(s.list(0)[0]["last"]["text"], "@You and @Ben, look");
    s.apply(&message(GROUP, "g2", ANA, "Anyone?", 2, false));
    let line = s.line(GROUP, "g2").unwrap();
    assert!(!s.speaks_to_me(&line));
}

#[test]
fn a_search_finds_words_and_file_names_in_chats_not_in_memory() {
    let (mut s, folder) = store("search");
    s.apply(&message(ANA, "a1", ANA, "The herons are back", 1, true));
    let mut file = message(BEN, "b1", BEN, "", 2, true);
    file["media"] = json!({ "kind": "document", "name": "Herons 2026.pdf" });
    s.apply(&file);
    s.flush();
    let s = Store::open(folder);
    let found: Vec<Value> = s.to_search().iter().flat_map(|chat| s.search(chat, "heron", 10)).collect();
    assert_eq!(ids(&found), ["b1", "a1"]);
    assert!(s.lines.is_empty(), "read, and let go again");
}

#[test]
fn statuses_channels_and_communities_are_not_chats() {
    let (mut s, _) = store("hidden");
    s.apply(&message("status@broadcast", "st", ANA, "Herons", 1, false));
    s.apply(&json!({ "event": "chat", "id": "1@newsletter", "name": "News", "kind": "channel" }));
    s.apply(&json!({ "event": "chat", "id": "2@g.us", "name": "Marsh Friends", "kind": "community" }));
    assert!(s.list(0).is_empty());
}

#[test]
fn pinned_first_then_newest_and_muted_or_archived_ask_for_no_attention() {
    let (mut s, _) = store("order");
    let (a, b, c) = ("1@s.whatsapp.net", "2@s.whatsapp.net", "3@s.whatsapp.net");
    for (chat, at) in [(a, 10), (b, 20), (c, 5)] {
        s.apply(&message(chat, "m", chat, "x", at, false));
    }
    s.apply(&json!({ "event": "chat_state", "id": c, "pinned": true }));
    s.apply(&json!({ "event": "chat_state", "id": a, "archived": true }));
    s.apply(&json!({ "event": "chat_state", "id": b, "muted_until": 3 }));
    let listed = s.list(1_000);
    let order: Vec<&str> = listed.iter().map(|chat| chat["id"].as_str().unwrap()).collect();
    assert_eq!(order, [c, b, a]);
    assert_eq!((&listed[1]["muted"], &listed[1]["unread"], &listed[2]["archived"]), (&json!(true), &json!(1), &json!(true)));
    assert_eq!(s.total_unread(1_000), 1);
    // Muted for three seconds, which have gone by.
    assert_eq!((&s.list(4_000)[1]["muted"], s.total_unread(4_000)), (&json!(false), 2));
}

#[test]
fn what_waits_to_be_sent_did_not_fail_however_many_chats_are_read() {
    let (mut s, folder) = store("waits");
    s.add_mine(ANA, Line { id: "s1".into(), mine: true, text: "Yes".into(), at: 2, state: Some("sending".into()), ..Line::default() });
    for chat in 0..=IN_MEMORY {
        s.apply(&message(&format!("{chat}@g.us"), "m1", ANA, "Tea?", 1, false));
    }
    s.flush();
    assert_eq!(s.lines.len(), 1, "the others are on the disk");
    assert_eq!(lines(&mut s, ANA)[0]["state"], "sending");
    // Once it went, its chat goes from memory as well.
    s.change(ANA, "s1", |line| line.state = Some("sent".into()));
    for chat in 0..=IN_MEMORY {
        s.line(&format!("{chat}@g.us"), "m1");
    }
    s.flush();
    assert!(s.lines.is_empty());
    assert_eq!(lines(&mut s, ANA)[0]["state"], "sent");
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn what_is_kept_comes_back_and_what_was_being_sent_failed() {
    let (mut s, folder) = store("kept");
    s.apply(&json!({ "event": "name", "ids": [ANA], "name": "Ana" }));
    s.apply(&message(ANA, "m1", ANA, "Tea?", 1, false));
    s.add_mine(ANA, Line { id: "s1".into(), mine: true, text: "Yes".into(), at: 2, state: Some("sending".into()), ..Line::default() });
    s.keep_untold(ANA, vec![Unseen { id: "m0".into(), from: ANA.into(), at: 0 }]);
    s.chat_mut(ANA).unwrap().draft = "And cake".into();
    s.flush();
    let mut again = Store::open(folder.clone());
    assert!(again.linked());
    let row = again.list(0)[0].clone();
    assert_eq!((&row["title"], &row["unread"], &row["draft"]), (&json!("Ana"), &json!(1), &json!("And cake")));
    assert_eq!(lines(&mut again, ANA)[1]["state"], "failed");
    assert_eq!(again.untold().len(), 1);
    assert!(again.untold().is_empty());
    again.clear();
    assert!(!again.linked() && again.list(0).is_empty());
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn says_what_a_message_carries() {
    let line = |kind: Option<&str>, text: &str| Line {
        text: text.into(),
        media: kind.map(|kind| json!({ "kind": kind, "name": "plan.pdf" })),
        ..Line::default()
    };
    assert_eq!(line(None, "Hi").said(), "Hi");
    assert_eq!(line(Some("image"), "").said(), "Photo");
    assert_eq!(line(Some("image"), "The nest").said(), "Photo: The nest");
    assert_eq!(line(Some("document"), "").said(), "plan.pdf");
    assert_eq!(line(Some("voice"), "").said(), "Voice message");
    let once = Line { elsewhere: Some("View once message".into()), ..Line::default() };
    assert_eq!(once.said(), "View once message (open it on your phone)");
    assert_eq!(number_of("15550003:12@s.whatsapp.net").as_deref(), Some("+15550003"));
    assert_eq!(number_of("999@lid"), None);
}
