//! Sending. What is written shows in its chat at once, on its way, and goes as
//! soon as WhatsApp is connected: each message has its id before it is sent, so
//! one sent again after the connection went is the same message. One deleted
//! before it went never goes.

use std::{collections::VecDeque, path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use super::{
    Client,
    files::Attached,
    helper::Refusal,
    now,
    store::{Line, Lines},
};

/// Sending a file uploads it first.
const SEND_WITHIN: Duration = Duration::from_secs(300);
/// How long a lost connection may take to say it is lost.
const LOST: Duration = Duration::from_secs(1);
/// How many pictures and videos WhatsApp's apps send as one album at least.
const ALBUM: usize = 2;

/// A file to send, as the page describes it: what it is, and what it looks like.
struct Going {
    attached: Attached,
    /// What the message says it carries, with which the helper sends it too.
    media: Value,
    caption: String,
}

impl Going {
    fn of(client: &Client, v: &Value) -> Result<Self> {
        let attached = client.files.attached(v["token"].as_str().context("which file?")?)?;
        let kind = match v["as"].as_str() {
            Some("document") => "document",
            Some("sticker") if attached.mime == "image/webp" => "sticker",
            _ => attached.kind,
        };
        let (seconds, waveform) = attached.voice.clone().unzip();
        let media = json!({
            "path": attached.path, "kind": kind, "mime": attached.mime, "name": attached.name, "size": attached.size,
            "width": v["width"], "height": v["height"], "thumb": v["thumb"],
            "seconds": seconds.map_or_else(|| v["seconds"].clone(), |seconds| json!(seconds)),
            "waveform": waveform.map(|bars| super::base64(&bars)),
        });
        Ok(Self { attached, media, caption: v["caption"].as_str().unwrap_or_default().trim().to_owned() })
    }

    fn in_an_album(&self) -> bool {
        matches!(self.media["kind"].as_str(), Some("image" | "video"))
    }
}

/// A message on its way.
struct Delivery {
    chat: String,
    id: String,
    order: Value,
    /// The account it is from, as [`Client::account`] counts them.
    account: u64,
    /// The helper was asked to send it, and has not answered.
    going: bool,
    /// Deleted since the helper was asked.
    taken_back: bool,
}

/// Messages on their way, in the order written: the first is the next to go, and
/// stays until WhatsApp has it. Words have one queue and files another, so that
/// words do not wait for a video to upload.
#[derive(Default)]
pub struct Queue {
    waiting: VecDeque<Delivery>,
    busy: bool,
}

impl Queue {
    /// Whether any message waits. Whoever sends them ends when none does.
    fn has_more(&mut self) -> bool {
        self.busy = !self.waiting.is_empty();
        self.busy
    }

    /// The next message of this account to go: its chat, its id and the order.
    fn next(&mut self, account: u64) -> Option<(String, String, Value)> {
        // Unlinked meanwhile: another account may be linked now, and the others are not from it.
        self.waiting.retain(|delivery| delivery.account == account);
        let next = self.waiting.front_mut()?;
        next.going = true;
        Some((next.chat.clone(), next.id.clone(), next.order.clone()))
    }

    /// The person deleted a message: one that waits goes from here, and one that the helper has is marked.
    fn take_back(&mut self, id: &str) {
        let Some(at) = self.waiting.iter().position(|delivery| delivery.id == id) else { return };
        if self.waiting[at].going {
            self.waiting[at].taken_back = true;
            return;
        }
        let Some(Delivery { order, .. }) = self.waiting.remove(at) else { return };
        // Its album has one fewer, if it was not told of yet, and is none without any.
        let Some(album) = self.waiting.iter().position(|delivery| !delivery.going && order["album"] == json!(delivery.id)) else { return };
        let left = &mut self.waiting[album].order;
        let kind = if order["file"]["kind"] == "video" { "videos" } else { "images" };
        left[kind] = json!(left[kind].as_u64().unwrap_or_default().saturating_sub(1));
        if left["images"] == 0 && left["videos"] == 0 {
            self.waiting.remove(album);
        }
    }

    /// The helper answered about the first one, which stays if it goes `again`. Whether it was deleted meanwhile.
    fn answered(&mut self, again: bool) -> bool {
        let taken_back = self.waiting.front().is_some_and(|delivery| delivery.taken_back);
        match self.waiting.front_mut() {
            Some(next) if again && !taken_back => next.going = false,
            _ => drop(self.waiting.pop_front()),
        }
        taken_back
    }
}

/// An id for a new message, as WhatsApp's own apps make them.
fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let unique = format!("{nanos}/{}/{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    format!("3EB0{}", blake3::hash(unique.as_bytes()).to_hex()[..18].to_uppercase())
}

impl Client {
    /// Sends words, files with their captions, or either in answer to a message.
    pub async fn send(self: &Arc<Self>, chat: &str, v: &Value) -> Result<Value> {
        ensure!(self.linked(), "Orither is not linked to WhatsApp");
        let text = v["text"].as_str().unwrap_or_default().trim_end().to_owned();
        let files = v["files"].as_array().into_iter().flatten().map(|file| Going::of(self, file));
        let files: Vec<Going> = files.collect::<Result<_>>()?;
        ensure!(!text.trim().is_empty() || !files.is_empty(), "Nothing to send");
        let chat = self.store().begin(chat);
        let quote = match v["quote"].as_str() {
            Some(id) => Some(self.store().line(&chat, id).context("The message you answer is gone")?),
            None => None,
        };
        let mentions = v["mentions"].clone();
        if let Some(chat) = self.store().chat_mut(&chat) {
            chat.draft.clear();
        }

        let mut ids = Vec::new();
        let album = files.iter().filter(|file| file.in_an_album()).count() >= ALBUM;
        let album = album.then(|| {
            let count = |kind: &str| files.iter().filter(|file| file.media["kind"] == kind).count();
            let id = new_id();
            self.deliver(&chat, &id, json!({ "do": "album", "images": count("image"), "videos": count("video") }), true);
            id
        });
        if !text.trim().is_empty() {
            ids.push(self.go(&chat, &text, quote.as_ref(), &mentions, None, None));
        }
        for file in &files {
            // The words come first, and carry the answer; without them, the first file does.
            let quote = quote.as_ref().filter(|_| ids.is_empty());
            let album = album.as_deref().filter(|_| file.in_an_album());
            ids.push(self.go(&chat, &file.caption, quote, &Value::Null, Some(file), album));
        }
        for file in v["files"].as_array().into_iter().flatten() {
            self.files.detach(file["token"].as_str().unwrap_or_default());
        }
        Ok(json!({ "chat": chat, "ids": ids }))
    }

    /// Puts one message in its chat, on its way.
    fn go(
        self: &Arc<Self>,
        chat: &str,
        text: &str,
        quote: Option<&Line>,
        mentions: &Value,
        file: Option<&Going>,
        album: Option<&str>,
    ) -> String {
        let id = new_id();
        let disappears = self.store().chat(chat).map_or(0, |chat| chat.disappears);
        let expires = (disappears > 0).then_some(disappears);
        let mut order = json!({ "do": "send", "text": text, "album": album, "mentions": mentions, "disappears": disappears });
        let mut shown = json!({ "expires": expires, "id": id, "text": text, "at": now(), "mine": true, "state": "sending", "album": album, "mentions": mentions });
        if let Some(line) = quote {
            order["quote"] = json!({ "id": line.id, "from_id": line.from_id, "mine": line.mine, "raw": line.raw });
            shown["quote"] = json!({ "id": line.id, "from_id": line.from_id, "text": line.said(), "kind": line.kind() });
        }
        let heavy = file.is_some();
        if let Some(file) = file {
            let mut media = file.media.clone();
            // Kept under the message, to show it and to send it again, wherever it came from.
            let kept = self.files.path(chat, &id, &media);
            self.files.keep(&file.attached.path, &kept);
            media["path"] = json!(kept);
            order["file"] = media.clone();
            if let Some(media) = media.as_object_mut() {
                media.remove("path");
            }
            shown["media"] = media;
        }
        let applied = self.store().add_mine(chat, Line::from_event(&shown));
        self.changed(applied.changed);
        self.deliver(chat, &id, order, heavy);
        id
    }

    /// Hands a message to WhatsApp, in its turn, once there is a connection.
    fn deliver(self: &Arc<Self>, chat: &str, id: &str, mut order: Value, heavy: bool) {
        (order["chat"], order["id"]) = (json!(chat), json!(id));
        let account = self.account();
        let busy = {
            let mut queue = self.queue(heavy);
            let delivery = Delivery { chat: chat.to_owned(), id: id.to_owned(), order, account, going: false, taken_back: false };
            queue.waiting.push_back(delivery);
            std::mem::replace(&mut queue.busy, true)
        };
        if !busy {
            let client = self.clone();
            super::spawn(async move { client.send_waiting(heavy).await });
        }
    }

    async fn send_waiting(self: Arc<Self>, heavy: bool) {
        while self.queue(heavy).has_more() {
            self.online().await;
            let account = self.account();
            let Some((chat, id, order)) = self.queue(heavy).next(account) else { continue };
            let sent = self.ask_within(order, SEND_WITHIN).await;
            let (went, mut again) = (sent.is_ok(), false);
            if let Err(err) = &sent {
                // Time for a connection that is lost to say so: then it is sent again.
                tokio::time::sleep(LOST).await;
                let offline = err.downcast_ref::<Refusal>().is_some_and(|refusal| refusal.kind == "offline");
                again = offline || !self.is_online();
            }
            // Its state first: whoever deletes it finds it still here, or sent.
            if !again {
                self.delivered(&chat, &id, sent);
            }
            // It went in the moment it was deleted, so it is taken from everybody again.
            if self.queue(heavy).answered(again) && went {
                self.deliver(&chat, &id, json!({ "do": "delete", "mine": true }), heavy);
            }
        }
    }

    /// The person deletes this message: if it has not gone, it never goes.
    pub(super) fn take_back(self: &Arc<Self>, id: &str) {
        for heavy in [false, true] {
            self.queue(heavy).take_back(id);
        }
    }

    fn delivered(self: &Arc<Self>, chat: &str, id: &str, sent: Result<Value>) {
        let applied = self.store().change(chat, id, |line| match sent {
            Ok(answer) => {
                let mut kept = Line::from_event(&answer["line"]);
                line.raw = kept.raw.take();
                line.from_id = kept.from_id;
                line.link = kept.link;
                line.error = None;
                // A receipt may have come before the answer.
                if matches!(line.state.as_deref(), Some("sending" | "failed")) {
                    line.state = Some("sent".into());
                }
            }
            Err(err) => {
                tracing::warn!("sending a WhatsApp message: {err:#}");
                line.state = Some("failed".into());
                line.error = Some(format!("{err}"));
            }
        });
        self.changed(applied.changed);
    }

    /// Sends a message that failed once more: the same one, by its id.
    pub fn again(self: &Arc<Self>, chat: &str, id: &str) -> Result<()> {
        let chat = self.store().resolve(chat);
        let line = self.store().line(&chat, id).context("That message is gone")?;
        ensure!(line.state.as_deref() == Some("failed"), "That message was sent");
        let disappears = self.store().chat(&chat).map_or(0, |chat| chat.disappears);
        let mut order = json!({ "do": "send", "text": line.text, "album": line.album, "mentions": line.mentions, "disappears": disappears });
        if let Some(answered) = line.quote.as_ref().and_then(|quote| quote["id"].as_str()) {
            let quoted = self.store().line(&chat, answered);
            if let Some(line) = quoted {
                order["quote"] = json!({ "id": line.id, "from_id": line.from_id, "mine": line.mine, "raw": line.raw });
            }
        }
        if let Some(mut media) = line.media.clone() {
            let path: PathBuf = self.files.path(&chat, id, &media);
            ensure!(path.is_file(), "The file is no longer here. Choose it again.");
            media["path"] = json!(path);
            order["file"] = media;
        }
        let applied = self.store().change(&chat, id, |line| {
            line.state = Some("sending".into());
            line.error = None;
        });
        self.changed(applied.changed);
        self.deliver(&chat, id, order, line.media.is_some());
        Ok(())
    }

    /// Sends a message on to other chats.
    pub async fn forward(self: &Arc<Self>, chat: &str, id: &str, to: &[String]) -> Result<()> {
        let line = self.store().line(chat, id).context("That message is gone")?;
        let Some(raw) = line.raw.filter(|_| line.media.is_some() || !line.text.is_empty()) else {
            bail!("Forward this one from your phone");
        };
        ensure!(!to.is_empty(), "Choose who to forward it to");
        let from = self.store().resolve(chat);
        for to in to {
            let to = self.store().begin(to);
            let answer = self.ask_within(json!({ "do": "forward", "chat": to, "from": from, "raw": raw }), SEND_WITHIN).await?;
            let mut sent = Line::from_event(&answer["line"]);
            ensure!(!sent.id.is_empty(), "WhatsApp did not say it was sent");
            sent.mine = true;
            if let (Some(kept), Some(media)) = (self.kept_file(chat, id), &sent.media) {
                self.files.keep(&kept, &self.files.path(&to, &sent.id, media));
            }
            let applied = self.store().add_mine(&to, sent);
            self.changed(applied.changed);
        }
        Ok(())
    }

    /// Keeps what was typed and not sent, for the next time the chat is open.
    pub fn draft(self: &Arc<Self>, chat: &str, text: &str) {
        let changed = {
            let mut store = self.store();
            let before = store.chat(chat).map(|chat| chat.draft.clone()).unwrap_or_default();
            let text = if text.trim().is_empty() { "" } else { text };
            if before == text {
                return;
            }
            let id = store.begin(chat);
            if let Some(chat) = store.chat_mut(&id) {
                chat.draft = text.to_owned();
            }
            id
        };
        self.changed(vec![(changed, Lines::None)]);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids_are_as_whatsapps_apps_make_them_and_no_two_alike() {
        let (a, b) = (super::new_id(), super::new_id());
        assert!(a.starts_with("3EB0") && a.len() == 22 && a.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
