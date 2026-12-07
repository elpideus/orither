//! orither-whatsapp: WhatsApp as a linked device, for Orither's own WhatsApp client. A copy of Demido Studio's
//! `demido-whatsapp` (its DECISIONS G20, G24; research note 37), without calls; README.md says what differs.
//!
//! Started by Orither with `--store <file>` (WhatsApp's keys, in Orither's own folder for them) and, to link by a
//! code typed on the phone instead of a QR code, `--phone <number>`. It speaks lines of JSON: what WhatsApp says
//! goes out on its standard output, Orither's orders come in on its standard input (Orither's
//! `features/whatsapp/native/helper.rs` says what each line is). Its log goes to standard error, which Orither keeps
//! in a file. Where the comments say "the core", they mean whoever started the helper: Orither, here.
//!
//! What WhatsApp sends is passed on as it comes: chats and their names, messages with what they carry (pictures,
//! videos, round videos, voice messages, files, stickers, places, contacts, polls) and hold (a link's preview,
//! mentions), replies, reactions, votes, edits, deletions and pins, delivery and read receipts, typing, presence,
//! pictures changed, messages starred or deleted for the person, chats pinned, archived, muted, cleared or deleted.
//! What the core asks is done (`orders.rs`): sending (words, files, voice messages, stickers, polls, replies),
//! forwarding, fetching a file as it comes, a picture, a group's members, reacting, voting and counting votes,
//! marking as read or unread, typing, presence, older messages, editing, deleting (for everyone or the person),
//! pinning and starring messages, pinning, archiving, muting, clearing and deleting chats, blocking, and finding
//! whether a number is on WhatsApp. Calls are not carried: Demido's `calls.rs` comes in when Orither's client has calls.

mod describe;
mod orders;

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::AsyncBufReadExt;
use whatsapp_rust::pair_code::PairCodeOptions;
use whatsapp_rust::prelude::*;
use whatsapp_rust::sync_task::MajorSyncTask;
use whatsapp_rust::wacore::appstate::patch_decode::WAPatchName;

use describe::{describe, shown};
use whatsapp_rust::wacore::types::presence::{ChatPresence, ChatPresenceMedia, ReceiptType};

/// One line out to the core. A lock keeps each line whole.
pub fn say(v: Value) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn kind_of(chat: &str) -> &'static str {
    if chat.ends_with("@g.us") {
        "group"
    } else if chat.ends_with("@newsletter") {
        "channel"
    } else {
        "direct"
    }
}

/// How many names came, and how many could be told by both of their ids: for the log, which keeps no name.
static NAMES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static BOTH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Every id someone goes by: WhatsApp names a person by their number (`…@s.whatsapp.net`) or by a private id
/// (`…@lid`), and a chat may be under either. The map between them is the library's.
pub(crate) async fn all_ids(client: &Client, ids: &[String]) -> Vec<String> {
    let mut all: Vec<String> = ids.iter().filter(|i| !i.is_empty()).cloned().collect();
    for id in ids {
        if let Ok(jid) = id.parse::<Jid>()
            && let Ok(Some(e)) = client.get_lid_pn_entry(&jid).await
        {
            all.push(format!("{}@lid", e.lid));
            all.push(format!("{}@s.whatsapp.net", e.phone_number));
        }
    }
    all.sort();
    all.dedup();
    all
}

async fn say_name(client: &Client, ids: &[String], name: &str, weak: bool) {
    let all = all_ids(client, ids).await;
    NAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if all.iter().any(|i| i.ends_with("@lid")) && all.iter().any(|i| i.ends_with("@s.whatsapp.net")) {
        BOTH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    say(json!({ "event": "name", "ids": all, "name": name, "weak": weak }));
}

/// A message's state as WhatsApp keeps it for the person's own (history's `status`).
fn state_of(status: Option<i32>) -> Option<&'static str> {
    match status? {
        2 => Some("sent"),
        3 => Some("delivered"),
        4 => Some("read"),
        5 => Some("played"),
        _ => None,
    }
}

