//! For tries on a real account: what a copy of Orither whose helper has its
//! guard on ([`helper::guarded`]) does when told so from outside, in place of
//! clicks in its window. In debug builds only. It listens at
//! `$XDG_RUNTIME_DIR/orither/whatsapp.sock` in the way of the control channel
//! ([`control`]), and `tools/testbed/whatsapp.py` speaks with it.
//!
//! It acts only in the chats the helper says its guard allows, and the helper
//! refuses all others once more. Of everything else it tells shapes: how many
//! there are, of which kind, whether they loaded. Never a word, a name or a
//! number, and an id only of the one chat that has the name asked for.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, MutexGuard, PoisonError},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use async_trait::async_trait;
use serde_json::{Value, json};

use super::{Client, helper::Refusal, now, record, store::Line};
use crate::agents::control;

/// How long a message may take to be sent before its state is told as it is.
const SENT_WITHIN: Duration = Duration::from_secs(180);
/// How many files one order fetches at most, and the rest between two: as someone scrolls, not all at once.
const FETCHED: usize = 25;
const BETWEEN: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 1_500 });
/// How many of a chat's newest messages are told of at most.
const LAST: usize = 50;

#[derive(Default)]
pub struct Tries {
    /// The chats the helper's guard allows, once it said so.
    allowed: Option<Vec<String>>,
    /// The files that did not come, by their messages: the reason, in the helper's word for it.
    failed: HashMap<(String, String), String>,
}

struct Obeys(Arc<Client>);

#[async_trait]
impl control::Runner for Obeys {
    async fn run(&self, name: String, arguments: Value, _client: String) -> Result<Vec<Value>, String> {
        self.0.try_out(&name, &arguments).await.map(|told| vec![told]).map_err(|err| format!("{err:#}"))
    }
}

/// What a message is, without what it says.
fn shape(line: &Line) -> &str {
    match line.kind() {
        _ if line.deleted => "deleted",
        _ if line.waiting => "not readable yet",
        _ if line.elsewhere.is_some() => "on the phone only",
        Some(kind) => kind,
        None => "text",
    }
}

fn count(counts: &mut BTreeMap<String, u32>, what: &str) {
    *counts.entry(what.to_owned()).or_default() += 1;
}

/// Why something did not work, in one word, as what WhatsApp says may name people.
fn why(err: &anyhow::Error) -> String {
    let kind = err.downcast_ref::<Refusal>().map(|refusal| refusal.kind.as_str());
    match kind.filter(|kind| !kind.is_empty()) {
        Some(kind) => kind.to_owned(),
        None if err.to_string().contains("too long") => "no answer in time".into(),
        None if err.to_string().contains("did not get what fetching it needs") => "unreadable".into(),
        None => "other".into(),
    }
}

impl Client {
    fn tries(&self) -> MutexGuard<'_, Tries> {
        self.tries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The helper said that its guard is on, and which chats it allows.
    pub(super) fn guard_allows(&self, v: &Value) {
        let chats = v["allowed"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned);
        self.tries().allowed = Some(chats.collect());
    }

    /// Obeys orders from outside from now on.
    pub(super) fn listen_to_tries(self: &Arc<Self>) {
        let client = self.clone();
        super::spawn(async move {
            let path = control::default_path().map(|path| path.with_file_name("whatsapp.sock"));
            match path.context("no runtime folder").and_then(|path| control::listen_at(path, Arc::new(Obeys(client)))) {
                Ok(path) => tracing::info!("WhatsApp: a copy for tries, which obeys at {}", path.display()),
                Err(err) => tracing::warn!("WhatsApp: a copy for tries that cannot be reached: {err:#}"),
            }
        });
    }

    /// The chat an order names, if the guard allows it.
    fn allowed(&self, v: &Value) -> Result<String> {
        let chat = v["chat"].as_str().context("which chat?")?;
        let store = self.store();
        let chat = store.resolve(chat);
        let ids = store.ids(&chat);
        let tries = self.tries();
        let listed = tries.allowed.iter().flatten().any(|allowed| ids.contains(allowed));
        ensure!(listed, "The guard does not allow that chat");
        Ok(chat)
    }

