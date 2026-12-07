//! What Orither keeps of the WhatsApp account its own client is linked to: the
//! chats, their messages and the names of the people in them, as the helper
//! tells of them. WhatsApp sends a chat's history once, at linking, and new
//! messages after that; it gives no older history on demand, so what came is
//! kept, in `chats.json` and one file of messages for each chat.
//!
//! Names follow WhatsApp's own apps: a chat is named by what it says of itself
//! (a group's name), or by the person as the phone's address book has them,
//! matched by both of a person's ids (their number's, and the private one,
//! `…@lid`, WhatsApp names most chats by now). The name someone gave
//! themselves only stands in where there is no other, and a number where there
//! is not even that.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The most messages kept for one chat. Older ones go.
const KEPT: usize = 2_000;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Me {
    pub id: String,
    pub name: String,
    pub phone: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Member {
    pub id: String,
    #[serde(default)]
    pub admin: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    /// What it says of itself: a group's name, or a contact's from the history.
    #[serde(default)]
    pub name: String,
    /// "direct" or "group".
    pub kind: String,
    #[serde(default)]
    pub unread: u32,
    /// Marked unread on the phone.
    #[serde(default)]
    pub marked: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    /// Muted until then, in milliseconds; -1 for ever, 0 not muted.
    #[serde(default)]
    pub muted_until: i64,
    #[serde(default)]
    pub members: Vec<Member>,
    /// When its newest message came, for the order of the list.
    #[serde(default)]
    pub at: i64,
    /// Its newest message, as the list shows it.
    #[serde(default)]
    pub last: Option<Value>,
    /// The messages from others counted unread since it was last read here, by
    /// id and sender: what read receipts are sent for.
    #[serde(default)]
    pub waiting: Vec<(String, String)>,
}

impl Chat {
    pub fn muted(&self, now: i64) -> bool {
        self.muted_until == -1 || self.muted_until > now
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Reaction {
    pub from_id: String,
    #[serde(default)]
    pub mine: bool,
    pub emoji: String,
}

/// One message.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Line {
    pub id: String,
    #[serde(default)]
    pub from_id: String,
    #[serde(default)]
    pub from_name: String,
    #[serde(default)]
    pub mine: bool,
    #[serde(default)]
    pub text: String,
    pub at: i64,
    /// What it carries: a picture, a voice message, a sticker, a file…
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Value>,
    /// The message it answers: its id, who wrote it, its words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<Reaction>,
    /// For the person's own: sent, delivered, read or played.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default)]
    pub forwarded: bool,
    #[serde(default)]
    pub edited: bool,
    #[serde(default)]
    pub deleted: bool,
    /// The message itself, encoded, as the helper gave it: what it needs to
    /// fetch the message's file or to answer it. Never shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
}

impl Line {
    pub fn from_event(v: &Value) -> Self {
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        let some = |key: &str| Some(v[key].clone()).filter(|value| !value.is_null());
        let reactions = v["reactions"].as_array().into_iter().flatten().filter_map(|r| {
            let emoji = r["emoji"].as_str().filter(|emoji| !emoji.is_empty())?;
            Some(Reaction {
                from_id: r["from_id"].as_str().unwrap_or_default().into(),
                mine: r["mine"] == true,
                emoji: emoji.into(),
            })
        });
        Self {
            id: text("id"),
            from_id: text("from_id"),
            from_name: text("from_name"),
            mine: v["mine"] == true,
            text: text("text"),
            at: v["at"].as_i64().unwrap_or_default(),
            media: some("media"),
            quote: some("quote"),
            reactions: reactions.collect(),
            state: v["state"].as_str().map(str::to_owned),
            forwarded: v["forwarded"] == true,
            edited: false,
            deleted: false,
            raw: v["raw"].as_str().map(str::to_owned),
        }
    }

    pub fn kind(&self) -> Option<&str> {
        self.media.as_ref().and_then(|media| media["kind"].as_str())
    }

    /// What it says, in words, for a notification: its text, or what it carries.
    pub fn said(&self) -> String {
        if self.deleted {
            return "This message was deleted".into();
        }
        let carries = match self.kind() {
            Some("image") => "Photo",
            Some("video") => "Video",
            Some("gif") => "GIF",
            Some("voice") => "Voice message",
            Some("audio") => "Audio",
            Some("sticker") => "Sticker",
            Some("location") => "Location",
            Some("contact") => "Contact",
            Some("poll") => "Poll",
            Some("document") => "Document",
            _ => "",
        };
        match (carries, self.text.trim()) {
            ("", text) => text.to_owned(),
            (carries, "") if carries == "Document" => {
                self.media.as_ref().and_then(|media| media["name"].as_str()).unwrap_or(carries).to_owned()
            }
            (carries, "") => carries.to_owned(),
            (carries, text) => format!("{carries}: {text}"),
        }
    }

    fn rank(state: Option<&str>) -> u8 {
        match state {
            Some("sent") => 1,
            Some("delivered") => 2,
            Some("read") => 3,
            Some("played") => 4,
            _ => 0,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Name {
    name: String,
    /// One someone gave themselves, not the address book's.
    #[serde(default)]
    weak: bool,
}

/// What came of an event.
#[derive(Default, Debug, PartialEq)]
pub struct Applied {
    /// The chats that changed.
    pub changed: Vec<String>,
    /// A new message from someone else, to tell of: its chat and its id.
    pub new: Option<(String, String)>,
    /// A chat read elsewhere, whose notification goes.
    pub read: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    me: Option<Me>,
    #[serde(default)]
    chats: Vec<Chat>,
    #[serde(default)]
    names: HashMap<String, Name>,
    #[serde(default)]
    others: HashMap<String, Vec<String>>,
}

pub struct Store {
    folder: PathBuf,
    pub me: Option<Me>,
    chats: HashMap<String, Chat>,
    names: HashMap<String, Name>,
    /// Each id a person goes by, with their others.
    others: HashMap<String, Vec<String>>,
    /// The messages of the chats read so far, oldest first.
    lines: HashMap<String, Vec<Line>>,
    dirty: bool,
    dirty_lines: HashSet<String>,
}

/// A file name for a chat's messages.
fn file_for(chat: &str) -> String {
    format!("{}.json", &blake3::hash(chat.as_bytes()).to_hex()[..20])
}

/// Writes whole or not at all.
fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let part = path.with_extension("part");
    fs::write(&part, bytes)?;
    fs::rename(part, path)
}

/// The number in a person's id, as "+15550003".
pub fn number_of(id: &str) -> Option<String> {
    let (user, server) = id.split_once('@')?;
    let user = user.split(':').next().unwrap_or(user);
    (server == "s.whatsapp.net" && !user.is_empty() && user.bytes().all(|b| b.is_ascii_digit()))
        .then(|| format!("+{user}"))
}

/// Whether a chat is one Orither's client shows: people and groups, not
/// statuses, channels or a community itself.
fn shown(id: &str, kind: &str) -> bool {
    !id.is_empty()
        && !id.ends_with("@broadcast")
        && !id.ends_with("@newsletter")
        && !matches!(kind, "community" | "channel")
}

impl Store {
    /// What was kept in `folder`, or nothing yet.
    pub fn open(folder: PathBuf) -> Self {
        let kept: Kept = fs::read(folder.join("chats.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            folder,
            me: kept.me,
            chats: kept.chats.into_iter().map(|chat| (chat.id.clone(), chat)).collect(),
            names: kept.names,
            others: kept.others,
            lines: HashMap::new(),
            dirty: false,
            dirty_lines: HashSet::new(),
        }
    }

    pub fn linked(&self) -> bool {
        self.me.is_some()
    }

    pub fn set_me(&mut self, me: Me) {
        self.me = Some(me);
        self.dirty = true;
    }

    /// Forgets everything, as when Orither is unlinked.
    pub fn clear(&mut self) {
        *self = Self::open_empty(self.folder.clone());
    }

    fn open_empty(folder: PathBuf) -> Self {
        Self {
            folder,
            me: None,
            chats: HashMap::new(),
            names: HashMap::new(),
            others: HashMap::new(),
            lines: HashMap::new(),
            dirty: false,
            dirty_lines: HashSet::new(),
        }
    }

    #[cfg(test)]
    pub fn is_dirty(&self) -> bool {
        self.dirty || !self.dirty_lines.is_empty()
    }

    /// Writes what changed.
    pub fn flush(&mut self) {
        if self.dirty {
            let kept = Kept {
                me: self.me.clone(),
                chats: self.chats.values().cloned().collect(),
                names: self.names.clone(),
                others: self.others.clone(),
            };
            match serde_json::to_vec(&kept)
                .map_err(std::io::Error::other)
                .and_then(|bytes| write(&self.folder.join("chats.json"), &bytes))
            {
                Ok(()) => self.dirty = false,
                Err(err) => tracing::warn!("keeping WhatsApp's chats: {err}"),
            }
        }
        for chat in std::mem::take(&mut self.dirty_lines) {
            let Some(lines) = self.lines.get(&chat) else { continue };
            let path = self.folder.join("messages").join(file_for(&chat));
            let written =
                serde_json::to_vec(lines).map_err(std::io::Error::other).and_then(|bytes| write(&path, &bytes));
            if let Err(err) = written {
                tracing::warn!("keeping a WhatsApp chat's messages: {err}");
                self.dirty_lines.insert(chat);
            }
        }
    }

    /// The chat an id names here: the one kept under it, or under another id of
    /// the same person.
    pub fn resolve(&self, id: &str) -> String {
        if self.chats.contains_key(id) {
            return id.to_owned();
        }
        self.others
            .get(id)
            .into_iter()
            .flatten()
            .find(|other| self.chats.contains_key(*other))
            .cloned()
            .unwrap_or_else(|| id.to_owned())
    }

    pub fn chat(&self, id: &str) -> Option<&Chat> {
        self.chats.get(&self.resolve(id))
    }

    /// A person's name: the address book's, by any of their ids, else the one
    /// they gave themselves.
    fn person(&self, id: &str) -> Option<(&str, bool)> {
        let ids = std::iter::once(id).chain(self.others.get(id).into_iter().flatten().map(String::as_str));
        let mut weak = None;
        for id in ids {
            match self.names.get(id) {
                Some(name) if !name.weak => return Some((&name.name, false)),
                Some(name) if weak.is_none() => weak = Some(name.name.as_str()),
                _ => {}
            }
        }
        weak.map(|name| (name, true))
    }

    /// What a chat is called.
    pub fn title(&self, chat: &Chat) -> String {
        if chat.kind == "group" {
            return if chat.name.is_empty() { "Group".into() } else { chat.name.clone() };
        }
        match self.person(&chat.id) {
            Some((name, false)) => name.to_owned(),
            _ if !chat.name.is_empty() => chat.name.clone(),
            Some((name, true)) => name.to_owned(),
            None => self.number(&chat.id).unwrap_or_else(|| "Not in your contacts".into()),
        }
    }

    /// The number of the person an id names, by any of their ids.
    fn number(&self, id: &str) -> Option<String> {
        number_of(id).or_else(|| self.others.get(id).into_iter().flatten().find_map(|other| number_of(other)))
    }

    /// Who wrote a message, as a group shows it.
    pub fn sender(&self, line: &Line) -> String {
        if line.mine {
            return "You".into();
        }
        match self.person(&line.from_id) {
            Some((name, false)) => name.to_owned(),
            _ if !line.from_name.is_empty() => line.from_name.clone(),
            Some((name, true)) => name.to_owned(),
            None => self.number(&line.from_id).unwrap_or_else(|| "Someone".into()),
        }
    }

    /// A chat's messages, read from their file the first time.
    fn lines_mut(&mut self, chat: &str) -> &mut Vec<Line> {
        let folder = self.folder.clone();
        self.lines.entry(chat.to_owned()).or_insert_with(|| {
            fs::read(folder.join("messages").join(file_for(chat)))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default()
        })
    }

    pub fn lines(&mut self, chat: &str) -> &[Line] {
        let chat = self.resolve(chat);
        self.lines_mut(&chat)
    }

    pub fn line(&mut self, chat: &str, id: &str) -> Option<Line> {
        self.lines(chat).iter().rev().find(|line| line.id == id).cloned()
    }

    fn touch_lines(&mut self, chat: &str) {
        self.dirty_lines.insert(chat.to_owned());
    }

    fn chat_mut(&mut self, id: &str) -> Option<&mut Chat> {
        let id = self.resolve(id);
        self.chats.get_mut(&id)
    }

    /// A message in its place, by time; one already kept is replaced, keeping
    /// what was heard of it since.
    fn put(&mut self, chat: &str, mut line: Line) -> bool {
        let lines = self.lines_mut(chat);
        let fresh = match lines.iter().position(|kept| kept.id == line.id) {
            Some(at) => {
                let kept = lines.remove(at);
                if line.reactions.is_empty() {
                    line.reactions = kept.reactions;
                }
                if Line::rank(kept.state.as_deref()) > Line::rank(line.state.as_deref()) {
                    line.state = kept.state;
                }
                line.edited |= kept.edited;
                line.deleted |= kept.deleted;
                false
            }
            None => true,
        };
        let at = lines.partition_point(|kept| kept.at <= line.at);
        lines.insert(at, line);
        if lines.len() > KEPT {
            lines.drain(..lines.len() - KEPT);
        }
        self.touch_lines(chat);
        self.refresh_last(chat);
        fresh
    }

    /// The chat's newest message, as the list shows it.
    fn refresh_last(&mut self, chat: &str) {
        let newest = self.lines.get(chat).and_then(|lines| lines.last()).cloned();
        let sender = newest.as_ref().map(|line| self.sender(line));
        let Some(kept) = self.chats.get_mut(chat) else { return };
        match newest {
            Some(line) => {
                kept.at = kept.at.max(line.at);
                kept.last = Some(json!({
                    "id": line.id, "text": if line.deleted { String::new() } else { line.text.clone() }, "at": line.at, "mine": line.mine,
                    "state": line.state, "kind": line.kind(), "name": line.media.as_ref().and_then(|m| m["name"].as_str()),
                    "from": sender, "deleted": line.deleted,
                }));
            }
            None => kept.last = None,
        }
        self.dirty = true;
    }

    /// The person's own message, as the helper sent it.
    pub fn add_mine(&mut self, chat: &str, line: Line) {
        let chat = self.resolve(chat);
        self.put(&chat, line);
    }

    /// The chat read here: its count goes, and what to send read receipts for
    /// is handed back, newest last. `None`: nothing was unread.
    pub fn mark_read(&mut self, chat: &str) -> Option<Vec<(String, String)>> {
        let id = self.resolve(chat);
        let kept = self.chats.get(&id)?;
        if kept.unread == 0 && !kept.marked && kept.waiting.is_empty() {
            return None;
        }
        let mut waiting = kept.waiting.clone();
        let unread = kept.unread as usize;
        // A count from WhatsApp's history names no messages: its newest from others.
        if waiting.len() < unread {
            let known: HashSet<String> = waiting.iter().map(|(id, _)| id.clone()).collect();
            let more: Vec<(String, String)> = self
                .lines_mut(&id)
                .iter()
                .rev()
                .filter(|line| !line.mine && !line.deleted && !known.contains(&line.id))
                .take(unread - waiting.len())
                .map(|line| (line.id.clone(), line.from_id.clone()))
                .collect();
            waiting.extend(more.into_iter().rev());
        }
        if let Some(kept) = self.chats.get_mut(&id) {
            kept.unread = 0;
            kept.marked = false;
            kept.waiting.clear();
        }
        self.dirty = true;
        Some(waiting)
    }

    fn name(&mut self, ids: &[String], name: &str, weak: bool) -> Vec<String> {
        for id in ids {
            let stronger = self.names.get(id).is_some_and(|kept| !kept.weak);
            if !(weak && stronger) {
                self.names.insert(id.clone(), Name { name: name.to_owned(), weak });
            }
            if ids.len() > 1 {
                let others = self.others.entry(id.clone()).or_default();
                for other in ids.iter().filter(|other| *other != id) {
                    if !others.contains(other) {
                        others.push(other.clone());
                    }
                }
            }
        }
        self.dirty = true;
        let mut changed: Vec<String> =
            ids.iter().map(|id| self.resolve(id)).filter(|id| self.chats.contains_key(id)).collect();
        changed.dedup();
        changed
    }

    /// Takes in what the helper said. Events about calls, statuses, channels,
    /// polls and the like are left to WhatsApp's own apps for now.
    pub fn apply(&mut self, v: &Value) -> Applied {
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        let mut applied = Applied::default();
        match v["event"].as_str().unwrap_or_default() {
            "name" => {
                let ids: Vec<String> = v["ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
                    .collect();
                let name = text("name");
                if !ids.is_empty() && !name.trim().is_empty() {
                    applied.changed = self.name(&ids, name.trim(), v["weak"] == true);
                }
            }
            "chat" => {
                let (id, kind) = (text("id"), text("kind"));
                if !shown(&id, &kind) {
                    return applied;
                }
                let id = self.resolve(&id);
                let chat = self.chats.entry(id.clone()).or_insert_with(|| Chat {
                    id: id.clone(),
                    kind: kind.clone(),
                    ..Chat::default()
                });
                if !kind.is_empty() {
                    chat.kind = kind;
                }
                if let Some(name) = v["name"].as_str().map(str::trim).filter(|name| !name.is_empty()) {
                    chat.name = name.to_owned();
                }
                set_states(chat, v);
                if let Some(unread) = v["unread"].as_u64() {
                    chat.unread = u32::try_from(unread).unwrap_or(u32::MAX);
                }
                if let Some(members) = v["members"].as_array() {
                    chat.members = members
                        .iter()
                        .filter_map(|m| Some(Member { id: m["id"].as_str()?.to_owned(), admin: m["admin"] == true }))
                        .collect();
                }
                self.dirty = true;
                applied.changed.push(id);
            }
            "chat_state" => {
                if let Some(chat) = self.chat_mut(&text("id")) {
                    set_states(chat, v);
                    if v["marked"] == true {
                        chat.marked = true;
                    }
                    applied.changed.push(chat.id.clone());
                    self.dirty = true;
                }
            }
            "message" => {
                let (chat, kind) = (text("chat"), text("kind"));
                if !shown(&chat, &kind) {
                    return applied;
                }
                let chat = self.resolve(&chat);
                let line = Line::from_event(v);
                if line.id.is_empty() {
                    return applied;
                }
                let kind = if kind.is_empty() { "direct".to_owned() } else { kind };
                self.chats.entry(chat.clone()).or_insert_with(|| Chat { id: chat.clone(), kind, ..Chat::default() });
                // A sender's own name stands in for a chat, or a person, with no other.
                if !line.mine
                    && !line.from_name.is_empty()
                    && !line.from_id.is_empty()
                    && !self.names.contains_key(&line.from_id)
                {
                    self.names.insert(line.from_id.clone(), Name { name: line.from_name.clone(), weak: true });
                }
                let (old, mine, id, from) = (v["old"] == true, line.mine, line.id.clone(), line.from_id.clone());
                let fresh = self.put(&chat, line);
                if fresh && !old {
                    let kept = self.chats.get_mut(&chat).expect("made above");
                    if mine {
                        // Written on another of the person's devices: read there.
                        kept.unread = 0;
                        kept.marked = false;
                        kept.waiting.clear();
                        applied.read = Some(chat.clone());
                    } else {
                        kept.unread = kept.unread.saturating_add(1);
                        kept.waiting.push((id.clone(), from));
                        applied.new = Some((chat.clone(), id));
                    }
                }
                self.dirty = true;
                applied.changed.push(chat);
            }
            "reaction" => {
                let chat = self.resolve(&text("chat"));
                let (target, from, mine, emoji) = (text("id"), text("from_id"), v["mine"] == true, text("emoji"));
                let lines = self.lines_mut(&chat);
                if let Some(line) = lines.iter_mut().rev().find(|line| line.id == target) {
                    line.reactions.retain(|r| if mine { !r.mine } else { r.from_id != from || r.mine });
                    if !emoji.is_empty() {
                        line.reactions.push(Reaction { from_id: from, mine, emoji });
                    }
                    self.touch_lines(&chat);
                    applied.changed.push(chat);
                }
            }
            "edit" => {
                let chat = self.resolve(&text("chat"));
                let (target, words) = (text("id"), text("text"));
                if let Some(line) = self.lines_mut(&chat).iter_mut().rev().find(|line| line.id == target) {
                    line.text = words;
                    line.edited = true;
                    self.touch_lines(&chat);
                    self.refresh_last(&chat);
                    applied.changed.push(chat);
                }
            }
            "deleted" => {
                let chat = self.resolve(&text("chat"));
                let target = text("id");
                if let Some(line) = self.lines_mut(&chat).iter_mut().rev().find(|line| line.id == target) {
                    line.deleted = true;
                    line.text.clear();
                    line.media = None;
                    line.quote = None;
                    line.raw = None;
                    self.touch_lines(&chat);
                    self.refresh_last(&chat);
                    applied.changed.push(chat);
                }
            }
            "deleted_for_me" => {
                let chat = self.resolve(&text("chat"));
                let target = text("id");
                let lines = self.lines_mut(&chat);
                let before = lines.len();
                lines.retain(|line| line.id != target);
                if lines.len() != before {
                    self.touch_lines(&chat);
                    self.refresh_last(&chat);
                    applied.changed.push(chat);
                }
            }
            "receipt" => {
                let chat = self.resolve(&text("chat"));
                if !self.chats.contains_key(&chat) {
                    return applied;
                }
                let ids: HashSet<&str> = v["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                let state = text("state");
                let mut any = false;
                for line in self.lines_mut(&chat).iter_mut().filter(|line| line.mine && ids.contains(line.id.as_str()))
                {
                    if Line::rank(Some(&state)) > Line::rank(line.state.as_deref()) {
                        line.state = Some(state.clone());
                        any = true;
                    }
                }
                if any {
                    self.touch_lines(&chat);
                    self.refresh_last(&chat);
                    applied.changed.push(chat);
                }
            }
            "read_elsewhere" => {
                if let Some(chat) = self.chat_mut(&text("chat")) {
                    chat.unread = 0;
                    chat.marked = false;
                    chat.waiting.clear();
                    let id = chat.id.clone();
                    self.dirty = true;
                    applied.read = Some(id.clone());
                    applied.changed.push(id);
                }
            }
            "cleared" => {
                let chat = self.resolve(&text("chat"));
                if self.chats.contains_key(&chat) {
                    self.lines.insert(chat.clone(), Vec::new());
                    self.touch_lines(&chat);
                    if v["delete"] == true {
                        self.chats.remove(&chat);
                    } else {
                        self.refresh_last(&chat);
                    }
                    self.dirty = true;
                    applied.changed.push(chat);
                }
            }
            _ => {}
        }
        applied
    }

    /// The chats, as the list shows them: pinned first, then the newest.
    pub fn list(&self, now: i64) -> Vec<Value> {
        let mut chats: Vec<&Chat> = self.chats.values().collect();
        chats.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.at.cmp(&a.at)).then(a.id.cmp(&b.id)));
        chats
            .into_iter()
            .map(|chat| {
                json!({
                    "id": chat.id, "title": self.title(chat), "kind": chat.kind, "unread": chat.unread, "marked": chat.marked,
                    "pinned": chat.pinned, "archived": chat.archived, "muted": chat.muted(now), "at": chat.at, "last": chat.last,
                    "number": if chat.kind == "group" { None } else { self.number(&chat.id) }, "members": chat.members.len(),
                })
            })
            .collect()
    }

    /// A chat's messages as the conversation shows them: the newest `count`,
    /// or those before `before`.
    pub fn view(&mut self, chat: &str, before: Option<&str>, count: usize) -> Vec<Value> {
        let chat = self.resolve(chat);
        let lines = self.lines_mut(&chat).clone();
        let end = before.and_then(|before| lines.iter().position(|line| line.id == before)).unwrap_or(lines.len());
        let start = end.saturating_sub(count);
        lines[start..end]
            .iter()
            .map(|line| {
                let quote = line.quote.as_ref().map(|quote| {
                    let id = quote["id"].as_str().unwrap_or_default();
                    let answered = lines.iter().rev().find(|other| other.id == id);
                    let from_id = quote["from_id"].as_str().unwrap_or_default();
                    let mine = answered.map_or(self.me.as_ref().is_some_and(|me| me.id == from_id), |other| other.mine);
                    let from = match answered {
                        Some(other) => self.sender(other),
                        None if mine => "You".into(),
                        None => self.sender(&Line { from_id: from_id.into(), ..Line::default() }),
                    };
                    let words = answered.map_or_else(|| quote["text"].as_str().unwrap_or_default().to_owned(), Line::said);
                    json!({ "id": id, "from": from, "mine": mine, "text": words, "kind": answered.and_then(Line::kind) })
                });
                let reactions: Vec<Value> = line.reactions.iter().map(|r| json!({ "emoji": r.emoji, "mine": r.mine })).collect();
                json!({
                    "id": line.id, "from": self.sender(line), "from_id": line.from_id, "mine": line.mine, "text": line.text, "at": line.at,
                    "media": line.media, "quote": quote, "reactions": reactions, "state": line.state, "forwarded": line.forwarded,
                    "edited": line.edited, "deleted": line.deleted,
                })
            })
            .collect()
    }

    /// The chat a notification from the phone is about: by its id, or by its title.
    pub fn find(&self, id: Option<&str>, title: &str, same: impl Fn(&str, &str) -> bool) -> Option<String> {
        if let Some(id) = id.filter(|id| !id.is_empty()) {
            let resolved = self.resolve(id);
            if self.chats.contains_key(&resolved) {
                return Some(resolved);
            }
        }
        let mut chats: Vec<&Chat> = self.chats.values().collect();
        chats.sort_by_key(|chat| std::cmp::Reverse(chat.at));
        chats.into_iter().find(|chat| same(title, &self.title(chat))).map(|chat| chat.id.clone())
    }

    pub fn total_unread(&self) -> u32 {
        self.chats.values().filter(|chat| !chat.archived && (chat.unread > 0 || chat.marked)).count() as u32
    }
}

/// Pinned, archived and muted, where the event says.
fn set_states(chat: &mut Chat, v: &Value) {
    if let Some(pinned) = v["pinned"].as_bool() {
        chat.pinned = pinned;
    }
    if let Some(archived) = v["archived"].as_bool() {
        chat.archived = archived;
    }
    // WhatsApp says when in seconds, -1 for ever.
    if let Some(until) = v["muted_until"].as_i64() {
        chat.muted_until = if until > 0 && until < 100_000_000_000 { until * 1000 } else { until };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> (Store, PathBuf) {
        let folder = std::env::temp_dir().join(format!("orither-wa-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        (Store::open(folder.clone()), folder)
    }

    fn message(chat: &str, id: &str, from: &str, text: &str, at: i64, old: bool) -> Value {
        json!({ "event": "message", "chat": chat, "kind": "direct", "id": id, "from_id": from, "from_name": "", "mine": false, "text": text, "at": at, "old": old })
    }

    #[test]
    fn names_follow_the_address_book_by_both_ids() {
        let (mut s, _) = store("names");
        s.apply(&json!({ "event": "chat", "id": "999@lid", "name": "", "kind": "direct", "unread": 3 }));
        // A name someone gave themselves only fills in.
        s.apply(&json!({ "event": "name", "ids": ["999@lid"], "name": "Mazza", "weak": true }));
        assert_eq!(s.list(0)[0]["title"], "Mazza");
        // The address book names the person by their number and their private id.
        let applied =
            s.apply(&json!({ "event": "name", "ids": ["15550003@s.whatsapp.net", "999@lid"], "name": "Mary" }));
        assert_eq!(applied.changed, vec!["999@lid".to_owned()]);
        s.apply(&json!({ "event": "name", "ids": ["999@lid"], "name": "Mazza again", "weak": true }));
        let listed = s.list(0);
        assert_eq!(listed[0]["title"], "Mary");
        assert_eq!(listed[0]["number"], "+15550003");
        // A message under the other id lands in the same chat.
        s.apply(&message("15550003@s.whatsapp.net", "x1", "15550003@s.whatsapp.net", "Hi", 5, false));
        assert_eq!(s.list(0).len(), 1);
        assert_eq!(s.list(0)[0]["unread"], 4);
        // Nobody named: the number, or not even that.
        s.apply(&json!({ "event": "chat", "id": "15550009@s.whatsapp.net", "kind": "direct" }));
        s.apply(&json!({ "event": "chat", "id": "123@lid", "kind": "direct" }));
        let titles: Vec<String> = s.list(0).iter().map(|chat| chat["title"].as_str().unwrap().to_owned()).collect();
        assert!(
            titles.contains(&"+15550009".to_owned()) && titles.contains(&"Not in your contacts".to_owned()),
            "{titles:?}"
        );
    }

    #[test]
    fn history_is_kept_not_counted_and_new_messages_are() {
        let (mut s, _) = store("count");
        let applied = s.apply(&message("1@s.whatsapp.net", "h1", "1@s.whatsapp.net", "old", 1, true));
        assert_eq!(applied.new, None);
        assert_eq!(s.list(0)[0]["unread"], 0);
        let applied = s.apply(&message("1@s.whatsapp.net", "n1", "1@s.whatsapp.net", "new", 2, false));
        assert_eq!(applied.new, Some(("1@s.whatsapp.net".into(), "n1".into())));
        // The same message twice counts once.
        assert_eq!(s.apply(&message("1@s.whatsapp.net", "n1", "1@s.whatsapp.net", "new", 2, false)).new, None);
        assert_eq!(s.list(0)[0]["unread"], 1);
        assert_eq!(s.list(0)[0]["last"]["text"], "new");
        assert_eq!(s.mark_read("1@s.whatsapp.net"), Some(vec![("n1".into(), "1@s.whatsapp.net".into())]));
        assert_eq!(s.list(0)[0]["unread"], 0);
        assert_eq!(s.mark_read("1@s.whatsapp.net"), None);
    }

    #[test]
    fn a_count_from_history_reads_the_newest_messages() {
        let (mut s, _) = store("history-count");
        s.apply(&json!({ "event": "chat", "id": "1@s.whatsapp.net", "kind": "direct", "unread": 2 }));
        for (id, at) in [("a", 1), ("b", 2), ("c", 3)] {
            s.apply(&message("1@s.whatsapp.net", id, "1@s.whatsapp.net", id, at, true));
        }
        let read: Vec<String> = s.mark_read("1@s.whatsapp.net").unwrap().into_iter().map(|(id, _)| id).collect();
        assert_eq!(read, ["b", "c"]);
    }

    #[test]
    fn written_on_the_phone_or_read_there_is_read_here() {
        let (mut s, _) = store("elsewhere");
        s.apply(&message("1@s.whatsapp.net", "n1", "1@s.whatsapp.net", "hi", 1, false));
        let mut mine = message("1@s.whatsapp.net", "n2", "me@s.whatsapp.net", "hello", 2, false);
        mine["mine"] = json!(true);
        assert_eq!(s.apply(&mine).read, Some("1@s.whatsapp.net".into()));
        assert_eq!(s.list(0)[0]["unread"], 0);
        s.apply(&message("1@s.whatsapp.net", "n3", "1@s.whatsapp.net", "again", 3, false));
        assert_eq!(
            s.apply(&json!({ "event": "read_elsewhere", "chat": "1@s.whatsapp.net" })).read,
            Some("1@s.whatsapp.net".into())
        );
        assert_eq!(s.list(0)[0]["unread"], 0);
    }

    #[test]
    fn receipts_reactions_edits_and_deletions_change_the_message() {
        let (mut s, _) = store("changes");
        let chat = "1@s.whatsapp.net";
        s.apply(&message(chat, "m1", chat, "Tea at four?", 1, true));
        s.add_mine(
            chat,
            Line {
                id: "s1".into(),
                mine: true,
                text: "Yes".into(),
                at: 2,
                state: Some("sent".into()),
                ..Line::default()
            },
        );
        s.apply(&json!({ "event": "receipt", "chat": chat, "ids": ["s1"], "state": "read" }));
        // A late "delivered" does not take "read" back.
        s.apply(&json!({ "event": "receipt", "chat": chat, "ids": ["s1"], "state": "delivered" }));
        s.apply(
            &json!({ "event": "reaction", "chat": chat, "id": "m1", "from_id": chat, "mine": false, "emoji": "👍" }),
        );
        s.apply(
            &json!({ "event": "reaction", "chat": chat, "id": "m1", "from_id": chat, "mine": false, "emoji": "❤️" }),
        );
        s.apply(&json!({ "event": "edit", "chat": chat, "id": "m1", "text": "Tea at five?" }));
        let shown = s.view(chat, None, 50);
        assert_eq!(shown[1]["state"], "read");
        assert_eq!(shown[0]["reactions"], json!([{ "emoji": "❤️", "mine": false }]));
        assert_eq!(shown[0]["text"], "Tea at five?");
        assert_eq!(shown[0]["edited"], true);
        s.apply(&json!({ "event": "deleted", "chat": chat, "id": "s1" }));
        assert_eq!(s.view(chat, None, 50)[1]["deleted"], true);
        assert_eq!(s.list(0)[0]["last"]["deleted"], true);
    }

    #[test]
    fn a_reply_shows_what_it_answers() {
        let (mut s, _) = store("quote");
        let chat = "1@s.whatsapp.net";
        s.apply(&json!({ "event": "name", "ids": [chat], "name": "Charles" }));
        s.apply(&message(chat, "m1", chat, "Tea at four?", 1, true));
        let mut voice = message(chat, "m2", chat, "", 2, false);
        voice["media"] = json!({ "kind": "voice", "seconds": 4 });
        voice["quote"] = json!({ "id": "m1", "from_id": chat, "text": "Tea at four?" });
        s.apply(&voice);
        let shown = s.view(chat, None, 50);
        assert_eq!(
            shown[1]["quote"],
            json!({ "id": "m1", "from": "Charles", "mine": false, "text": "Tea at four?", "kind": null })
        );
        // Older ones come in pages.
        assert_eq!(s.view(chat, Some("m2"), 50).len(), 1);
    }

    #[test]
    fn statuses_channels_and_communities_are_not_chats() {
        let (mut s, _) = store("hidden");
        s.apply(&json!({ "event": "message", "chat": "status@broadcast", "id": "st", "from_id": "1@s.whatsapp.net", "text": "Herons", "at": 1 }));
        s.apply(&json!({ "event": "chat", "id": "1@newsletter", "name": "News", "kind": "channel" }));
        s.apply(&json!({ "event": "chat", "id": "2@g.us", "name": "Marsh Friends", "kind": "community" }));
        assert!(s.list(0).is_empty());
    }

    #[test]
    fn pinned_first_then_newest_and_muted_and_archived_are_said() {
        let (mut s, _) = store("order");
        s.apply(&message("1@s.whatsapp.net", "a", "1@s.whatsapp.net", "a", 10, true));
        s.apply(&message("2@s.whatsapp.net", "b", "2@s.whatsapp.net", "b", 20, true));
        s.apply(&message("3@s.whatsapp.net", "c", "3@s.whatsapp.net", "c", 5, true));
        s.apply(&json!({ "event": "chat_state", "id": "3@s.whatsapp.net", "pinned": true }));
        s.apply(&json!({ "event": "chat_state", "id": "1@s.whatsapp.net", "muted_until": -1, "archived": true }));
        s.apply(&json!({ "event": "chat_state", "id": "2@s.whatsapp.net", "muted_until": 3 }));
        let listed = s.list(1_000);
        let ids: Vec<&str> = listed.iter().map(|chat| chat["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["3@s.whatsapp.net", "2@s.whatsapp.net", "1@s.whatsapp.net"]);
        assert_eq!(listed[2]["muted"], true);
        assert_eq!(listed[2]["archived"], true);
        // Muted for three seconds, which have gone by.
        assert_eq!(listed[1]["muted"], true);
        assert_eq!(s.list(4_000)[1]["muted"], false);
    }

    #[test]
    fn what_is_kept_comes_back() {
        let (mut s, folder) = store("kept");
        s.set_me(Me { id: "me@s.whatsapp.net".into(), name: "Ada".into(), phone: "+1".into() });
        s.apply(&json!({ "event": "name", "ids": ["1@s.whatsapp.net"], "name": "Charles" }));
        s.apply(&message("1@s.whatsapp.net", "m1", "1@s.whatsapp.net", "Tea?", 1, false));
        assert!(s.is_dirty());
        s.flush();
        assert!(!s.is_dirty());
        let mut again = Store::open(folder.clone());
        assert!(again.linked());
        assert_eq!(again.list(0)[0]["title"], "Charles");
        assert_eq!(again.list(0)[0]["unread"], 1);
        assert_eq!(again.view("1@s.whatsapp.net", None, 10)[0]["text"], "Tea?");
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
        assert_eq!(number_of("15550003:12@s.whatsapp.net").as_deref(), Some("+15550003"));
        assert_eq!(number_of("999@lid"), None);
    }
}