/// Messages from history are old: they are kept, not counted as new. Each chat's unread count is WhatsApp's own.
async fn history(client: &Client, sync: &wa::HistorySync) {
    for p in &sync.pushnames {
        if let (Some(id), Some(pushname)) = (&p.id, &p.pushname)
            && !pushname.is_empty()
        {
            say_name(client, std::slice::from_ref(id), pushname, true).await;
        }
    }
    for c in &sync.conversations {
        let id = c.id.clone();
        let name = c.name.clone().or_else(|| c.display_name.clone()).unwrap_or_default();
        say(
            json!({ "event": "chat", "id": id, "name": name, "kind": kind_of(&id), "unread": c.unread_count.unwrap_or(0), "pinned": c.pinned.unwrap_or(0) > 0, "archived": c.archived.unwrap_or(false), "muted_until": c.mute_end_time.unwrap_or(0) }),
        );
        let mut messages: Vec<&wa::WebMessageInfo> = c.messages.iter().filter_map(|m| m.message.as_option()).collect();
        messages.sort_by_key(|m| m.message_timestamp.unwrap_or(0));
        for m in messages {
            let Some(body) = m.message.as_option() else { continue };
            let mut d = describe(body);
            if !shown(&d) {
                continue;
            }
            let key = &m.key;
            let mine = key.from_me.unwrap_or(false);
            let from = key.participant.clone().or_else(|| m.participant.clone()).unwrap_or_else(|| id.clone());
            let reactions: Vec<Value> = m
                .reactions
                .iter()
                .filter(|r| r.text.as_deref().is_some_and(|t| !t.is_empty()))
                .map(|r| {
                    let k = r.key.as_option();
                    let by_me = k.and_then(|k| k.from_me).unwrap_or(false);
                    json!({ "from_id": k.and_then(|k| k.participant.clone()).unwrap_or_else(|| if by_me { String::new() } else { id.clone() }), "mine": by_me, "emoji": r.text })
                })
                .collect();
            let fields = json!({
                "event": "message", "chat": id, "chat_name": if kind_of(&id) == "group" { name.clone() } else { String::new() }, "kind": kind_of(&id),
                "id": key.id.clone().unwrap_or_default(), "from_id": from, "from_name": m.push_name.clone().unwrap_or_default(),
                "mine": mine, "at": m.message_timestamp.unwrap_or(0) as i64 * 1000, "old": true, "reactions": reactions,
                "state": if mine { state_of(m.status.map(|s| s as i32)) } else { None },
            });
            for (k, v) in fields.as_object().into_iter().flatten() {
                d[k] = v.clone();
            }
            say(d);
        }
    }
}

/// A message as it comes: a reaction, an edit or a deletion of another, or one to show.
fn heard(ctx: &MessageContext) {
    let s = &ctx.info.source;
    let chat = s.chat.to_string();
    let base = ctx.message.get_base_message();
    if let Some(r) = base.reaction_message.as_option() {
        let target = r.key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
        say(
            json!({ "event": "reaction", "chat": chat, "id": target, "from_id": s.sender.to_string(), "from_name": ctx.info.push_name, "mine": s.is_from_me, "emoji": r.text.clone().unwrap_or_default() }),
        );
        return;
    }
    // A message pinned in the chat, or no longer.
    if let Some(p) = base.pin_in_chat_message.as_option() {
        let target = p.key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
        let pinned = p.r#type.map(|t| t as i32) == Some(1);
        say(json!({ "event": "pinned", "chat": chat, "ids": [target], "pinned": pinned }));
        return;
    }
    // A vote in a poll, encrypted for the poll's own key: the core keeps it with the poll, to be counted.
    if let Some(p) = base.poll_update_message.as_option() {
        let poll = p.poll_creation_message_key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
        if let Some(v) = p.vote.as_option() {
            say(json!({
                "event": "poll_vote", "chat": chat, "poll": poll, "voter": s.sender.to_string(), "mine": s.is_from_me,
                "payload": describe::b64(v.enc_payload.as_deref().unwrap_or_default()), "iv": describe::b64(v.enc_iv.as_deref().unwrap_or_default()),
                "at": ctx.info.timestamp.timestamp_millis(),
            }));
        }
        return;
    }
    if let Some(p) = base.protocol_message.as_option() {
        let target = p.key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
        match p.r#type.map(|t| t as i32) {
            Some(0) => say(json!({ "event": "deleted", "chat": chat, "id": target, "from_id": s.sender.to_string() })),
            Some(14) => {
                if let Some(edited) = p.edited_message.as_option() {
                    let d = describe(edited);
                    say(json!({ "event": "edit", "chat": chat, "id": target, "text": d["text"] }));
                }
            }
            _ => {}
        }
        return;
    }
    let mut d = describe(&ctx.message);
    if !shown(&d) {
        return;
    }
    // A channel's post is known by its server id, as its history and its reactions know it (G38).
    let channel = chat.ends_with("@newsletter");
    let id = if channel && ctx.info.server_id > 0 { ctx.info.server_id.to_string() } else { ctx.info.id.to_string() };
    let fields = json!({
        "event": "message", "chat": chat, "chat_name": if s.is_group || s.is_from_me || channel { String::new() } else { ctx.info.push_name.clone() },
        "kind": kind_of(&chat), "id": id, "from_id": s.sender.to_string(),
        "from_name": ctx.info.push_name.clone(), "mine": s.is_from_me, "at": ctx.info.timestamp.timestamp_millis(),
        "state": if s.is_from_me { Some("sent") } else { None },
    });
    for (k, v) in fields.as_object().into_iter().flatten() {
        d[k] = v.clone();
    }
    say(d);
}

