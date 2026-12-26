//! One message, as Orither keeps it.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Reaction {
    pub from_id: String,
    #[serde(default)]
    pub mine: bool,
    pub emoji: String,
}

/// Someone's vote in a poll: the answers they chose, by their words.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Vote {
    pub voter: String,
    #[serde(default)]
    pub mine: bool,
    pub answers: Vec<String>,
}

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
    /// The album it is part of, by the id of the album's own message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// The preview of a link in it, as its sender's app made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Value>,
    /// The people it names, by id: "@…" in its text is one of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<String>,
    /// The message it answers: its id, who wrote it, its words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<Reaction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub votes: Vec<Vote>,
    /// For the person's own: sending, failed, sent, delivered, read or played.
    /// For a voice message of someone else's: played, once listened to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Why sending it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// In a group, how far each member got with the person's own message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reached: Vec<(String, u8)>,
    /// What only the phone shows, in words, such as "View once message".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<String>,
    /// Came unreadable, and was asked for again: the message itself follows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waiting: bool,
    /// When it disappears, in a chat whose messages do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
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

/// The states of the person's own message, each further than the one before.
const STATES: [&str; 4] = ["sent", "delivered", "read", "played"];

/// How far a message got, as a number; 0 for one not sent yet.
pub fn rank(state: Option<&str>) -> u8 {
    STATES.iter().position(|known| Some(*known) == state).map_or(0, |at| at as u8 + 1)
}

pub fn state_at(rank: u8) -> Option<&'static str> {
    STATES.get(usize::from(rank).checked_sub(1)?).copied()
}

impl Line {
    pub fn from_event(v: &Value) -> Self {
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        let some = |key: &str| Some(v[key].clone()).filter(|value| !value.is_null());
        let words = |list: &Value| {
            list.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>()
        };
        let reactions = v["reactions"].as_array().into_iter().flatten().filter_map(|r| {
            let emoji = r["emoji"].as_str().filter(|emoji| !emoji.is_empty())?;
            Some(Reaction {
                from_id: r["from_id"].as_str().unwrap_or_default().into(),
                mine: r["mine"] == true,
                emoji: emoji.into(),
            })
        });
        let votes = v["votes"].as_array().into_iter().flatten().map(|vote| Vote {
            voter: vote["voter"].as_str().unwrap_or_default().into(),
            mine: vote["mine"] == true,
            answers: words(&vote["answers"]),
        });
        Self {
            id: text("id"),
            from_id: text("from_id"),
            from_name: text("from_name"),
            mine: v["mine"] == true,
            text: text("text"),
            at: v["at"].as_i64().unwrap_or_default(),
            media: some("media"),
            album: v["album"].as_str().map(str::to_owned),
            link: some("link"),
            mentions: words(&v["mentions"]),
            quote: some("quote"),
            reactions: reactions.collect(),
            votes: votes.collect(),
            state: v["state"].as_str().map(str::to_owned),
            elsewhere: v["elsewhere"].as_str().map(str::to_owned),
            waiting: v["unread_yet"] == true,
            expires_at: v["expires"].as_i64().map(|seconds| v["at"].as_i64().unwrap_or_default() + seconds * 1_000),
            forwarded: v["forwarded"] == true,
            raw: v["raw"].as_str().map(str::to_owned),
            ..Self::default()
        }
    }

    /// Takes over what was heard of the message since it first came: it may come
    /// again, from the history or once it could be read.
    pub fn keep_from(&mut self, kept: Line) {
        if self.reactions.is_empty() {
            self.reactions = kept.reactions;
        }
        if self.votes.is_empty() {
            self.votes = kept.votes;
        }
        if rank(kept.state.as_deref()) > rank(self.state.as_deref()) {
            self.state = kept.state;
        }
        if kept.deleted {
            self.delete();
        } else if kept.edited && !self.edited {
            (self.text, self.mentions, self.link) = (kept.text, kept.mentions, kept.link);
        }
        self.edited |= kept.edited;
        self.reached = kept.reached;
        self.expires_at = self.expires_at.or(kept.expires_at);
        self.album = self.album.take().or(kept.album);
    }

    /// Deleted for everyone: that there was a message is all that stays.
    pub fn delete(&mut self) {
        self.deleted = true;
        self.text.clear();
        (self.media, self.quote, self.raw, self.link) = (None, None, None, None);
        (self.album, self.elsewhere, self.waiting) = (None, None, false);
        self.mentions.clear();
        self.reactions.clear();
        self.votes.clear();
    }

    pub fn kind(&self) -> Option<&str> {
        self.media.as_ref().and_then(|media| media["kind"].as_str())
    }

    /// What it says, in words, for a notification: its text, or what it carries.
    pub fn said(&self) -> String {
        if self.deleted {
            return "This message was deleted".into();
        }
        if self.waiting {
            return "Waiting for this message".into();
        }
        if let Some(what) = self.elsewhere.as_ref().filter(|_| self.text.is_empty()) {
            return format!("{what} (open it on your phone)");
        }
        let media = |key: &str| self.media.as_ref().and_then(|media| media[key].as_str()).filter(|text| !text.is_empty());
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
            Some("document") => media("name").unwrap_or("Document"),
            _ => "",
        };
        match (carries, self.text.trim()) {
            ("", text) => text.to_owned(),
            (carries, "") => carries.to_owned(),
            (carries, text) => format!("{carries}: {text}"),
        }
    }
}
