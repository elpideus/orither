//! What the window shows of the store: the list of chats, a conversation, a
//! chat's details, and what a search finds.

use std::collections::HashSet;

use serde_json::{Value, json};

use super::{Chat, Line, Store, number_of, read_lines};

/// Which of a chat's messages.
pub enum Want {
    /// The newest ones, a page of them.
    Newest,
    /// The page before this one.
    Before(String),
    /// From a page before this one to the newest, to go to a message found.
    Around(String),
    These(HashSet<String>),
}

/// How many messages a conversation gets at a time.
const PAGE: usize = 60;

impl Store {
    /// A person's name: the address book's, by any of their ids, else the one
    /// they gave themselves. Says whether it is only the latter.
    fn person(&self, id: &str) -> Option<(&str, bool)> {
        let mut weak = None;
        for id in std::iter::once(id).chain(self.others(id)) {
            match self.names.get(id) {
                Some(name) if !name.weak => return Some((&name.name, false)),
                Some(name) if weak.is_none() => weak = Some(name.name.as_str()),
                _ => {}
            }
        }
        weak.map(|name| (name, true))
    }

    /// The number of the person an id names, by any of their ids.
    fn number(&self, id: &str) -> Option<String> {
        number_of(id).or_else(|| self.others(id).find_map(number_of))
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

    /// What a person is called.
    pub fn called(&self, id: &str) -> String {
        if self.is_me(id) {
            return "You".into();
        }
        let name = self.person(id).map(|(name, _)| name.to_owned());
        name.or_else(|| self.number(id)).unwrap_or_else(|| "Someone".into())
    }

    /// Who wrote a message, as a group shows it.
    pub fn sender(&self, line: &Line) -> String {
        if line.mine {
            return "You".into();
        }
        match self.person(&line.from_id) {
            Some((name, false)) => name.to_owned(),
            _ if !line.from_name.is_empty() => line.from_name.clone(),
            _ => self.called(&line.from_id),
        }
    }

    /// Words with the people a message names in them by their names, where WhatsApp has ids.
    pub fn naming(&self, line: &Line, words: &str) -> String {
        line.mentions.iter().fold(words.to_owned(), |words, id| {
            let user = id.split(['@', ':']).next().unwrap_or_default();
            words.replace(&format!("@{user}"), &format!("@{}", self.called(id)))
        })
    }

    /// Whether a message speaks to the person: it names them, or answers one of
    /// theirs. WhatsApp tells of these in muted and archived groups too.
    pub fn speaks_to_me(&self, line: &Line) -> bool {
        line.mentions.iter().any(|id| self.is_me(id))
            || line.quote.as_ref().and_then(|quote| quote["from_id"].as_str()).is_some_and(|id| self.is_me(id))
    }

    fn row(&self, chat: &Chat, now: i64) -> Value {
        json!({
            "id": chat.id, "ids": self.ids(&chat.id), "title": self.title(chat), "kind": chat.kind,
            "unread": chat.unread(), "marked": chat.marked, "pinned": chat.pinned, "archived": chat.archived,
            "muted": chat.muted(now), "at": chat.at, "last": chat.last, "draft": chat.draft,
            "number": if chat.kind == "group" { None } else { self.number(&chat.id) }, "members": chat.members.len(),
        })
    }

    /// The chats, as the list shows them: pinned first, then the newest. Someone
    /// never written with is no chat yet.
    pub fn list(&self, now: i64) -> Vec<Value> {
        let mut chats: Vec<&Chat> =
            self.chats.values().filter(|chat| chat.kind == "group" || chat.at > 0 || !chat.draft.is_empty()).collect();
        chats.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.at.cmp(&a.at)).then(a.id.cmp(&b.id)));
        chats.into_iter().map(|chat| self.row(chat, now)).collect()
    }

    /// A chat's messages as the conversation shows them, oldest first, whether
    /// there are more before them, and the first unread one.
    pub fn view(&mut self, chat: &str, want: &Want) -> Value {
        let chat = self.resolve(chat);
        self.lines_mut(&chat);
        let lines = &self.lines[&chat];
        let place = |id: &str| lines.iter().rposition(|line| line.id == id);
        let (start, end) = match want {
            Want::Newest => (lines.len().saturating_sub(PAGE), lines.len()),
            Want::Before(id) => {
                let end = place(id).unwrap_or(0);
                (end.saturating_sub(PAGE), end)
            }
            Want::Around(id) => (place(id).unwrap_or(lines.len()).saturating_sub(PAGE), lines.len()),
            Want::These(_) => (0, lines.len()),
        };
        let wanted = |line: &&Line| if let Want::These(ids) = want { ids.contains(&line.id) } else { true };
        let seen: Vec<Value> = lines[start..end].iter().filter(wanted).map(|line| self.seen(line, lines)).collect();
        let kept = self.chats.get(&chat);
        // A count from the history names no message: the newest from others.
        let first = kept.filter(|kept| kept.unread() > 0).and_then(|kept| {
            let theirs = lines.iter().rev().filter(|line| !line.mine);
            theirs.take(kept.unread() as usize).last().map(|line| line.id.clone())
        });
        json!({ "chat": chat, "lines": seen, "more": start > 0, "unread_from": first })
    }

    /// A message, as the conversation shows it.
    fn seen(&self, line: &Line, lines: &[Line]) -> Value {
        let quote = line.quote.as_ref().map(|quote| {
            let id = quote["id"].as_str().unwrap_or_default();
            let answered = lines.iter().rev().find(|other| other.id == id);
            let from_id = quote["from_id"].as_str().unwrap_or_default();
            let mine = answered.map_or_else(|| self.is_me(from_id), |other| other.mine);
            let from = match answered {
                Some(other) => self.sender(other),
                None if mine => "You".into(),
                None => self.called(from_id),
            };
            let words = answered.map_or_else(|| quote["text"].as_str().unwrap_or_default().to_owned(), |other| self.naming(other, &other.said()));
            let kind = answered.map_or_else(|| quote["kind"].as_str(), Line::kind);
            let thumb = answered.and_then(|other| other.media.as_ref()).map_or(&quote["thumb"], |media| &media["thumb"]);
            json!({ "id": id, "from": from, "mine": mine, "text": words, "kind": kind, "thumb": thumb, "here": answered.is_some() })
        });
        let who = |id: &str, mine: bool| if mine { "You".to_owned() } else { self.called(id) };
        let reactions: Vec<Value> = line
            .reactions
            .iter()
            .map(|r| json!({ "emoji": r.emoji, "mine": r.mine, "from": who(&r.from_id, r.mine) }))
            .collect();
        let votes: Vec<Value> = line
            .votes
            .iter()
            .map(|vote| json!({ "from": who(&vote.voter, vote.mine), "mine": vote.mine, "answers": vote.answers }))
            .collect();
        // In the text a mention is "@" and the user part of the id it names.
        let mentions: Vec<Value> = line
            .mentions
            .iter()
            .map(|id| json!({ "user": id.split(['@', ':']).next(), "name": self.called(id), "id": id }))
            .collect();
        json!({
            "id": line.id, "from": self.sender(line), "from_id": line.from_id, "mine": line.mine, "text": line.text,
            "at": line.at, "media": line.media, "album": line.album, "link": line.link, "mentions": mentions,
            "quote": quote, "reactions": reactions, "votes": votes, "state": line.state, "error": line.error,
            "elsewhere": line.elsewhere, "waiting": line.waiting, "forwarded": line.forwarded, "edited": line.edited,
            "deleted": line.deleted,
        })
    }

    /// A chat's details: a group's description and members, a person's number.
    pub fn about(&self, chat: &str, now: i64) -> Value {
        let id = self.resolve(chat);
        let none = Chat { id: id.clone(), kind: "direct".into(), ..Chat::default() };
        let chat = self.chats.get(&id).unwrap_or(&none);
        let mut row = self.row(chat, now);
        let mut members: Vec<Value> = chat
            .members
            .iter()
            .map(|member| {
                let me = self.is_me(&member.id);
                json!({ "id": member.id, "name": self.called(&member.id), "number": self.number(&member.id), "admin": member.admin, "me": me })
            })
            .collect();
        let name = |member: &Value| member["name"].as_str().unwrap_or_default().to_lowercase();
        members.sort_by_cached_key(|member| (member["me"] != true, member["admin"] != true, name(member)));
        row["people"] = json!(members);
        row["about"] = json!(chat.about);
        row["disappears"] = json!(chat.disappears);
        // Only an admin writes in a group of announcements.
        let admin = chat.members.iter().any(|member| member.admin && self.is_me(&member.id));
        row["quiet"] = json!(chat.announcements && !admin);
        row
    }

    /// The people of the phone's address book who are on WhatsApp, to write to.
    pub fn people(&self) -> Vec<Value> {
        let mut told: HashSet<&str> = HashSet::new();
        let mut people: Vec<(&String, &str)> = Vec::new();
        for (id, name) in self.names.iter().filter(|(id, name)| !name.weak && !id.ends_with("@g.us")) {
            if !told.contains(id.as_str()) && !self.is_me(id) {
                told.insert(id);
                told.extend(self.others(id));
                people.push((id, &name.name));
            }
        }
        people.sort_by_cached_key(|(id, name)| (name.to_lowercase(), (*id).clone()));
        people
            .into_iter()
            .map(|(id, name)| json!({ "id": self.resolve(id), "title": name, "number": self.number(id) }))
            .collect()
    }

    /// The chats to search, the newest first.
    pub fn to_search(&self) -> Vec<String> {
        let mut chats: Vec<&Chat> = self.chats.values().collect();
        chats.sort_by_key(|chat| std::cmp::Reverse(chat.at));
        chats.into_iter().map(|chat| chat.id.clone()).collect()
    }

    /// A chat's messages with these words (lower case), newest first. A chat not
    /// in memory is read and let go again.
    pub fn search(&self, chat: &str, words: &str, most: usize) -> Vec<Value> {
        let chat = self.resolve(chat);
        let Some(kept) = self.chats.get(&chat) else { return Vec::new() };
        let read;
        let lines = match self.lines.get(&chat) {
            Some(lines) => lines,
            None => {
                read = read_lines(&self.folder, &chat);
                &read
            }
        };
        let has = |line: &&Line| {
            let name = line.media.as_ref().and_then(|media| media["name"].as_str()).unwrap_or_default();
            line.text.to_lowercase().contains(words) || name.to_lowercase().contains(words)
        };
        let title = self.title(kept);
        lines
            .iter()
            .rev()
            .filter(|line| !line.deleted)
            .filter(has)
            .take(most)
            .map(|line| json!({ "chat": chat, "title": title, "id": line.id, "at": line.at, "from": self.sender(line), "mine": line.mine, "text": self.naming(line, &line.said()), "kind": line.kind() }))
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

    /// How many chats have something unread, as the badge counts them: muted and
    /// archived ones keep their own count, and ask for no attention.
    pub fn total_unread(&self, now: i64) -> u32 {
        let calls = |chat: &&Chat| !chat.archived && !chat.muted(now) && (chat.unread() > 0 || chat.marked);
        self.chats.values().filter(calls).count() as u32
    }
}