    pub(super) async fn try_out(self: &Arc<Self>, what: &str, v: &Value) -> Result<Value> {
        let text = |key: &str| v[key].as_str().unwrap_or_default();
        let known = self.tries().allowed.as_ref().map(Vec::len);
        if what == "status" {
            let status = self.status();
            return Ok(json!({
                "state": status["state"], "linked": status["linked"], "step": status["step"], "error": status["error"],
                "guard": known.is_some(), "allowed": known,
            }));
        }
        if what == "link" {
            // Once more too, when nobody scanned the code before it ran out.
            self.link(None)?;
            return Ok(json!({}));
        }
        ensure!(known.is_some(), "The helper has not said that its guard is on");
        match what {
            "find" => return Ok(self.named(text("name"))),
            "prove" => return self.prove().await,
            "shapes" => return Ok(self.shapes()),
            "fetch" => {
                let (most, days) = (v["count"].as_u64().unwrap_or(5) as usize, v["days"].as_i64().unwrap_or(i64::MAX));
                return self.fetch_some(text("kind"), most, days).await;
            }
            "unlink" => return self.unlink().await,
            _ => {}
        }
        let chat = self.allowed(v)?;
        match what {
            "send" => return self.send_out(&chat, v).await,
            // In the window, which marks it as read.
            "show" => {
                self.outside.tell("open", json!({ "chat": chat }));
                return Ok(json!({}));
            }
            "last" => {
                let most = v["count"].as_u64().map_or(10, |n| n as usize).min(LAST);
                let lines = self.store().newest(&chat, most);
                return Ok(json!({ "messages": lines.iter().map(|line| self.shown(&chat, line)).collect::<Vec<_>>() }));
            }
            "state" => {}
            "react" => self.react(&chat, text("id"), text("emoji")).await?,
            "edit" => self.edit(&chat, text("id"), text("text")).await?,
            "delete" => self.delete(&chat, text("id"), v["everyone"] != false).await?,
            _ => bail!("There is no order \"{what}\""),
        }
        let line = self.store().line(&chat, text("id"));
        Ok(line.map_or(json!({ "gone": true }), |line| self.shown(&chat, &line)))
    }

    /// One message of a chat allowed: what it is and how far it got, not what it says.
    fn shown(&self, chat: &str, line: &Line) -> Value {
        json!({
            "id": line.id, "kind": shape(line), "mine": line.mine, "state": line.state, "error": line.error, "at": line.at,
            "answers": line.quote.is_some(), "reactions": line.reactions.len(), "edited": line.edited,
            "album": line.album.is_some(), "file": line.media.as_ref().map(|_| self.kept_file(chat, &line.id).is_some()),
        })
    }

    /// The one chat, or the one person of the address book, with exactly this
    /// name. Of none, or of several, only how many there are. Of a group also
    /// how many people read what is sent there, and how many are others.
    fn named(&self, name: &str) -> Value {
        let store = self.store();
        let mut all: BTreeMap<String, (String, bool)> = BTreeMap::new();
        let title = |row: &Value| row["title"].as_str().unwrap_or_default().to_owned();
        for row in store.people() {
            all.insert(row["id"].as_str().unwrap_or_default().to_owned(), (title(&row), false));
        }
        for row in store.list(now()) {
            all.insert(row["id"].as_str().unwrap_or_default().to_owned(), (title(&row), true));
        }
        let like = |title: &str| title.trim().to_lowercase() == name.trim().to_lowercase();
        let alike = all.values().filter(|(title, _)| title != name && like(title)).count();
        let found: Vec<_> = all.iter().filter(|(_, (title, _))| !name.is_empty() && title == name).collect();
        let mut told = json!({ "matches": found.len(), "alike": alike });
        if let [(id, (_, chat))] = found[..] {
            told["ids"] = json!(store.ids(id));
            told["kind"] = json!(if id.ends_with("@g.us") { "group" } else { "person" });
            told["chat"] = json!(chat);
            if id.ends_with("@g.us") {
                let people = store.people_in(id);
                told["people"] = json!(people.map(|(all, _)| all));
                told["others"] = json!(people.map(|(_, others)| others));
            }
        }
        told
    }

