//! Windows lets any program capture the screens and asks nobody. So Orither asks the person,
//! in its own window, before a phone sees them, and the tray shows which phones do.
//!
//! Once is for as long as the phone stays, Always is kept with the time the phone was linked,
//! so that a phone linked anew is asked about anew. One that the cable showed to be the same phone
//! keeps its Always, see [`Platform::replaced`].

use std::{collections::HashMap, sync::Mutex, time::Duration};

use anyhow::{Context, Result, anyhow, bail};
use orither_link::{Peer, PeerId};
use orither_monitor::screens::Screens;
use serde::Deserialize;
use serde_json::{Value, json};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::oneshot;

use super::ID;
use crate::{features::Phone, preferences, tray};

/// The phones the person said Always to, by id, with when each was linked.
const ALLOWED: &str = "screens-allowed";
/// How long the person has to answer, as with the desktop's dialog on Linux.
const ANSWER_WITHIN: Duration = Duration::from_secs(120);
/// How long the phone stays ignored after a question that nobody answered. The window shows it for a
/// moment more, and a click then would answer the next one, which the phone may ask at once.
const STILL_SHOWS: Duration = Duration::from_secs(1);
const TOO_OLD: &str = "This computer's Windows cannot show its screens to a phone. It needs Windows 10 version 1903 or later.";
const REFUSED: &str = "Your computer did not allow it. Try again, and allow it there.";
const UNANSWERED: &str = "Nobody answered on your computer. Try again, and allow it there.";

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Answer {
    Once,
    Always,
    Deny,
}

pub struct Platform {
    phone: Phone,
    /// The phones the person is being asked about.
    asking: Mutex<HashMap<PeerId, oneshot::Sender<Answer>>>,
    watching: Mutex<Vec<PeerId>>,
}

/// Takes the question back when it is over, answered or not.
struct Question<'a>(&'a Platform, PeerId);

impl Drop for Question<'_> {
    fn drop(&mut self) {
        // Not the one of the same phone that asked again since.
        self.0.asking.lock().unwrap().retain(|peer, answer| *peer != self.1 || !answer.is_closed());
        self.0.changed();
    }
}

impl Platform {
    pub fn new(phone: Phone) -> Self {
        Self { phone, asking: Mutex::default(), watching: Mutex::default() }
    }

