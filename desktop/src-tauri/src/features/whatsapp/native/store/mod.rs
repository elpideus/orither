//! What Orither keeps of the WhatsApp account its own client is linked to: the
//! chats, their messages and the names of the people in them, as the helper
//! tells of them. WhatsApp sends a chat's history once, at linking, and new
//! messages after that, so what came is kept, in `chats.json` and one file of
//! messages for each chat. Older ones are asked of the phone.
//!
//! Names follow WhatsApp's own apps: a chat is named by what it says of itself
//! (a group's name), or by the person as the phone's address book has them,
//! matched by both of a person's ids (their number's, and the private one,
//! `…@lid`, WhatsApp names most chats by now). The name someone gave
//! themselves only stands in where there is no other, and a number where there
//! is not even that. A chat first kept under both ids becomes one as soon as
//! the helper says they are the same person ([`Store::same`]).
//!
//! What is unread is counted message by message ([`Chat::unseen`]), and reading,
//! here or on another device, moves one mark forward ([`Chat::read_to`]):
//! nothing before it counts as new again, whatever order WhatsApp says things
//! in. The history's own count ([`Chat::before`]) holds until the first read.

mod line;
mod view;

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use line::{Line, Reaction, Vote};
pub use view::Want;

/// The most messages kept for one chat. Older ones go.
const KEPT: usize = 2_000;
/// How many chats' messages stay in memory once written.
const IN_MEMORY: usize = 40;
/// How many messages read before they came are remembered, for each chat.
const EARLY: usize = 50;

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

/// A message of someone else's nobody read yet.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Unseen {
    pub id: String,
    pub from: String,
    pub at: i64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    /// What it says of itself: a group's name, or a contact's from the history.
    #[serde(default)]
    pub name: String,
    /// "direct" or "group".
    pub kind: String,
    /// A group's description.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// The messages that came unread since Orither was linked, oldest first.
    #[serde(default)]
    pub unseen: Vec<Unseen>,
    /// How many were unread on the phone when it was linked.
    #[serde(default)]
    pub before: u32,
    /// Everything up to this moment was read, here or elsewhere.
    #[serde(default)]
    pub read_to: i64,
    /// Read elsewhere before they came here, which happens as a connection
    /// catches up.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub early: Vec<String>,
    /// Read here, and WhatsApp not told yet, as there was no connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub untold: Option<Vec<Unseen>>,
    /// Marked unread by hand, here or on the phone.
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
    /// Only its admins write in it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub announcements: bool,
    /// How long new messages stay in it, in seconds; 0: for good.
    #[serde(default)]
    pub disappears: u32,
    /// When the next of its messages disappears; 0: none does.
    #[serde(default)]
    pub next_gone: i64,
    /// What was typed and not sent.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub draft: String,
    /// When its newest message came, for the order of the list.
    #[serde(default)]
    pub at: i64,
    /// Its newest message, as the list shows it.
    #[serde(default)]
    pub last: Option<Value>,
}

impl Chat {
    pub fn muted(&self, now: i64) -> bool {
        self.muted_until == -1 || self.muted_until > now
    }

    pub fn unread(&self) -> u32 {
        self.before.saturating_add(self.unseen.len() as u32)
    }

    /// Everything up to `to` was read. Says whether that changed anything shown.
    fn read_up_to(&mut self, to: i64, ids: &HashSet<&str>) -> bool {
        let was = (self.unread(), self.marked);
        self.read_to = self.read_to.max(to);
        let read_to = self.read_to;
        // Times are whole seconds: one that came in the same second as the last one read may be unread.
        self.unseen.retain(|unseen| unseen.at > read_to || (unseen.at == read_to && !ids.contains(unseen.id.as_str())));
        self.before = 0;
        self.marked = false;
        was != (self.unread(), self.marked)
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Name {
    name: String,
    /// One someone gave themselves, not the address book's.
    #[serde(default)]
    weak: bool,
}

/// Which of a chat's messages changed.
#[derive(Clone, Debug, PartialEq)]
pub enum Lines {
    None,
    These(HashSet<String>),
    All,
}

impl Lines {
    fn one(id: &str) -> Self {
        Self::These(HashSet::from([id.to_owned()]))
    }

    pub fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::All, _) | (_, Self::All) => Self::All,
            (Self::None, some) | (some, Self::None) => some,
            (Self::These(mut these), Self::These(those)) => {
                these.extend(those);
                Self::These(these)
            }
        }
    }
}

