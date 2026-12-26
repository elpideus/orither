//! What WhatsApp says, passed on to Orither one line each: messages as they come and from the phone's history,
//! reactions, votes, edits and deletions, receipts, typing and presence, names, groups, and what the person did on
//! another of their devices (read a chat, pinned, muted or archived it).
//!
//! A person goes by two ids, their number's (`…@s.whatsapp.net`) and a private one (`…@lid`), and WhatsApp names
//! them by either. Orither keeps one chat for both, so each pair is said once, before anything that names it.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};
use sha2::Digest;
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore::types::message::{MessageInfo, MessageSource};
use whatsapp_rust::wacore::types::presence::{ChatActivity, PresenceStatus, ReceiptType};
use whatsapp_rust::wacore_binary::JidExt as _;

use crate::describe::{self, Part, b64, describe, part, shown};
use crate::{guard, say};

pub const KINDS: [EventKind; 26] = [
    EventKind::PairSuccess,
    EventKind::PairingCodeError,
    EventKind::PairingQrCodesExhausted,
    EventKind::Connected,
    EventKind::SelfPushNameUpdated,
    EventKind::Disconnected,
    EventKind::LoggedOut,
    EventKind::StreamReplaced,
    EventKind::TemporaryBan,
    EventKind::ClientOutdated,
    EventKind::OfflineSyncCompleted,
    EventKind::HistorySync,
    EventKind::UndecryptableMessage,
    EventKind::ContactUpdate,
    EventKind::Receipt,
    EventKind::ChatPresence,
    EventKind::Presence,
    EventKind::PictureUpdate,
    EventKind::PinUpdate,
    EventKind::ArchiveUpdate,
    EventKind::MuteUpdate,
    EventKind::MarkChatAsReadUpdate,
    EventKind::GroupUpdate,
    EventKind::DeleteMessageForMeUpdate,
    EventKind::DeleteChatUpdate,
    EventKind::ClearChatUpdate,
];

/// Whether the person is looking at the WhatsApp page: WhatsApp shows them online then, and says who is typing.
pub static PRESENT: AtomicBool = AtomicBool::new(false);

/// The kinds of history that come as Orither is linked, whose unread counts are the phone's. History asked for
/// later (older messages of one chat) says nothing new about what is read.
const AT_LINKING: [i32; 3] = [0, 2, 3];

/// What Orither's client shows: people and groups, not statuses, broadcast lists or channels.
fn ours(chat: &Jid) -> bool {
    chat.is_group() || chat.is_pn() || chat.is_lid() || chat.is_bot()
}

fn kind_of(chat: &str) -> &'static str {
    if chat.ends_with("@g.us") { "group" } else { "direct" }
}

/// Every id someone goes by, with what the library knows of the other.
async fn all_ids(client: &Client, ids: impl IntoIterator<Item = Jid>) -> Vec<String> {
    let mut all = Vec::new();
    for id in ids {
        let id = id.to_non_ad();
        if let Ok(Some(e)) = client.get_lid_pn_entry(&id).await {
            all.push(format!("{}@s.whatsapp.net", e.phone_number));
            all.push(format!("{}@lid", e.lid));
        }
        all.push(id.to_string());
    }
    all.sort();
    all.dedup();
    all
}

/// Says once that these ids are one person.
async fn same(client: &Client, ids: impl IntoIterator<Item = Jid>) {
    static SAID: Mutex<Option<HashSet<Vec<String>>>> = Mutex::new(None);
    let ids = all_ids(client, ids).await;
    if ids.len() > 1 && SAID.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default().insert(ids.clone()) {
        say(json!({ "event": "same", "ids": ids }));
    }
}

/// The people a message or a receipt names, by all the ids it gives them.
async fn people(client: &Client, s: &MessageSource) {
    same(client, [Some(s.sender.clone()), s.sender_alt.clone()].into_iter().flatten()).await;
    if !s.is_group && s.is_from_me {
        same(client, [Some(s.chat.clone()), s.recipient_alt.clone()].into_iter().flatten()).await;
    }
}

async fn say_name(client: &Client, ids: impl IntoIterator<Item = Jid>, name: &str, weak: bool) {
    say(json!({ "event": "name", "ids": all_ids(client, ids).await, "name": name, "weak": weak }));
}