/// What tries on a real account count (`tries.rs`).
#[cfg(all(unix, any(test, debug_assertions)))]
impl Store {
    /// Each chat, what its name is from, and its messages, oldest first.
    pub fn each(&self, mut look: impl FnMut(&Chat, &'static str, &[Line])) {
        for chat in self.chats.values() {
            let name = match self.person(&chat.id) {
                _ if chat.kind == "group" => if chat.name.is_empty() { "nothing" } else { "the group's name" },
                Some((_, false)) => "the address book",
                _ if !chat.name.is_empty() => "the phone's list",
                Some((_, true)) => "the name they gave themselves",
                None if self.number(&chat.id).is_some() => "their number",
                None => "nothing",
            };
            match self.lines.get(&chat.id) {
                Some(lines) => look(chat, name, lines),
                None => look(chat, name, &read_lines(&self.folder, &chat.id)),
            }
        }
    }

    /// How many people are in a group, and how many of them are others than the
    /// person. None while that is not known.
    pub fn people_in(&self, group: &str) -> Option<(usize, usize)> {
        let members = &self.chat(group)?.members;
        let others = members.iter().filter(|member| !self.is_me(&member.id)).count();
        (!members.is_empty()).then_some((members.len(), others))
    }

    /// The newest messages of a chat, oldest of them first.
    pub fn newest(&mut self, chat: &str, most: usize) -> Vec<Line> {
        let chat = self.resolve(chat);
        let lines = self.lines_mut(&chat);
        lines[lines.len().saturating_sub(most)..].to_vec()
    }
}