/// What came of an event.
#[derive(Default, Debug, PartialEq)]
pub struct Applied {
    /// The chats that changed, and which of their messages.
    pub changed: Vec<(String, Lines)>,
    /// A new message from someone else, to tell of: its chat and its id.
    pub new: Option<(String, String)>,
    /// A chat read elsewhere, whose notification goes.
    pub read: Option<String>,
}

impl Applied {
    fn line(&mut self, chat: String, id: &str) {
        self.changed.push((chat, Lines::one(id)));
    }

    fn chat(&mut self, chat: String) {
        self.changed.push((chat, Lines::None));
    }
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

/// Pinned, archived, muted, marked unread and disappearing, where the event says.
fn set_states(chat: &mut Chat, v: &Value) {
    if let Some(seconds) = v["disappears"].as_u64() {
        chat.disappears = u32::try_from(seconds).unwrap_or(0);
    }
    if let Some(pinned) = v["pinned"].as_bool() {
        chat.pinned = pinned;
    }
    if let Some(archived) = v["archived"].as_bool() {
        chat.archived = archived;
    }
    if let Some(marked) = v["marked"].as_bool() {
        chat.marked = marked;
    }
    // WhatsApp says when in seconds, -1 for ever.
    if let Some(until) = v["muted_until"].as_i64() {
        chat.muted_until = if until > 0 && until < 100_000_000_000 { until * 1000 } else { until };
    }
}

impl Store {
    /// What was kept in `folder`, or nothing yet.
    pub fn open(folder: PathBuf) -> Self {
        let file = folder.join("chats.json");
        let read = fs::read(&file).and_then(|bytes| Ok(serde_json::from_slice::<Kept>(&bytes)?));
        let kept = read.unwrap_or_else(|err| {
            // One that cannot be read is put aside, not written over.
            if err.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!("reading WhatsApp's chats: {err}");
                let _ = fs::rename(&file, folder.join("chats.unreadable.json"));
            }
            Kept::default()
        });
        Self {
            me: kept.me,
            chats: kept.chats.into_iter().map(|chat| (chat.id.clone(), chat)).collect(),
            names: kept.names,
            others: kept.others,
            ..Self::empty(folder)
        }
    }