fn parsed(ids: impl IntoIterator<Item = Option<String>>) -> Vec<Jid> {
    ids.into_iter().flatten().filter_map(|id| id.parse().ok()).collect()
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

/// The answers a vote chose, by the words the poll has for them. A vote names each by the SHA-256 of its words.
pub fn chosen(poll: &wa::message::PollCreationMessage, hashes: &[Vec<u8>]) -> Vec<String> {
    poll.options
        .iter()
        .filter_map(|o| o.option_name.clone())
        .filter(|name| hashes.iter().any(|hash| hash[..] == sha2::Sha256::digest(name.as_bytes())[..]))
        .collect()
}

/// A message of the history, as Orither keeps it.
fn past(chat: &str, m: &wa::WebMessageInfo) -> Option<Value> {
    let body = m.message.as_option()?;
    let mut d = match part(body) {
        Some(Part::Folded) => return None,
        Some(Part::Better(id)) => {
            let d = describe(body);
            return Some(json!({ "event": "better", "chat": chat, "id": id, "media": d["media"], "raw": d["raw"] }));
        }
        _ => describe(body),
    };
    if !shown(&d) {
        return None;
    }
    let who = |k: &wa::MessageKey| k.participant.clone().unwrap_or_else(|| if k.from_me.unwrap_or(false) { String::new() } else { chat.to_owned() });
    let reactions: Vec<Value> = m
        .reactions
        .iter()
        .filter(|r| r.text.as_deref().is_some_and(|t| !t.is_empty()))
        .filter_map(|r| r.key.as_option().map(|k| json!({ "from_id": who(k), "mine": k.from_me.unwrap_or(false), "emoji": r.text })))
        .collect();
    if let Some(poll) = describe::poll(body.get_base_message()) {
        let votes: Vec<Value> = m
            .poll_updates
            .iter()
            .filter_map(|u| {
                let (key, vote) = (u.poll_update_message_key.as_option()?, u.vote.as_option()?);
                Some(json!({ "voter": who(key), "mine": key.from_me.unwrap_or(false), "answers": chosen(poll, &vote.selected_options) }))
            })
            .collect();
        d["votes"] = json!(votes);
    }
    let key = &m.key;
    let mine = key.from_me.unwrap_or(false);
    let fields = json!({
        "event": "message", "old": true, "chat": chat, "kind": kind_of(chat), "id": key.id.clone().unwrap_or_default(),
        "from_id": key.participant.clone().or_else(|| m.participant.clone()).unwrap_or_else(|| if mine { String::new() } else { chat.to_owned() }),
        "from_name": m.push_name.clone().unwrap_or_default(), "mine": mine, "at": m.message_timestamp.unwrap_or(0) as i64 * 1000,
        "reactions": reactions, "state": if mine { state_of(m.status.map(|s| s as i32)) } else { None },
    });
    for (k, v) in fields.as_object().into_iter().flatten() {
        d[k] = v.clone();
    }
    Some(d)
}

/// The phone's history: kept, not counted as new. Each chat's unread count is the phone's own.
async fn history(client: &Client, sync: &wa::HistorySync, kind: i32) {
    for p in &sync.pushnames {
        if let (Some(id), Some(name)) = (&p.id, p.pushname.as_deref().filter(|name| !name.is_empty())) {
            say_name(client, parsed([Some(id.clone())]), name, true).await;
        }
    }
    for c in &sync.conversations {
        let Ok(chat) = c.id.parse::<Jid>() else { continue };
        if !ours(&chat) {
            continue;
        }
        let id = chat.to_non_ad().to_string();
        if !chat.is_group() {
            same(client, parsed([Some(id.clone()), c.pn_jid.clone(), c.lid_jid.clone()])).await;
        }
        if AT_LINKING.contains(&kind) {
            let name = c.name.clone().or_else(|| c.display_name.clone()).unwrap_or_default();
            say(json!({
                "event": "chat", "id": id, "name": name, "kind": kind_of(&id), "unread": c.unread_count.unwrap_or(0),
                "marked": c.marked_as_unread.unwrap_or(false), "pinned": c.pinned.unwrap_or(0) > 0,
                "archived": c.archived.unwrap_or(false), "muted_until": c.mute_end_time.unwrap_or(0) as i64,
                "disappears": c.ephemeral_expiration.unwrap_or(0),
            }));
        }
        let mut messages: Vec<&wa::WebMessageInfo> = c.messages.iter().filter_map(|m| m.message.as_option()).collect();
        messages.sort_by_key(|m| m.message_timestamp.unwrap_or(0));
        let lines: Vec<Value> = messages.iter().filter_map(|m| past(&id, m)).collect();
        // The better copy of a picture may come before the picture it is a copy of.
        let (better, plain): (Vec<_>, Vec<_>) = lines.into_iter().partition(|line| line["event"] == "better");
        plain.into_iter().chain(better).for_each(say);
        if !AT_LINKING.contains(&kind) {
            // What was asked for came, though it may be nothing.
            say(json!({ "event": "older", "chat": id, "came": messages.len() }));
        }
    }
}

/// What every message says of itself: its chat, who wrote it and when, and whether it waited for Orither to connect.
fn told(info: &MessageInfo) -> Value {
    let s = &info.source;
    let chat = s.chat.to_non_ad().to_string();
    json!({
        "event": "message", "chat": chat, "kind": kind_of(&chat), "id": info.id.to_string(),
        "from_id": s.sender.to_non_ad().to_string(), "from_name": info.push_name.to_string(), "mine": s.is_from_me,
        "at": info.timestamp.as_millis(), "offline": info.is_offline, "state": if s.is_from_me { Some("sent") } else { None },
    })
}

/// A message as it comes: a reaction, a vote, an edit or a deletion of another, or one to show.
pub async fn message(ctx: &MessageContext) {
    let s = &ctx.info.source;
    if !ours(&s.chat) {
        return;
    }
    people(&ctx.client, s).await;
    if let Some(line) = line(&ctx.message, &ctx.info) {
        say(line);
    }
}

fn line(message: &wa::Message, info: &MessageInfo) -> Option<Value> {
    let s = &info.source;
    let (chat, from) = (s.chat.to_non_ad().to_string(), s.sender.to_non_ad().to_string());
    let base = message.get_base_message();
    if let Some(r) = base.reaction_message.as_option() {
        let target = r.key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
        return Some(json!({ "event": "reaction", "chat": chat, "id": target, "from_id": from, "mine": s.is_from_me, "emoji": r.text.clone().unwrap_or_default() }));
    }
    // A vote in a poll, encrypted for the poll's own key: Orither has the poll, and gives it back to read the vote.
    if let Some(p) = base.poll_update_message.as_option() {
        let (poll, vote) = (p.poll_creation_message_key.as_option().and_then(|k| k.id.clone())?, p.vote.as_option()?);
        return Some(json!({
            "event": "vote", "chat": chat, "id": poll, "voter": from, "mine": s.is_from_me,
            "payload": b64(vote.enc_payload.as_deref()?), "iv": b64(vote.enc_iv.as_deref()?),
        }));
    }
    if let Some(p) = base.protocol_message.as_option() {
        let target = p.key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
        return match p.r#type.map(|t| t as i32) {
            Some(0) => Some(json!({ "event": "deleted", "chat": chat, "id": target })),
            // Whether new messages in this chat disappear, and after how many seconds.
            Some(3) => Some(json!({ "event": "chat_state", "id": chat, "disappears": p.ephemeral_expiration.unwrap_or(0) })),
            Some(14) => {
                let mut d = describe(p.edited_message.as_option()?);
                (d["event"], d["chat"], d["id"]) = (json!("edit"), json!(chat), json!(target));
                Some(d)
            }
            _ => None,
        };
    }
    let mut d = match part(message) {
        Some(Part::Folded) => return None,
        Some(Part::Better(id)) => {
            let d = describe(message);
            return Some(json!({ "event": "better", "chat": chat, "id": id, "media": d["media"], "raw": d["raw"] }));
        }
        _ => describe(message),
    };
    if !shown(&d) {
        return None;
    }
    for (k, v) in told(info).as_object().into_iter().flatten() {
        d[k] = v.clone();
    }
    Some(d)
}