    /// Asks the helper for what its guard must refuse, in a way nobody would
    /// notice if it did not: addressed to the person themselves, that they
    /// stopped typing, and a change to the chat that changes nothing.
    async fn prove(&self) -> Result<Value> {
        ensure!(self.is_online(), "Not connected, where a refusal proves nothing");
        let me = self.store().me.clone().unwrap_or_default().id;
        ensure!(!me.is_empty(), "Not linked");
        ensure!(!self.tries().allowed.iter().flatten().any(|chat| *chat == me), "The person's own chat is allowed, so this proves nothing");
        let mut came = BTreeMap::new();
        for order in [json!({ "do": "typing", "chat": me, "state": "paused" }), json!({ "do": "chat_set", "chat": me })] {
            let said = match self.ask(order).await {
                Ok(_) => "went through".into(),
                Err(err) if why(&err) == "guarded" => "refused by the guard".into(),
                Err(err) => format!("failed otherwise: {}", why(&err)),
            };
            count(&mut came, &said);
        }
        Ok(json!({ "guard_holds": came.len() == 1 && came.contains_key("refused by the guard"), "came": came }))
    }

    /// Sends words, files or a voice message as the window does, and waits to see how it went.
    async fn send_out(self: &Arc<Self>, chat: &str, v: &Value) -> Result<Value> {
        let mut files = Vec::new();
        for file in v["files"].as_array().into_iter().flatten() {
            let path = PathBuf::from(file["path"].as_str().context("which file?")?);
            let attached = if file["as"] == "voice" { self.voice_of(&path)? } else { self.files.attach_paths(&[path])?.remove(0) };
            let mut file = file.clone();
            file["token"] = attached["token"].clone();
            files.push(file);
        }
        let mut body = json!({ "text": v["text"], "files": files });
        if v["quote"].is_string() {
            body["quote"] = v["quote"].clone();
        }
        let sent = self.send(chat, &body).await?;
        let ids: Vec<String> = sent["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
        let lines = || ids.iter().filter_map(|id| self.store().line(chat, id)).collect::<Vec<_>>();
        let gone = async {
            while lines().iter().any(|line| line.state.as_deref() == Some("sending")) {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        let _ = tokio::time::timeout(SENT_WITHIN, gone).await;
        Ok(json!({ "messages": lines().iter().map(|line| self.shown(chat, line)).collect::<Vec<_>>() }))
    }

    /// A voice message from raw samples, 16 bits each, one channel, at the rate a microphone's come.
    fn voice_of(&self, path: &Path) -> Result<Value> {
        let bytes = fs::read(path).with_context(|| format!("{} cannot be read", path.display()))?;
        let samples: Vec<i16> = bytes.as_chunks().0.iter().map(|pair| i16::from_le_bytes(*pair)).collect();
        ensure!(!samples.is_empty(), "There is no sound in it");
        self.files.attach_voice(record::encode(&samples)?)
    }

    /// Fetches some of the files not here yet, spread from the oldest message to
    /// the newest of the last `days`: of one kind, or `people` for their
    /// pictures. Tells how many days old the ones that came and did not are.
    async fn fetch_some(self: &Arc<Self>, kind: &str, most: usize, days: i64) -> Result<Value> {
        let now = now();
        let mut wanted: Vec<(String, String, i64)> = Vec::new();
        self.store().each(|chat, _, lines| {
            if kind == "people" {
                wanted.push((chat.id.clone(), String::new(), chat.at));
            }
            let of_kind = lines.iter().filter(|line| line.kind() == Some(kind) && line.raw.is_some());
            wanted.extend(of_kind.map(|line| (chat.id.clone(), line.id.clone(), line.at)));
        });
        let old = |at: i64| (now - at) / 86_400_000;
        wanted.retain(|(chat, id, at)| old(*at) < days && (id.is_empty() || self.kept_file(chat, id).is_none()));
        wanted.sort_by_key(|(.., at)| *at);
        let (left, most) = (wanted.len(), most.clamp(1, FETCHED).min(wanted.len()));
        let (mut came, mut ages) = (BTreeMap::new(), BTreeMap::<String, Vec<i64>>::new());
        for n in 0..most {
            let (chat, id, at) = &wanted[n * (left - 1) / (most - 1).max(1)];
            let went = if id.is_empty() {
                self.picture(chat).await.map(|picture| if picture.is_some() { "came" } else { "none to show" })
            } else {
                self.file(chat, id).await.map(|_| "came")
            };
            let key = (chat.clone(), id.clone());
            let of = went.as_ref().map_or_else(why, |said| (*said).to_owned());
            ages.entry(of).or_default().push(old(*at));
            match went {
                Ok(said) => {
                    self.tries().failed.remove(&key);
                    count(&mut came, said);
                }
                Err(err) => {
                    let why = why(&err);
                    count(&mut came, &why);
                    self.tries().failed.insert(key, why);
                }
            }
            tokio::time::sleep(BETWEEN).await;
        }
        Ok(json!({ "kind": kind, "not_here_before": left, "asked": most, "came": came, "days_old": ages }))
    }

    /// The shapes of all there is: counts, and nothing that tells whose.
    fn shapes(&self) -> Value {
        let now = now();
        let [mut chats, mut names, mut unread, mut only, mut states, mut marks] = <[BTreeMap<String, u32>; 6]>::default();
        let mut kinds: BTreeMap<String, u32> = BTreeMap::new();
        let mut files: Vec<(String, String, String, bool)> = Vec::new();
        let (mut all, mut oldest) = (0, now);
        self.store().each(|chat, name, lines| {
            count(&mut chats, &chat.kind);
            count(&mut names, name);
            if chat.unread() > 0 || chat.marked {
                let quiet = if chat.archived { "chats, archived" } else if chat.muted(now) { "chats, muted" } else { "chats" };
                count(&mut unread, quiet);
                *unread.entry("messages".into()).or_default() += chat.unread();
            }
            all += lines.len();
            for line in lines {
                oldest = oldest.min(line.at);
                count(&mut kinds, shape(line));
                if let Some(what) = &line.elsewhere {
                    count(&mut only, what);
                }
                if line.mine {
                    count(&mut states, line.state.as_deref().unwrap_or("none"));
                }
                for (is, what) in [
                    (line.quote.is_some(), "answers"), (!line.reactions.is_empty(), "with reactions"), (line.edited, "edited"),
                    (line.forwarded, "forwarded"), (line.album.is_some(), "in an album"), (line.link.is_some(), "with a link's preview"),
                    (line.expires_at.is_some(), "disappearing"),
                    (matches!(line.kind(), Some("image" | "video")) && line.media.as_ref().is_some_and(|media| media["thumb"].is_string()), "pictures and videos with a small preview"),
                ] {
                    if is {
                        count(&mut marks, what);
                    }
                }
                if let Some(kind) = line.kind().filter(|_| !line.deleted) {
                    files.push((chat.id.clone(), line.id.clone(), kind.to_owned(), line.raw.is_some()));
                }
            }
        });
        let badge = self.store().total_unread(now);
        let mut loaded: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
        for (chat, id, kind, can) in files {
            if ["location", "contact", "poll"].contains(&kind.as_str()) {
                continue;
            }
            let failed = self.tries().failed.get(&(chat.clone(), id.clone())).cloned();
            let how = match failed {
                _ if self.kept_file(&chat, &id).is_some() => "here".to_owned(),
                Some(why) => format!("failed: {why}"),
                None if can => "not fetched yet".to_owned(),
                None => "cannot be fetched".to_owned(),
            };
            count(loaded.entry(kind).or_default(), &how);
        }
        json!({
            "chats": chats, "chats_known_by": names, "unread": unread, "badge": badge, "messages": all,
            "oldest_days_ago": (now - oldest) / 86_400_000, "kinds": kinds, "files": loaded, "on_the_phone_only": only,
            "mine_by_state": states, "marks": marks,
        })
    }
}