/// The library's log on standard error, which the core keeps in the account's `helper.log`: warnings, and what
/// the app state sync does. It writes ids and counts, not what people say.
struct Log;
impl log::Log for Log {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn || (m.target().contains("AppState") && m.level() <= log::Level::Info)
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("{} [{}] {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}

/// Every group the person is in, with its name and members, and the community it is part of (DECISIONS G38): one
/// question, at each connection. A community itself is said as one, not as a chat.
async fn groups(client: &Client) {
    let Ok(all) = client.groups().get_participating().await else { return };
    let names: std::collections::HashMap<String, String> = all.iter().map(|(id, g)| (id.to_string(), g.subject.clone())).collect();
    for (id, g) in all {
        let members: Vec<Value> = g.participants.iter().map(|p| json!({ "id": p.jid.to_string(), "phone": p.phone_number.as_ref().map(|j| j.to_string()), "lid": p.lid.as_ref().map(|j| j.to_string()), "admin": format!("{:?}", p.participant_type) != "Member" })).collect();
        let community = g.parent_group_jid.as_ref().map(|p| p.to_string());
        let community_name = community.as_ref().and_then(|c| names.get(c)).cloned();
        let extra = json!({ "community": community, "announcements": g.is_default_sub_group, "general": g.is_general_chat });
        let kind = if g.is_parent_group { "community" } else { "group" };
        say(json!({ "event": "chat", "id": id.to_string(), "name": g.subject, "kind": kind, "about": g.description, "members": members, "place": community_name, "extra": extra }));
    }
}

/// The channels the person follows (G38): each as a chat, with how many follow it, whether WhatsApp verified it,
/// and the person's role in it.
async fn channels(client: &Client) {
    let Ok(all) = client.newsletter().list_subscribed().await else { return };
    for c in all {
        let role = c.role.map(|r| format!("{r:?}").to_lowercase());
        let extra = json!({ "followers": c.subscriber_count, "verified": format!("{:?}", c.verification) == "Verified", "role": role, "picture_url": c.picture_url });
        say(json!({ "event": "chat", "id": c.jid.to_string(), "name": c.name, "kind": "channel", "about": c.description, "extra": extra }));
    }
}

#[tokio::main]
async fn main() {
    let _ = log::set_logger(&Log).map(|()| log::set_max_level(log::LevelFilter::Info));
    let args: Vec<String> = std::env::args().collect();
    // Which build this is: the release's version, stamped as the core's is, so the two that travel together say so.
    if args.iter().any(|a| a == "--version") {
        println!("orither-whatsapp {}", option_env!("ORITHER_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")));
        return;
    }
    let Some(store) = arg(&args, "--store") else {
        eprintln!("orither-whatsapp: give --store <file>");
        std::process::exit(2);
    };
    let phone = arg(&args, "--phone");
    let names_read = Arc::new(std::path::PathBuf::from(format!("{store}.names-read")));
    let backend = match whatsapp_rust::store::SqliteStore::new(&store).await {
        Ok(b) => b,
        Err(e) => {
            say(json!({ "event": "problem", "text": format!("the store could not be opened ({e})") }));
            std::process::exit(1);
        }
    };
    let kinds = [
        EventKind::PairSuccess,
        EventKind::Connected,
        EventKind::LoggedOut,
        EventKind::HistorySync,
        EventKind::ContactUpdate,
        EventKind::PushNameUpdate,
        EventKind::Receipt,
        EventKind::ChatPresence,
        EventKind::PictureUpdate,
        EventKind::PinUpdate,
        EventKind::ArchiveUpdate,
        EventKind::MuteUpdate,
        EventKind::MarkChatAsReadUpdate,
        EventKind::GroupUpdate,
        EventKind::Presence,
        EventKind::StarUpdate,
        EventKind::DeleteMessageForMeUpdate,
        EventKind::DeleteChatUpdate,
        EventKind::ClearChatUpdate,
    ];
    let mut builder = Bot::builder()
        .with_backend(backend)
        .with_device_props(whatsapp_rust::wacore::store::DevicePropsOverride::new().with_os("Orither"))
        .on_qr_code(|code, _| async move { say(json!({ "event": "qr", "code": code })) })
        .on_pair_code(|code, _| async move { say(json!({ "event": "pair_code", "code": code })) })
        .on_event_for(&kinds, move |event, client| {
            let names_read = names_read.clone();
            async move {
                match &*event {
                    Event::PairSuccess(p) => {
                        // A new link: its first sync brings the address book; nothing to ask again.
                        let _ = std::fs::write(names_read.as_path(), b"");
                        let _ = std::fs::write(format!("{}.chats-read", names_read.display().to_string().trim_end_matches(".names-read")), b"");
                        say(json!({ "event": "linked", "id": p.id.to_string(), "name": client.push_name(), "phone": format!("+{}", p.id.user) }))
                    }
                    Event::Connected(_) => {
                        let chats_read = std::path::PathBuf::from(format!("{}.chats-read", names_read.display().to_string().trim_end_matches(".names-read")));
                        if let Some(pn) = client.pn() {
                            say(json!({ "event": "linked", "id": pn.to_string(), "name": client.push_name(), "phone": format!("+{}", pn.user) }));
                        }
                        groups(&client).await;
                        channels(&client).await;
                        // The names of the person's address book come with the contacts collection, synced in full at
                        // linking. An account linked before the helper read them has them asked for once more, once.
                        if !names_read.exists() {
                            // The library keeps the version it has and skips a snapshot no newer: set back to none, as at linking.
                            let backend = client.persistence_manager().backend();
                            let collection = WAPatchName::CriticalUnblockLow.as_str();
                            let _ = backend.set_version(collection, Default::default()).await;
                            let _ = backend.clear_mutation_macs(collection).await;
                            client.process_sync_task(MajorSyncTask::AppStateSync { name: WAPatchName::CriticalUnblockLow, full_sync: true }).await;
                            let _ = std::fs::write(names_read.as_path(), b"");
                            eprintln!(
                                "orither-whatsapp: the address book was read again: {} names so far, {} with both ids",
                                NAMES.load(std::sync::atomic::Ordering::Relaxed),
                                BOTH.load(std::sync::atomic::Ordering::Relaxed)
                            );
                        }
                        // Pinned, archived and muted chats come with the other collections, synced in full at linking. An
                        // account linked before the helper kept them has them asked for once more, once.
                        if !chats_read.exists() {
                            let backend = client.persistence_manager().backend();
                            for name in [WAPatchName::RegularLow, WAPatchName::RegularHigh, WAPatchName::Regular] {
                                let _ = backend.set_version(name.as_str(), Default::default()).await;
                                let _ = backend.clear_mutation_macs(name.as_str()).await;
                                client.process_sync_task(MajorSyncTask::AppStateSync { name, full_sync: true }).await;
                            }
                            let _ = std::fs::write(&chats_read, b"");
                            eprintln!("orither-whatsapp: pinned, archived and muted chats were read again");
                        }
                    }
                    // A contact as the person saved it on their phone: the strongest name there is.
                    Event::ContactUpdate(c) => {
                        let a = &c.action;
                        let name = a.full_name.clone().filter(|n| !n.is_empty()).or_else(|| a.first_name.clone().filter(|n| !n.is_empty())).or_else(|| a.username.clone().filter(|n| !n.is_empty()));
                        if let Some(n) = name {
                            let ids: Vec<String> = [Some(c.jid.to_string()), a.lid_jid.clone(), a.pn_jid.clone()].into_iter().flatten().collect();
                            say_name(&client, &ids, &n, false).await;
                        }
                    }
                    // The name someone gave themselves: used only where there is no better one.
                    Event::PushNameUpdate(p) if !p.new_push_name.is_empty() => say_name(&client, &[p.jid.to_string()], &p.new_push_name, true).await,
                    Event::LoggedOut(_) => say(json!({ "event": "gone", "why": "WhatsApp unlinked Orither (on the phone, under Linked devices, or for a reason of its own). Link it again." })),
                    Event::HistorySync(h) => {
                        if let Some(sync) = h.get() {
                            history(&client, sync).await;
                        }
                    }
                    // Delivered, read, played: about the person's own messages. Read on another of the person's
                    // devices: the chat is read there.
                    // A chat is kept under one of a person's two ids (their number's, or their private one) and WhatsApp
                    // may name it by the other: what is said of a chat is said under both (DECISIONS G34).
                    // Someone saw one of the person's statuses: who, and when (DECISIONS G41).
                    Event::Receipt(r) if r.source.chat.to_string() == "status@broadcast" => {
                        if matches!(r.r#type, ReceiptType::Read | ReceiptType::Played) && !r.source.is_from_me {
                            let ids: Vec<String> = r.message_ids.iter().map(|i| i.to_string()).collect();
                            let who = all_ids(&client, &[r.source.sender.to_non_ad().to_string()]).await;
                            say(json!({ "event": "story_viewed", "ids": ids, "who": who, "at": r.timestamp.timestamp_millis() }));
                        }
                    }
                    Event::Receipt(r) => {
                        let ids: Vec<String> = r.message_ids.iter().map(|i| i.to_string()).collect();
                        let state = match &r.r#type {
                            ReceiptType::Delivered => Some("delivered"),
                            ReceiptType::Read => Some("read"),
                            ReceiptType::Played => Some("played"),
                            ReceiptType::ReadSelf | ReceiptType::PlayedSelf => {
                                for chat in all_ids(&client, &[r.source.chat.to_string()]).await {
                                    say(json!({ "event": "read_elsewhere", "chat": chat }));
                                }
                                None
                            }
                            _ => None,
                        };
                        if let Some(state) = state {
                            for chat in all_ids(&client, &[r.source.chat.to_string()]).await {
                                say(json!({ "event": "receipt", "chat": chat, "ids": ids, "state": state }));
                            }
                        }
                    }
                    Event::ChatPresence(p) => {
                        let state = match (&p.state, &p.media) {
                            (ChatPresence::Composing, ChatPresenceMedia::Audio) => "recording",
                            (ChatPresence::Composing, _) => "typing",
                            _ => "paused",
                        };
                        say(json!({ "event": "typing", "chat": p.source.chat.to_string(), "from_id": p.source.sender.to_string(), "state": state }));
                    }
                    Event::PictureUpdate(p) => {
                        for id in all_ids(&client, &[p.jid.to_string()]).await {
                            say(json!({ "event": "picture", "id": id, "removed": p.removed }));
                        }
                    }
                    Event::PinUpdate(p) => {
                        for id in all_ids(&client, &[p.jid.to_string()]).await {
                            say(json!({ "event": "chat_state", "id": id, "pinned": p.action.pinned.unwrap_or(false) }));
                        }
                    }
                    Event::ArchiveUpdate(a) => {
                        for id in all_ids(&client, &[a.jid.to_string()]).await {
                            say(json!({ "event": "chat_state", "id": id, "archived": a.action.archived.unwrap_or(false) }));
                        }
                    }
                    Event::MuteUpdate(m) => {
                        let until = if m.action.muted.unwrap_or(false) { m.action.mute_end_timestamp.unwrap_or(-1) } else { 0 };
                        for id in all_ids(&client, &[m.jid.to_string()]).await {
                            say(json!({ "event": "chat_state", "id": id, "muted_until": until }));
                        }
                    }
                    // Read on the phone (or another device): read here too; marked unread there: marked here too.
                    Event::MarkChatAsReadUpdate(m) => {
                        let read = m.action.read.unwrap_or(false);
                        for id in all_ids(&client, &[m.jid.to_string()]).await {
                            if read {
                                say(json!({ "event": "read_elsewhere", "chat": id }));
                            } else {
                                say(json!({ "event": "chat_state", "id": id, "marked": true }));
                            }
                        }
                    }
                    // Online, or last seen: for those the person has a chat open with (`presence` subscribes).
                    Event::Presence(p) => {
                        let last = p.last_seen.map(|t| t.timestamp_millis());
                        for id in all_ids(&client, &[p.from.to_non_ad().to_string()]).await {
                            say(json!({ "event": "presence", "who": id, "online": !p.unavailable, "last_seen": last }));
                        }
                    }
                    Event::StarUpdate(u) => say(json!({ "event": "starred", "chat": u.chat_jid.to_string(), "id": u.message_id, "starred": u.action.starred.unwrap_or(false) })),
                    Event::DeleteMessageForMeUpdate(u) => say(json!({ "event": "deleted_for_me", "chat": u.chat_jid.to_string(), "id": u.message_id })),
                    Event::DeleteChatUpdate(u) => say(json!({ "event": "cleared", "chat": u.jid.to_string(), "delete": true })),
                    Event::ClearChatUpdate(u) => say(json!({ "event": "cleared", "chat": u.jid.to_string(), "delete": false })),
                    Event::GroupUpdate(g) => {
                        if let Ok(meta) = client.groups().get_metadata(&g.group_jid).await {
                            let kind = if meta.is_parent_group { "community" } else { "group" };
                            let mut chat = json!({ "event": "chat", "id": g.group_jid.to_string(), "name": meta.subject, "kind": kind, "about": meta.description });
                            if let Some(parent) = &meta.parent_group_jid {
                                chat["extra"] = json!({ "community": parent.to_string(), "announcements": meta.is_default_sub_group, "general": meta.is_general_chat });
                                if let Ok(p) = client.groups().get_metadata(parent).await {
                                    chat["place"] = json!(p.subject);
                                }
                            }
                            say(chat);
                        }
                    }
                    // A channel open in the window: its posts' reaction counts as they change (G38).
                    Event::NewsletterLiveUpdate(u) => {
                        for m in &u.messages {
                            let counts: Vec<Value> = m.reactions.iter().map(|r| json!({ "emoji": r.code, "count": r.count })).collect();
                            say(json!({ "event": "changed", "chat": u.newsletter_jid.to_string(), "id": m.server_id.to_string(), "extra": { "counts": counts } }));
                        }
                    }
                    _ => {}
                }
            }
        })
        .on_message(|ctx| async move { heard(&ctx) });
    if let Some(phone) = phone {
        builder = builder.with_pair_code(PairCodeOptions { phone_number: phone, ..Default::default() });
    }
    let bot = match builder.build().await {
        Ok(b) => b,
        Err(e) => {
            say(json!({ "event": "problem", "text": format!("WhatsApp's client could not be made ({e})") }));
            std::process::exit(1);
        }
    };
    let handle = bot.spawn();
    let client: Arc<Client> = handle.client();
    let mut lines = tokio::io::BufReader::new(tokio::io::stdin()).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if v["do"] == "sign_out" {
            client.logout().await;
            say(json!({ "event": "gone", "why": "Unlinked from Orither." }));
            break;
        }
        tokio::spawn(orders::handle(client.clone(), v));
    }
    handle.shutdown().await;
}