/// A receipt: people got, read or played the person's own messages, or the person read theirs on another device.
/// The library says which: a read of the person's own is always one of the `Self` kinds, whichever way WhatsApp
/// wrote it, and names the chat it was read in.
fn receipt(r: &whatsapp_rust::types::events::Receipt) -> Option<Value> {
    let ids: Vec<String> = r.message_ids.iter().map(|i| i.to_string()).collect();
    let (chat, from) = (r.source.chat.to_non_ad().to_string(), r.source.sender.to_non_ad().to_string());
    let state = match &r.r#type {
        ReceiptType::ReadSelf => return Some(json!({ "event": "read_elsewhere", "chat": chat, "ids": ids, "at": r.timestamp.as_millis() })),
        ReceiptType::PlayedSelf => return Some(json!({ "event": "played", "chat": chat, "ids": ids })),
        // Reached a device nobody is looking at: reached all the same.
        ReceiptType::Delivered | ReceiptType::Inactive if !r.source.is_from_me => "delivered",
        ReceiptType::Read if !r.source.is_from_me => "read",
        ReceiptType::Played if !r.source.is_from_me => "played",
        _ => return None,
    };
    Some(json!({ "event": "receipt", "chat": chat, "ids": ids, "from_id": from, "state": state }))
}

fn group(g: &whatsapp_rust::GroupMetadata) -> Value {
    let id = |jid: &Jid| jid.to_non_ad().to_string();
    let members: Vec<Value> = g
        .participants
        .iter()
        .map(|p| json!({ "id": id(&p.jid), "ids": [Some(id(&p.jid)), p.phone_number.as_ref().map(id), p.lid.as_ref().map(id)], "admin": format!("{:?}", p.participant_type) != "Member" }))
        .collect();
    let kind = if g.is_parent_group { "community" } else { "group" };
    json!({ "event": "chat", "id": id(&g.id), "name": g.subject, "kind": kind, "about": g.description.clone().unwrap_or_default(), "members": members, "announcements": g.is_announcement })
}