    /// Why this computer cannot share its screens, when it cannot.
    pub async fn blocked(&self) -> Option<&'static str> {
        (!orither_monitor::windows::supported()).then_some(TOO_OLD)
    }

    pub async fn open(&self, peer: &PeerId) -> Result<Screens> {
        if let Some(why) = self.blocked().await {
            bail!(why);
        }
        let known = self.known(peer).context("that phone is not linked")?;
        if self.allowed().get(&peer.to_string()) != Some(&known.paired_at) {
            self.ask(&known).await?;
            // It may have gone while the person thought about it.
            self.phone.session_of(peer)?;
        }
        Screens::open()
    }

    async fn ask(&self, peer: &Peer) -> Result<()> {
        let ignoring = self.phone.ignore(peer.id);
        let (send, answer) = oneshot::channel();
        // A phone that asks again no longer waits for what it asked before.
        self.asking.lock().unwrap().insert(peer.id, send);
        let _question = Question(self, peer.id);
        self.changed();
        crate::show_window(&self.phone.app);
        let answered = tokio::time::timeout(ANSWER_WITHIN, answer).await;
        if !matches!(answered, Ok(Ok(_))) {
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(STILL_SHOWS).await;
                drop(ignoring);
            });
        }
        match answered {
            Ok(Ok(Answer::Once)) => Ok(()),
            Ok(Ok(Answer::Always)) => {
                let mut allowed = self.allowed();
                allowed.insert(peer.id.to_string(), peer.paired_at);
                preferences::write(&self.phone.app, ALLOWED, &allowed);
                Ok(())
            }
            Ok(_) => Err(anyhow!(REFUSED)),
            Err(_) => Err(anyhow!(UNANSWERED)),
        }
    }

    /// A phone that left, came back over another connection or shows something else no longer waits for
    /// an answer.
    pub fn no_longer_asks(&self, peer: &PeerId) {
        self.asking.lock().unwrap().remove(peer);
    }

    /// The tray's sign, and a notification for each phone that starts to see the screens, as
    /// Windows shows nothing itself.
    pub fn shared_with(&self, phones: &[PeerId]) {
        let before = std::mem::replace(&mut *self.watching.lock().unwrap(), phones.to_vec());
        for peer in phones.iter().filter(|peer| !before.contains(peer)) {
            let title = format!("{} sees this computer's screens", self.name(peer));
            let told = self.phone.app.notification().builder().title(title).body("To stop it, right-click Orither beside the clock.").show();
            if let Err(err) = told {
                tracing::warn!("saying the screens are shared: {err}");
            }
        }
        let names: Vec<String> = phones.iter().map(|peer| self.name(peer)).collect();
        tray::screens_shared_with(&self.phone.app, &names);
        self.changed();
    }

    pub fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        match method {
            "state" => Some(Ok(self.state())),
            "answer" => Some(self.answer(body)),
            "forget" => {
                self.forget(&[body["peer"].as_str().unwrap_or_default().to_owned()]);
                self.changed();
                Some(Ok(Value::Null))
            }
            _ => None,
        }
    }

    /// Orither was put back on a phone the person said Always to, and the phone has a new id with it.
    pub fn replaced(&self, old: &PeerId, new: &Peer) {
        let mut allowed = self.allowed();
        let was = allowed.remove(&old.to_string());
        if was.is_some() && was == self.known(old).map(|old| old.paired_at) {
            allowed.insert(new.id.to_string(), new.paired_at);
        }
        if was.is_some() {
            preferences::write(&self.phone.app, ALLOWED, &allowed);
            self.changed();
        }
    }

    /// Takes Always back, so that the person is asked the next time.
    pub fn forget(&self, phones: &[String]) {
        let mut allowed = self.allowed();
        allowed.retain(|peer, _| !phones.contains(peer));
        preferences::write(&self.phone.app, ALLOWED, &allowed);
    }

    fn answer(&self, body: &Value) -> Result<Value> {
        let peer: PeerId = body["peer"].as_str().context("which phone?")?.parse()?;
        let answer = Answer::deserialize(&body["answer"])?;
        // None once the question is over, such as after two minutes.
        if let Some(asked) = self.asking.lock().unwrap().remove(&peer) {
            let _ = asked.send(answer);
        }
        Ok(Value::Null)
    }

    /// Everything the UI shows: the open questions, who sees the screens now, and who may
    /// without asking.
    fn state(&self) -> Value {
        let list = |peers: Vec<PeerId>| -> Vec<Value> {
            peers.iter().map(|peer| json!({ "peer": peer.to_string(), "name": self.name(peer) })).collect()
        };
        let kept = self.allowed();
        let linked = self.phone.node.peers().into_iter().map(|status| status.peer);
        let allowed = linked.filter(|peer| kept.get(&peer.id.to_string()) == Some(&peer.paired_at)).map(|peer| peer.id).collect();
        json!({
            "asking": list(self.asking.lock().unwrap().keys().copied().collect()),
            "watching": list(self.watching.lock().unwrap().clone()),
            "allowed": list(allowed),
        })
    }

    fn changed(&self) {
        self.phone.tell_ui(ID, "changed", self.state());
    }

    fn allowed(&self) -> HashMap<String, u64> {
        preferences::read(&self.phone.app, ALLOWED).unwrap_or_default()
    }

    fn known(&self, peer: &PeerId) -> Option<Peer> {
        self.phone.node.peers().into_iter().map(|status| status.peer).find(|known| known.id == *peer)
    }

    fn name(&self, peer: &PeerId) -> String {
        self.phone.name(peer)
    }
}