    fn empty(folder: PathBuf) -> Self {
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

    pub fn linked(&self) -> bool {
        self.me.is_some()
    }

    pub fn set_me(&mut self, me: Me) {
        self.me = Some(me);
        self.dirty = true;
    }

    /// Forgets everything, as when Orither is unlinked.
    pub fn clear(&mut self) {
        *self = Self::empty(self.folder.clone());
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
        // After the history at linking, every chat's messages are in memory. Read back, one that
        // still waits to be sent would count as failed.
        if self.lines.len() > IN_MEMORY {
            let dirty = &self.dirty_lines;
            self.lines.retain(|chat, lines| dirty.contains(chat) || lines.iter().any(goes));
        }
    }

    /// The chat an id names here: the one kept under it, or under another id of
    /// the same person.
    pub fn resolve(&self, id: &str) -> String {
        if self.chats.contains_key(id) {
            return id.to_owned();
        }
        self.others(id).find(|other| self.chats.contains_key(*other)).unwrap_or(id).to_owned()
    }

    /// The other ids of the person an id names.
    fn others(&self, id: &str) -> impl Iterator<Item = &str> {
        self.others.get(id).into_iter().flatten().map(String::as_str)
    }

    /// Every id a chat goes by, the one it is kept under first.
    pub fn ids(&self, chat: &str) -> Vec<String> {
        std::iter::once(chat).chain(self.others(chat)).map(str::to_owned).collect()
    }

    fn same_person(&self, a: &str, b: &str) -> bool {
        a == b || self.others(a).any(|other| other == b)
    }

    fn is_me(&self, id: &str) -> bool {
        self.me.as_ref().is_some_and(|me| self.same_person(id, &me.id))
    }

    pub fn chat(&self, id: &str) -> Option<&Chat> {
        self.chats.get(&self.resolve(id))
    }

    pub fn chat_mut(&mut self, id: &str) -> Option<&mut Chat> {
        let id = self.resolve(id);
        self.dirty = true;
        self.chats.get_mut(&id)
    }

    /// The chat with someone, made if there is none yet, as when a message is
    /// first written to them.
    pub fn begin(&mut self, id: &str) -> String {
        let id = self.resolve(id);
        let kind = if id.ends_with("@g.us") { "group" } else { "direct" };
        self.entry(&id, kind);
        id
    }

    fn entry(&mut self, id: &str, kind: &str) -> &mut Chat {
        self.dirty = true;
        let kind = if kind.is_empty() { "direct" } else { kind };
        self.chats.entry(id.to_owned()).or_insert_with(|| Chat {
            id: id.to_owned(),
            kind: kind.to_owned(),
            ..Chat::default()
        })
    }

    /// A chat's messages, read from their file the first time.
    fn lines_mut(&mut self, chat: &str) -> &mut Vec<Line> {
        let folder = &self.folder;
        self.lines.entry(chat.to_owned()).or_insert_with(|| read_lines(folder, chat))
    }

    pub fn line(&mut self, chat: &str, id: &str) -> Option<Line> {
        let chat = self.resolve(chat);
        self.lines_mut(&chat).iter().rev().find(|line| line.id == id).cloned()
    }

    /// The oldest message kept of a chat.
    pub fn first(&mut self, chat: &str) -> Option<Line> {
        let chat = self.resolve(chat);
        self.lines_mut(&chat).first().cloned()
    }

    /// Changes one message, where it is kept.
    pub fn change(&mut self, chat: &str, id: &str, change: impl FnOnce(&mut Line)) -> Applied {
        let chat = self.resolve(chat);
        let mut applied = Applied::default();
        if let Some(line) = self.lines_mut(&chat).iter_mut().rev().find(|line| line.id == id) {
            change(line);
            self.dirty_lines.insert(chat.clone());
            self.refresh_last(&chat);
            applied.line(chat, id);
        }
        applied
    }

    /// A message in its place, by time; one already kept is replaced, keeping
    /// what was heard of it since. Says whether it is new here.
    fn put(&mut self, chat: &str, mut line: Line) -> bool {
        let lines = self.lines_mut(chat);
        let fresh = match lines.iter().rposition(|kept| kept.id == line.id) {
            // One already read here does not turn unreadable again.
            Some(at) if line.waiting && !lines[at].waiting => return false,
            Some(at) => {
                let kept = lines.remove(at);
                let waited = kept.waiting && !line.waiting;
                line.keep_from(kept);
                waited
            }
            None => true,
        };
        let gone = line.expires_at.unwrap_or(0);
        let at = lines.partition_point(|kept| kept.at <= line.at);
        lines.insert(at, line);
        if lines.len() > KEPT {
            lines.drain(..lines.len() - KEPT);
        }
        if let Some(kept) = self.chats.get_mut(chat).filter(|kept| gone > 0 && (kept.next_gone == 0 || gone < kept.next_gone)) {
            kept.next_gone = gone;
        }
        self.dirty_lines.insert(chat.to_owned());
        self.refresh_last(chat);
        fresh
    }

    /// The chat's newest message, as the list shows it.
    fn refresh_last(&mut self, chat: &str) {
        let newest = self.lines.get(chat).and_then(|lines| lines.last());
        let last = newest.map(|line| {
            json!({
                "id": line.id, "text": self.naming(line, &line.text), "at": line.at, "mine": line.mine, "state": line.state,
                "kind": line.kind(), "name": line.media.as_ref().and_then(|m| m["name"].as_str()),
                "from": self.sender(line), "deleted": line.deleted, "elsewhere": line.elsewhere, "waiting": line.waiting,
            })
        });
        let at = newest.map_or(0, |line| line.at);
        let Some(kept) = self.chats.get_mut(chat) else { return };
        kept.at = kept.at.max(at);
        kept.last = last;
        self.dirty = true;
    }

    /// The person's own message: on its way, or as the helper sent it.
    pub fn add_mine(&mut self, chat: &str, line: Line) -> Applied {
        let chat = self.resolve(chat);
        let mut applied = Applied::default();
        applied.line(chat.clone(), &line.id);
        self.put(&chat, line);
        applied
    }

    /// The chat read here, up to its newest message: its count goes, and what to
    /// send read receipts for is handed back, oldest first. `None`: nothing was
    /// unread.
    pub fn mark_read(&mut self, chat: &str) -> Option<Vec<Unseen>> {
        let id = self.resolve(chat);
        let kept = self.chats.get(&id)?;
        if kept.unread() == 0 && !kept.marked {
            return None;
        }
        let (mut unseen, before) = (kept.unseen.clone(), kept.before as usize);
        // A count from WhatsApp's history names no messages: the newest from others before these.
        if before > 0 {
            let known: HashSet<&str> = unseen.iter().map(|unseen| unseen.id.as_str()).collect();
            let theirs = self.lines_mut(&id).iter().rev().filter(|line| !line.mine && !line.deleted);
            let mut more: Vec<Unseen> = theirs
                .filter(|line| !known.contains(line.id.as_str()))
                .take(before)
                .map(|line| Unseen { id: line.id.clone(), from: line.from_id.clone(), at: line.at })
                .collect();
            more.reverse();
            more.append(&mut unseen);
            unseen = more;
        }
        // With none of its messages here yet, it is read all the same: the next part of the history may count it again.
        let newest = self.lines_mut(&id).last().map_or(1, |line| line.at);
        let ids: HashSet<&str> = unseen.iter().map(|unseen| unseen.id.as_str()).collect();
        self.chats.get_mut(&id)?.read_up_to(newest, &ids);
        self.dirty = true;
        Some(unseen)
    }

    /// Reads kept until WhatsApp can be told of them.
    pub fn untold(&mut self) -> Vec<(String, Vec<Unseen>)> {
        let untold: Vec<_> =
            self.chats.values_mut().filter_map(|chat| Some((chat.id.clone(), chat.untold.take()?))).collect();
        self.dirty |= !untold.is_empty();
        untold
    }

    pub fn keep_untold(&mut self, chat: &str, unseen: Vec<Unseen>) {
        if let Some(chat) = self.chat_mut(chat) {
            chat.untold.get_or_insert_default().extend(unseen);
        }
    }

    /// Two or more ids of one person. Chats kept under more than one of them
    /// become one, under the id of the newest.
    fn same(&mut self, ids: &[String]) -> Applied {
        let mut applied = Applied::default();
        for id in ids {
            let others = self.others.entry(id.clone()).or_default();
            for other in ids.iter().filter(|other| *other != id) {
                if !others.contains(other) {
                    others.push(other.clone());
                    self.dirty = true;
                }
            }
        }
        let mut kept: Vec<Chat> = ids.iter().filter_map(|id| self.chats.get(id).cloned()).collect();
        kept.sort_by_key(|chat| std::cmp::Reverse(chat.at));
        kept.dedup_by(|a, b| a.id == b.id);
        let mut kept = kept.into_iter();
        let Some(into) = kept.next() else { return applied };
        for from in kept {
            self.merge(from, &into.id);
            applied.changed.push((into.id.clone(), Lines::All));
        }
        applied
    }

    fn merge(&mut self, from: Chat, into: &str) {
        self.lines_mut(&from.id);
        for line in self.lines.remove(&from.id).unwrap_or_default() {
            self.put(into, line);
        }
        let _ = fs::remove_file(self.folder.join("messages").join(file_for(&from.id)));
        self.dirty_lines.remove(&from.id);
        self.chats.remove(&from.id);
        self.dirty = true;
        let Some(chat) = self.chats.get_mut(into) else { return };
        chat.pinned |= from.pinned;
        chat.archived |= from.archived;
        chat.marked |= from.marked;
        chat.before += from.before;
        if chat.muted_until == 0 {
            chat.muted_until = from.muted_until;
        }
        if chat.name.is_empty() {
            chat.name = from.name;
        }
        if chat.draft.is_empty() {
            chat.draft = from.draft;
        }
        let known: HashSet<String> = chat.unseen.iter().map(|unseen| unseen.id.clone()).collect();
        chat.unseen.extend(from.unseen.into_iter().filter(|unseen| !known.contains(&unseen.id)));
        chat.unseen.sort_by_key(|unseen| unseen.at);
        // Read under one id is read under the other.
        let read_to = chat.read_to.max(from.read_to);
        if read_to > 0 {
            let marked = chat.marked;
            chat.read_up_to(read_to, &HashSet::new());
            chat.marked = marked;
        }
    }

    fn name(&mut self, ids: &[String], name: &str, weak: bool) -> Applied {
        let mut applied = if ids.len() > 1 { self.same(ids) } else { Applied::default() };
        for id in ids {
            let stronger = self.names.get(id).is_some_and(|kept| !kept.weak);
            if !(weak && stronger) {
                self.names.insert(id.clone(), Name { name: name.to_owned(), weak });
            }
        }
        self.dirty = true;
        let chat = self.resolve(&ids[0]);
        if self.chats.contains_key(&chat) {
            applied.chat(chat);
        }
        applied
    }

    /// Takes in what the helper said.
    pub fn apply(&mut self, v: &Value) -> Applied {
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        let list = |key: &str| -> Vec<String> {
            let all = v[key].as_array().into_iter().flatten().filter_map(Value::as_str);
            all.filter(|id| !id.is_empty()).map(str::to_owned).collect()
        };
        match v["event"].as_str().unwrap_or_default() {
            "same" => self.same(&list("ids")),
            "name" => {
                let (ids, name) = (list("ids"), text("name"));
                if ids.is_empty() || name.trim().is_empty() {
                    return Applied::default();
                }
                self.name(&ids, name.trim(), v["weak"] == true)
            }
            "chat" => self.heard_chat(v),
            "chat_state" => {
                let mut applied = Applied::default();
                if let Some(chat) = self.chat_mut(&text("id")) {
                    set_states(chat, v);
                    applied.chat(chat.id.clone());
                }
                applied
            }
            "message" => self.heard_message(v),
            "better" => self.change(&text("chat"), &text("id"), |line| {
                if let (Some(media), Some(better)) = (&mut line.media, v["media"].as_object()) {
                    // The words and the little picture stay the first one's where the better has none.
                    for (key, value) in better.iter().filter(|(_, value)| !value.is_null()) {
                        media[key] = value.clone();
                    }
                    media["better"] = json!(true);
                    line.raw = v["raw"].as_str().map(str::to_owned);
                }
            }),
            "reaction" => {
                let (from, mine, emoji) = (text("from_id"), v["mine"] == true, text("emoji"));
                self.react(&text("chat"), &text("id"), &from, mine, &emoji)
            }
            "edit" => self.change(&text("chat"), &text("id"), |line| {
                line.text = text("text");
                line.mentions = list("mentions");
                line.link = Some(v["link"].clone()).filter(|link| !link.is_null());
                line.edited = true;
            }),
            "deleted" => {
                let (chat, id) = (text("chat"), text("id"));
                self.forget_unseen(&chat, &id);
                self.change(&chat, &id, Line::delete)
            }
            "deleted_for_me" => self.remove(&text("chat"), &text("id")),
            "receipt" => self.receipt(v),
            "read_elsewhere" => self.read_elsewhere(&text("chat"), &list("ids"), v["at"].as_i64().unwrap_or_default()),
            "played" => {
                let mut applied = Applied::default();
                for id in list("ids") {
                    applied.changed.extend(
                        self.change(&text("chat"), &id, |line| line.state = Some("played".into())).changed,
                    );
                }
                applied
            }
            "cleared" => {
                let chat = self.resolve(&text("chat"));
                let mut applied = Applied::default();
                if let Some(kept) = self.chats.get_mut(&chat) {
                    kept.unseen.clear();
                    (kept.before, kept.marked) = (0, false);
                    self.lines.insert(chat.clone(), Vec::new());
                    self.dirty_lines.insert(chat.clone());
                    if v["delete"] == true {
                        self.chats.remove(&chat);
                    } else {
                        self.refresh_last(&chat);
                    }
                    self.dirty = true;
                    applied.read = Some(chat.clone());
                    applied.changed.push((chat, Lines::All));
                }
                applied
            }
            _ => Applied::default(),
        }
    }

    /// A chat as the phone's history, or a group's own details, tell of it.
    fn heard_chat(&mut self, v: &Value) -> Applied {
        let mut applied = Applied::default();
        let (id, kind) = (v["id"].as_str().unwrap_or_default(), v["kind"].as_str().unwrap_or_default());
        if !shown(id, kind) {
            return applied;
        }
        let id = self.resolve(id);
        let chat = self.entry(&id, kind);
        if let Some(name) = v["name"].as_str().map(str::trim).filter(|name| !name.is_empty()) {
            chat.name = name.to_owned();
        }
        if let Some(about) = v["about"].as_str() {
            chat.about = about.to_owned();
        }
        if let Some(only) = v["announcements"].as_bool() {
            chat.announcements = only;
        }
        // What was unread when the phone wrote its history, which comes in parts: a chat read since stays read.
        let read_since = chat.read_to > 0;
        let marked = chat.marked;
        set_states(chat, v);
        if read_since {
            chat.marked = marked;
        } else if let Some(unread) = v["unread"].as_u64() {
            chat.before = u32::try_from(unread).unwrap_or(u32::MAX);
        }
        if let Some(members) = v["members"].as_array() {
            chat.members = members
                .iter()
                .filter_map(|m| Some(Member { id: m["id"].as_str()?.to_owned(), admin: m["admin"] == true }))
                .collect();
        }
        applied.chat(id);
        // A member's ids, so that whoever writes under one is known by the other.
        for member in v["members"].as_array().into_iter().flatten() {
            let ids: Vec<String> =
                member["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
            let ids: Vec<String> = ids.into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().collect();
            if ids.len() > 1 {
                applied.changed.extend(self.same(&ids).changed);
            }
        }
        applied
    }

    fn heard_message(&mut self, v: &Value) -> Applied {
        let mut applied = Applied::default();
        let (chat, kind) = (v["chat"].as_str().unwrap_or_default(), v["kind"].as_str().unwrap_or_default());
        let line = Line::from_event(v);
        if !shown(chat, kind) || line.id.is_empty() {
            return applied;
        }
        let chat = self.resolve(chat);
        self.entry(&chat, kind);
        // A sender's own name stands in for a chat, or a person, with no other.
        if !line.mine
            && !line.from_name.is_empty()
            && !line.from_id.is_empty()
            && !self.names.contains_key(&line.from_id)
        {
            self.names.insert(line.from_id.clone(), Name { name: line.from_name.clone(), weak: true });
        }
        // A chat's newest message says how long its messages stay.
        if v["old"] != true && !line.waiting {
            let seconds = v["expires"].as_u64().and_then(|seconds| u32::try_from(seconds).ok()).unwrap_or(0);
            self.entry(&chat, kind).disappears = seconds;
        }
        let unseen = Unseen { id: line.id.clone(), from: line.from_id.clone(), at: line.at };
        let (old, mine, waiting) = (v["old"] == true, line.mine, line.waiting);
        let fresh = self.put(&chat, line);
        applied.line(chat.clone(), &unseen.id);
        let Some(kept) = self.chats.get_mut(&chat) else { return applied };
        if old {
            // One that is in the history is in the history's own count, which holds until the chat is read.
            if kept.read_to == 0 {
                kept.unseen.retain(|counted| counted.id != unseen.id);
            }
        } else if fresh && mine {
            // Written on another of the person's devices: read there.
            if kept.read_up_to(unseen.at, &HashSet::new()) {
                applied.read = Some(chat);
            }
        } else if fresh && !waiting {
            let early = kept.early.iter().position(|id| *id == unseen.id).map(|at| kept.early.remove(at));
            if early.is_none() && unseen.at >= kept.read_to {
                applied.new = Some((chat, unseen.id.clone()));
                let at = kept.unseen.partition_point(|counted| counted.at <= unseen.at);
                kept.unseen.insert(at, unseen);
            }
        }
        applied
    }

    /// Someone's reaction to a message, the only one they have: none takes it back.
    pub fn react(&mut self, chat: &str, id: &str, from: &str, mine: bool, emoji: &str) -> Applied {
        let ids = self.ids(from);
        self.change(chat, id, |line| {
            line.reactions.retain(|r| if mine { !r.mine } else { r.mine || !ids.contains(&r.from_id) });
            if !emoji.is_empty() {
                line.reactions.push(Reaction { from_id: from.to_owned(), mine, emoji: emoji.to_owned() });
            }
        })
    }

    /// Someone's vote in a poll, in place of the one they gave before.
    pub fn vote(&mut self, chat: &str, id: &str, voter: &str, mine: bool, answers: Vec<String>) -> Applied {
        let ids = self.ids(voter);
        self.change(chat, id, |line| {
            line.votes.retain(|vote| if mine { !vote.mine } else { vote.mine || !ids.contains(&vote.voter) });
            if !answers.is_empty() {
                line.votes.push(Vote { voter: voter.to_owned(), mine, answers });
            }
        })
    }

    /// Takes a message away here.
    pub fn remove(&mut self, chat: &str, id: &str) -> Applied {
        let chat = self.resolve(chat);
        let mut applied = Applied::default();
        self.forget_unseen(&chat, id);
        let lines = self.lines_mut(&chat);
        let before = lines.len();
        lines.retain(|line| line.id != id);
        if lines.len() != before {
            self.dirty_lines.insert(chat.clone());
            self.refresh_last(&chat);
            applied.line(chat, id);
        }
        applied
    }

    /// Takes away the messages whose time is over. Says which, by chat, for
    /// their files to go too.
    pub fn disappear(&mut self, now: i64) -> Vec<(String, Vec<Line>)> {
        let due = self.chats.values().filter(|chat| chat.next_gone > 0 && chat.next_gone <= now);
        let due: Vec<String> = due.map(|chat| chat.id.clone()).collect();
        let mut gone = Vec::new();
        for chat in due {
            let lines = self.lines_mut(&chat);
            let over = |line: &Line| line.expires_at.is_some_and(|at| at <= now);
            let (past, left): (Vec<Line>, Vec<Line>) = std::mem::take(lines).into_iter().partition(over);
            *lines = left;
            let next = lines.iter().filter_map(|line| line.expires_at).min().unwrap_or(0);
            for line in &past {
                self.forget_unseen(&chat, &line.id);
            }
            if let Some(kept) = self.chats.get_mut(&chat) {
                kept.next_gone = next;
            }
            self.dirty_lines.insert(chat.clone());
            self.refresh_last(&chat);
            gone.push((chat, past));
        }
        gone
    }

    fn forget_unseen(&mut self, chat: &str, id: &str) {
        if let Some(chat) = self.chat_mut(chat) {
            chat.unseen.retain(|unseen| unseen.id != id);
        }
    }

    /// The person's own messages reached, or were read by, someone. In a group a
    /// message is delivered, and read, once it is by everyone, as in WhatsApp.
    fn receipt(&mut self, v: &Value) -> Applied {
        let mut applied = Applied::default();
        let chat = self.resolve(v["chat"].as_str().unwrap_or_default());
        let Some(kept) = self.chats.get(&chat) else { return applied };
        let ids: HashSet<&str> = v["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let reached = line::rank(v["state"].as_str());
        let group = kept.kind == "group";
        let everyone = kept.members.iter().filter(|member| !self.is_me(&member.id)).count().max(1);
        let from = v["from_id"].as_str().unwrap_or_default().to_owned();
        let from_ids = self.ids(&from);
        for line in self.lines_mut(&chat).iter_mut().filter(|line| line.mine && ids.contains(line.id.as_str())) {
            let now = if group {
                match line.reached.iter_mut().find(|(who, _)| from_ids.contains(who)) {
                    Some((_, before)) => *before = reached.max(*before),
                    None => line.reached.push((from.clone(), reached)),
                }
                (2..=reached).rev().find(|rank| line.reached.iter().filter(|(_, r)| r >= rank).count() >= everyone)
            } else {
                Some(reached)
            };
            if let Some(now) = now.filter(|now| *now > line::rank(line.state.as_deref())) {
                line.state = line::state_at(now).map(str::to_owned);
                line.error = None;
                applied.line(chat.clone(), &line.id);
            }
        }
        if group || !applied.changed.is_empty() {
            self.dirty_lines.insert(chat.clone());
        }
        if !applied.changed.is_empty() {
            self.refresh_last(&chat);
        }
        applied
    }

    /// The person read these messages, and so all before them, on another device.
    fn read_elsewhere(&mut self, chat: &str, ids: &[String], at: i64) -> Applied {
        let mut applied = Applied::default();
        let chat = self.resolve(chat);
        if !self.chats.contains_key(&chat) {
            return applied;
        }
        let named: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let mut here: HashSet<String> = HashSet::new();
        let mut to = 0;
        for line in self.lines_mut(&chat).iter().rev().filter(|line| named.contains(line.id.as_str())) {
            here.insert(line.id.clone());
            to = to.max(line.at);
        }
        let Some(kept) = self.chats.get_mut(&chat) else { return applied };
        // Named and not here yet: read before it comes.
        kept.early.extend(ids.iter().filter(|id| !here.contains(*id)).cloned());
        kept.early.drain(..kept.early.len().saturating_sub(EARLY));
        // Of messages that are all still to come, when they were read is all there is to go by.
        let changed = kept.read_up_to(if here.is_empty() { at } else { to }, &named);
        self.dirty = true;
        if changed {
            if self.chats[&chat].unread() == 0 {
                applied.read = Some(chat.clone());
            }
            applied.chat(chat);
        }
        applied
    }
}

/// Whether a message is on its way out, or waits for it.
fn goes(line: &Line) -> bool {
    line.state.as_deref() == Some("sending")
}

/// A chat's messages from their file. One that was being sent when Orither
/// ended was not.
fn read_lines(folder: &Path, chat: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = fs::read(folder.join("messages").join(file_for(chat)))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    for line in lines.iter_mut().filter(|line| goes(line)) {
        line.state = Some("failed".into());
        line.error = Some("Orither closed before it was sent.".into());
    }
    lines
}

#[cfg(test)]
mod tests;