/// A group's name, description and members, asked of WhatsApp and said.
pub async fn say_group(client: &Client, id: &Jid) -> Result<(), String> {
    say(group(&client.groups().fetch_metadata(id).await.map_err(|e| e.to_string())?));
    Ok(())
}

/// Every group the person is in, with its name and members: asked at each connection.
async fn groups(client: &Client) {
    let Ok(all) = client.groups().list_participating().await else { return };
    let ids: Vec<Jid> = all.iter().map(|g| g.id.clone()).collect();
    let Ok(found) = client.groups().fetch_metadata_batch(&ids).await else { return };
    for found in found {
        if let whatsapp_rust::GroupLookupResult::Found(g) = found {
            say(group(&g));
        }
    }
}

/// Whose account it is: "account" as the helper starts, "linked" at each connection.
pub fn account(event: &str, pn: &Jid, name: &str) {
    say(json!({ "event": event, "id": pn.to_non_ad().to_string(), "name": name, "phone": format!("+{}", pn.user) }));
}

fn stopped(why: impl Into<String>) {
    say(json!({ "event": "stopped", "why": why.into() }));
}

pub async fn event(event: &Event, client: &std::sync::Arc<Client>) {
    match event {
        Event::PairSuccess(p) => account("linked", &p.id, &client.push_name()),
        Event::PairingCodeError(e) => stopped(format!("WhatsApp gave no code for this number ({}). Check it, or use the QR code.", e.error)),
        Event::PairingQrCodesExhausted(_) => stopped("The code was not scanned in time."),
        Event::Connected(_) => {
            if let Some(pn) = client.pn() {
                account("linked", &pn, &client.push_name());
                if let Some(lid) = client.lid() {
                    same(client, [pn, lid]).await;
                }
            }
            // Apart from what WhatsApp says meanwhile, which waits for each event before it.
            let client = client.clone();
            tokio::spawn(async move {
                let _ = present(&client).await;
                groups(&client).await;
            });
        }
        // The person's own name goes with it, which a new link learns only after it connected.
        Event::SelfPushNameUpdated(_) => {
            let client = client.clone();
            tokio::spawn(async move { present(&client).await });
        }
        // It connects again by itself.
        Event::Disconnected(_) => say(json!({ "event": "connecting" })),
        Event::LoggedOut(_) => say(json!({ "event": "gone", "why": "Orither was unlinked on your phone, or by WhatsApp. Link it again to go on." })),
        Event::StreamReplaced(_) => stopped("WhatsApp was opened with this link somewhere else."),
        Event::TemporaryBan(b) => stopped(format!("WhatsApp blocked this account for {} hours.", b.expire.as_secs().div_ceil(3600))),
        Event::ClientOutdated(_) => stopped("WhatsApp no longer takes this version of Orither's client. Update Orither, or use WhatsApp Web meanwhile."),
        Event::OfflineSyncCompleted(_) => say(json!({ "event": "caught_up" })),
        Event::HistorySync(h) => {
            if let Some(sync) = h.get() {
                history(client, sync, h.sync_type()).await;
            }
        }
        // One this device could not read: asked for again, it comes later under the same id. A view-once message
        // is never given to linked devices.
        Event::UndecryptableMessage(u) if ours(&u.info.source.chat) && format!("{:?}", u.decrypt_fail_mode) != "Hide" => {
            people(client, &u.info.source).await;
            let mut d = told(&u.info);
            if format!("{:?}", u.unavailable_type) == "ViewOnce" {
                d["elsewhere"] = json!("View once message");
            } else {
                d["unread_yet"] = json!(true);
            }
            say(d);
        }
        // A contact as the person saved it on their phone: the strongest name there is.
        Event::ContactUpdate(c) => {
            let a = &c.action;
            let name = [&a.full_name, &a.first_name, &a.username].into_iter().flatten().find(|name| !name.is_empty());
            if let Some(name) = name {
                let ids = [c.jid.clone()].into_iter().chain(parsed([a.lid_jid.clone(), a.pn_jid.clone()]));
                say_name(client, ids, name, false).await;
            }
        }
        Event::Receipt(r) if ours(&r.source.chat) => {
            people(client, &r.source).await;
            if let Some(line) = receipt(r) {
                say(line);
            }
        }
        Event::ChatPresence(p) if ours(&p.source.chat) => {
            people(client, &p.source).await;
            let state = match p.state {
                ChatActivity::RecordingAudio => "recording",
                ChatActivity::Typing => "typing",
                _ => "paused",
            };
            say(json!({ "event": "typing", "chat": p.source.chat.to_non_ad().to_string(), "from_id": p.source.sender.to_non_ad().to_string(), "state": state }));
        }
        // Online, or last seen: for the chat the person has open.
        Event::Presence(p) => {
            same(client, [p.from.clone()]).await;
            say(json!({ "event": "presence", "id": p.from.to_non_ad().to_string(), "online": p.status == PresenceStatus::Available, "last_seen": p.last_seen.map(|t| t.as_millis()) }));
        }
        Event::PictureUpdate(p) => say(json!({ "event": "picture", "id": p.jid.to_non_ad().to_string() })),
        Event::PinUpdate(p) => state(client, &p.jid, json!({ "pinned": p.action.pinned.unwrap_or(false) })).await,
        Event::ArchiveUpdate(a) => state(client, &a.jid, json!({ "archived": a.action.archived.unwrap_or(false) })).await,
        Event::MuteUpdate(m) => {
            let until = if m.action.muted.unwrap_or(false) { m.action.mute_end_timestamp.unwrap_or(-1) } else { 0 };
            state(client, &m.jid, json!({ "muted_until": until })).await;
        }
        // Marked read, or unread, by hand on another device: read up to the last message it had then.
        Event::MarkChatAsReadUpdate(m) => {
            if m.action.read.unwrap_or(false) {
                same(client, [m.jid.clone()]).await;
                let range = m.action.message_range.as_option().and_then(|r| r.last_message_timestamp);
                let at = range.filter(|at| *at > 0).map_or(m.timestamp.as_millis(), |at| at * 1000);
                say(json!({ "event": "read_elsewhere", "chat": m.jid.to_non_ad().to_string(), "ids": [], "at": at }));
            } else {
                state(client, &m.jid, json!({ "marked": true })).await;
            }
        }
        Event::GroupUpdate(g) => {
            let (client, id) = (client.clone(), g.group_jid.clone());
            tokio::spawn(async move { say_group(&client, &id).await });
        }
        Event::DeleteMessageForMeUpdate(u) => say(json!({ "event": "deleted_for_me", "chat": u.chat_jid.to_non_ad().to_string(), "id": u.message_id.to_string() })),
        Event::DeleteChatUpdate(u) => say(json!({ "event": "cleared", "chat": u.jid.to_non_ad().to_string(), "delete": true })),
        Event::ClearChatUpdate(u) => say(json!({ "event": "cleared", "chat": u.jid.to_non_ad().to_string(), "delete": false })),
        _ => {}
    }
}

