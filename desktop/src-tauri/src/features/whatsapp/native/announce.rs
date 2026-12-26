//! Telling of new messages on the desktop, as WhatsApp's apps do: one
//! notification for each chat, however many messages came together, none for
//! what was read elsewhere meanwhile, and none for a muted or archived chat
//! unless the message speaks to the person. A chat's next notification takes
//! the place of the one before, so it tells of all of them that are unread.
//!
//! What waited while Orither was away is not news one by one. The first
//! connection after Orither starts tells of none of it, as the chats show what
//! is unread; after a lost connection, one notification says what came.

use std::{collections::BTreeMap, fs, sync::Arc, time::{Duration, Instant}};

use super::{Client, Mode, Note, now, spawn};

/// Messages are told of together once none has come for this long,
const GATHER: Duration = Duration::from_millis(800);
/// or this long after the first of them, if they do not stop.
const GATHER_MOST: Duration = Duration::from_secs(3);
/// How long the messages that waited may take to all come, if WhatsApp does not
/// say that they have.
const SETTLE: Duration = Duration::from_secs(20);
/// For this long after the first connection, what waited may still trickle in.
const STRAGGLERS: Duration = Duration::from_secs(60);
/// With new messages in more chats than this at once, one notification says so.
const AT_ONCE: usize = 3;
/// How many of a chat's new messages its notification shows.
const LINES: usize = 4;

/// New messages by chat, to tell of.
type News = BTreeMap<String, Vec<String>>;

#[derive(Default)]
pub struct Announcer {
    /// Came while Orither runs.
    live: News,
    /// When the first of those came, and the latest, while they gather.
    gathering: Option<(Instant, Instant)>,
    /// Told of already, and unread when they were.
    told: News,
    /// Waited for a connection.
    missed: News,
    settling: bool,
    /// When Orither first caught up since it started.
    since: Option<Instant>,
}

#[cfg(test)]
impl Announcer {
    pub fn started_long_ago(&mut self) {
        self.since = Instant::now().checked_sub(STRAGGLERS);
    }

    /// Whether everything that came is told of.
    pub fn is_quiet(&self) -> bool {
        self.gathering.is_none()
    }
}

impl Client {
    /// A message came that nobody read yet. `waited`: while there was no connection.
    pub(super) fn new_message(self: &Arc<Self>, chat: &str, id: &str, waited: bool) {
        let mut announcer = self.announcer();
        let now = Instant::now();
        let already = if waited {
            std::mem::replace(&mut announcer.settling, true)
        } else {
            let first = announcer.gathering.filter(|_| !announcer.live.is_empty()).map_or(now, |(first, _)| first);
            announcer.gathering.replace((first, now)).is_some()
        };
        let into = if waited { &mut announcer.missed } else { &mut announcer.live };
        into.entry(chat.to_owned()).or_default().push(id.to_owned());
        drop(announcer);
        if already {
            return;
        }
        let client = self.clone();
        spawn(async move {
            if waited {
                tokio::time::sleep(SETTLE).await;
                client.caught_up();
            } else {
                client.gather().await;
            }
        });
    }

    /// Tells of what comes in, once it paused, until there is nothing left to tell of.
    async fn gather(&self) {
        loop {
            let (left, live) = {
                let mut announcer = self.announcer();
                let Some((first, latest)) = announcer.gathering.filter(|_| !announcer.live.is_empty()) else {
                    announcer.gathering = None;
                    return;
                };
                let left = (latest + GATHER).min(first + GATHER_MOST).saturating_duration_since(Instant::now());
                (left, if left.is_zero() { std::mem::take(&mut announcer.live) } else { News::new() })
            };
            if left.is_zero() {
                self.tell(live, AT_ONCE);
            } else {
                tokio::time::sleep(left).await;
            }
        }
    }

    /// All that waited has come.
    pub(super) fn caught_up(&self) {
        let missed = {
            let mut announcer = self.announcer();
            announcer.settling = false;
            let missed = std::mem::take(&mut announcer.missed);
            let first = announcer.since.get_or_insert_with(Instant::now).elapsed() < STRAGGLERS;
            if first { News::new() } else { missed }
        };
        self.tell(missed, 1);
    }

    /// Tells of these messages, those still unread: a notification for each chat, or, with more
    /// than `most` chats, one for all.
    fn tell(&self, news: News, most: usize) {
        let viewing = {
            let inner = self.lock();
            if !inner.settings.notify || inner.settings.mode != Mode::Native {
                return;
            }
            inner.viewing.clone()
        };
        let mut notes = Vec::new();
        let mut count = 0;
        {
            let mut store = self.store();
            for (chat, ids) in news {
                let Some(kept) = store.chat(&chat).cloned() else { continue };
                if viewing.as_deref() == Some(kept.id.as_str()) {
                    continue;
                }
                let still = |id: &&String| kept.unseen.iter().any(|unseen| unseen.id == **id);
                let mut unread: Vec<_> = ids.iter().filter(still).filter_map(|id| store.line(&chat, id)).collect();
                if kept.muted(now()) || kept.archived {
                    unread.retain(|line| kept.kind == "group" && store.speaks_to_me(line));
                }
                if unread.is_empty() {
                    continue;
                }
                count += unread.len();
                // With those told of before that nobody read since: this notification takes the place of theirs.
                let mut announcer = self.announcer();
                let told = announcer.told.entry(kept.id.clone()).or_default();
                let mut all: Vec<_> = told.iter().filter(still).filter_map(|id| store.line(&chat, id)).collect();
                all.append(&mut unread);
                let unread = all;
                *told = unread.iter().map(|line| line.id.clone()).collect();
                drop(announcer);
                let shown = &unread[unread.len().saturating_sub(LINES)..];
                let said = shown.iter().map(|line| {
                    let said = store.naming(line, &line.said());
                    if kept.kind == "group" { format!("{}: {said}", store.sender(line)) } else { said }
                });
                let text = said.collect::<Vec<_>>().join("\n");
                let title = store.title(&kept);
                let title = if unread.len() > 1 { format!("{title} ({} messages)", unread.len()) } else { title };
                let picture = self.picture_path(&kept.id);
                let picture = fs::metadata(&picture).is_ok_and(|meta| meta.len() > 0).then_some(picture);
                notes.push(Note { chat: Some(kept.id), title, text, picture });
            }
        }
        if notes.len() > most {
            let text = format!("{count} new messages in {} chats", notes.len());
            notes = vec![Note { chat: None, title: "WhatsApp".into(), text, picture: None }];
        }
        for note in notes {
            self.outside.notify(note);
        }
    }
}