/// What the person did with a chat on another device.
async fn state(client: &Client, chat: &Jid, change: Value) {
    if !ours(chat) {
        return;
    }
    same(client, [chat.clone()]).await;
    let mut said = json!({ "event": "chat_state", "id": chat.to_non_ad().to_string() });
    for (k, v) in change.as_object().into_iter().flatten() {
        said[k] = v.clone();
    }
    say(said);
}

/// Tells WhatsApp whether the person is here. While they are not, their phone rings for new messages as usual. Under
/// the guard it is told neither.
pub async fn present(client: &Client) -> Result<(), String> {
    if guard::here().is_some() {
        return Ok(());
    }
    let presence = client.presence();
    let went = if PRESENT.load(Ordering::Relaxed) { presence.set_available().await } else { presence.set_unavailable().await };
    went.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use whatsapp_rust::types::events::Receipt;

    const PHONE: &str = "15550001@s.whatsapp.net";
    const PRIVATE: &str = "777@lid";
    const GROUP: &str = "120363000000000001@g.us";

    fn source(chat: &str, sender: &str, mine: bool) -> MessageSource {
        let (chat, sender): (Jid, Jid) = (chat.parse().unwrap(), sender.parse().unwrap());
        MessageSource { is_group: chat.is_group(), chat, sender, is_from_me: mine, ..Default::default() }
    }

    fn got(source: MessageSource, kind: ReceiptType) -> Option<Value> {
        let at = whatsapp_rust::wacore::time::from_secs(1_700_000_000).unwrap();
        receipt(&Receipt::builder().source(source).message_ids(vec!["M1".into()]).timestamp(at).r#type(kind).offline(false).build())
    }

    #[test]
    fn a_read_on_the_phone_reads_the_chat_and_is_not_a_tick() {
        // The library gives a read of the person's own on the phone as `ReadSelf`, in the chat it was read in.
        let said = got(source(PRIVATE, "15550009:0@s.whatsapp.net", true), ReceiptType::ReadSelf).unwrap();
        assert_eq!(said, json!({ "event": "read_elsewhere", "chat": PRIVATE, "ids": ["M1"], "at": 1_700_000_000_000i64 }));
        // One of their own devices getting a message says nothing of the person written to.
        assert_eq!(got(source(PRIVATE, "15550009:3@s.whatsapp.net", true), ReceiptType::Delivered), None);
    }

    #[test]
    fn a_receipt_names_the_person_and_not_their_device() {
        let said = got(source(GROUP, "777:12@lid", false), ReceiptType::Read).unwrap();
        assert_eq!((&said["event"], &said["from_id"], &said["state"]), (&json!("receipt"), &json!(PRIVATE), &json!("read")));
        assert_eq!(got(source(PHONE, PHONE, false), ReceiptType::Inactive).unwrap()["state"], "delivered");
        assert_eq!(got(source(PHONE, PHONE, false), ReceiptType::Retry), None);
    }

    #[test]
    fn a_message_that_waited_says_so_and_names_the_person_and_not_their_device() {
        let mut info = MessageInfo { source: source(GROUP, "777:12@lid", false), is_offline: true, ..Default::default() };
        info.id = "M2".into();
        let said = line(&wa::Message::text("Tea?"), &info).unwrap();
        assert_eq!((&said["event"], &said["from_id"], &said["offline"], &said["kind"]), (&json!("message"), &json!(PRIVATE), &json!(true), &json!("group")));
    }

    #[test]
    fn votes_name_answers_by_their_hash() {
        let mut poll = wa::message::PollCreationMessage::default();
        poll.options = ["Soup", "Salad"]
            .iter()
            .map(|name| {
                let mut option = wa::message::poll_creation_message::Option::default();
                option.option_name = Some((*name).into());
                option
            })
            .collect();
        assert_eq!(chosen(&poll, &[sha2::Sha256::digest(b"Salad").to_vec()]), ["Salad"]);
        assert!(chosen(&poll, &[]).is_empty());
    }

    #[test]
    fn statuses_and_channels_are_not_ours() {
        let ours = |id: &str| super::ours(&id.parse().unwrap());
        assert!(ours(PHONE) && ours(PRIVATE) && ours(GROUP));
        assert!(!ours("status@broadcast") && !ours("1@newsletter"));
    }
}
