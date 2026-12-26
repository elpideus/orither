//! Connects the app to the phone: starts the node, routes what it reports to the
//! features and the UI, and gives the UI one generic way to call the phone.

use anyhow::{Result, ensure};
use orither_link::{Event, Node, NodeConfig, Peer, PeerId, PeerStatus};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State, async_runtime};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::{
    features::{Features, Phone, devices::Shown},
    preferences,
};

/// Where the phone the UI shows is remembered.
const SELECTED: &str = "selected-phone";
/// The links that a newer one to the same phone took the place of, oldest first, each with that one's
/// id. The UI gives what it keeps by phone to the new id, also when it was not there as it happened.
const REPLACED: &str = "replaced-phones";

pub struct Link {
    node: Node,
    features: Features,
    phone: Phone,
}

impl Link {
    pub async fn start(app: AppHandle, config: NodeConfig) -> Result<Self> {
        let (node, events) = Node::start(config).await?;
        let selected = preferences::read::<String>(&app, SELECTED).and_then(|id| id.parse().ok());
        let phone = Phone::new(app.clone(), node.clone(), selected);
        let features = Features::install(phone.clone());
        async_runtime::spawn(route_events(app, events));
        let link = Self { node, features, phone };
        link.settle();
        Ok(link)
    }

    pub async fn shutdown(&self) {
        self.features.stopping();
        self.node.shutdown().await;
    }

    /// Whether something of a phone is open here that would end with its app.
    pub fn in_use(&self, peer: &PeerId) -> bool {
        self.features.in_use(peer)
    }

    /// Whatever a phone holds down on this computer comes up, see [`Phone::ignore`].
    #[cfg(all(any(target_os = "linux", windows), feature = "monitor"))]
    pub(crate) fn let_go(&self, peer: &PeerId) {
        self.features.let_go(peer);
    }

    pub fn phone(&self) -> &Phone {
        &self.phone
    }

    /// Lets a feature on this side answer, and asks the phone otherwise.
    pub async fn call(&self, feature: &str, method: &str, body: Value) -> Result<Value> {
        self.call_on(None, feature, method, body).await
    }

    /// The same, for a particular phone when `peer` names one.
    pub async fn call_on(&self, peer: Option<&str>, feature: &str, method: &str, body: Value) -> Result<Value> {
        let handled = match peer {
            Some(peer) => self.features.command(feature, method, &naming(&body, peer)).await,
            None => self.features.command(feature, method, &body).await,
        };
        if let Some(handled) = handled {
            return handled;
        }
        self.phone.session_for(peer)?.call(feature, method, body).await
    }

    /// Puts a linked phone in focus.
    pub(crate) fn select(&self, peer: PeerId) -> Result<()> {
        ensure!(self.node.peers().iter().any(|status| status.peer.id == peer), "that phone is not linked");
        self.choose(Some(peer));
        Ok(())
    }

    /// Moves the choice off a phone that is not linked any more, and onto the first that is linked.
    fn settle(&self) {
        self.choose(settled(self.phone.selected(), &self.node.peers()));
    }

    /// Tells the UI too, which may not be where the choice came from.
    fn choose(&self, peer: Option<PeerId>) {
        if !self.phone.select(peer) {
            return;
        }
        let id = peer.map(|peer| peer.to_string());
        let _ = self.phone.app.emit("selected", &id);
        preferences::write(&self.phone.app, SELECTED, &id);
        let session = peer.and_then(|peer| self.node.session(&peer));
        self.features.switched(session.as_ref());
    }

    /// Puts a new link to a phone in the place of its `old` one, with everything kept for that. It
    /// takes certainty that it is the same phone.
    pub(crate) fn replace(&self, old: &PeerId, new: &Peer) -> Result<()> {
        let app = &self.phone.app;
        self.features.replaced(old, new);
        let mut all = replaced(app);
        let this = (old.to_string(), new.id.to_string());
        if !all.contains(&this) {
            all.push(this);
            preferences::write(app, REPLACED, &all);
        }
        // Before the old one goes, so that nothing is shown in between without what was kept for it.
        let _ = app.emit("replaced", &all);
        if self.phone.selected() == Some(*old) {
            self.choose(Some(new.id));
        }
        self.node.unpair(old)?;
        tracing::info!("{} is the phone that was {} before", new.id.fmt_short(), old.fmt_short());
        Ok(())
    }
}

/// Which phone is in use out of the `linked` ones: the chosen one for as long as it is among them, or
/// else a connected one, or the one linked last.
fn settled(chosen: Option<PeerId>, linked: &[PeerStatus]) -> Option<PeerId> {
    let still = linked.iter().find(|status| Some(status.peer.id) == chosen);
    let connected = || linked.iter().find(|status| status.online);
    let newest = || linked.iter().max_by_key(|status| status.peer.paired_at);
    still.or_else(connected).or_else(newest).map(|status| status.peer.id)
}

/// The request with the phone it is for, where the features on this side look for that.
fn naming(body: &Value, peer: &str) -> Value {
    let mut body = body.as_object().cloned().unwrap_or_default();
    body.insert("peer".into(), peer.into());
    body.into()
}

/// The links that were replaced, see [`REPLACED`].
pub fn replaced(app: &AppHandle) -> Vec<(String, String)> {
    preferences::read(app, REPLACED).unwrap_or_default()
}

/// What a phone may say to the window itself. All else that the window hears is this side's to say: that
/// a file was saved, say, or that an AI tool asks for something.
const FROM_PHONES: [(&str, &str); 12] = [
    ("access", "changed"),
    ("calls", "changed"),
    ("calls", "contacts-changed"),
    ("gallery", "changed"),
    ("helper", "asking"),
    ("screen", "allowed"),
    ("screen", "asking"),
    ("screen", "refused"),
    ("sms", "changed"),
    ("sms", "received"),
    ("system", "battery"),
    ("whatsapp", "changed"),
];

fn may_tell_the_window(feature: &str, method: &str) -> bool {
    FROM_PHONES.contains(&(feature, method))
}

async fn route_events(app: AppHandle, mut events: UnboundedReceiver<Event>) {
    while let Some(event) = events.recv().await {
        let link = app.state::<Link>();
        // Only these change the list of phones. The rest, such as each move of a finger
        // on the phone's trackpad, would have the whole UI drawn again for nothing.
        let peers_changed = matches!(
            event,
            Event::Paired(_) | Event::Unpaired(_) | Event::Connected(_) | Event::Disconnected(_) | Event::Route { .. }
        );
        match event {
            Event::Connected(peer) => {
                tracing::info!("linked with {}", peer.id.fmt_short());
                // One that comes back before it was missed, as after a quick restart, changes nothing in
                // the list below. Before that list, which tells of the others.
                link.phone.tell_ui_about(&peer.id, "link", "connected", Value::Null);
                if let Some(session) = link.node.session(&peer.id) {
                    link.features.connected(&session);
                }
            }
            Event::Disconnected(peer) => {
                tracing::info!("the link with {} ended", peer.fmt_short());
                link.features.disconnected(&peer);
            }
            Event::Notice { peer, feature, method, body } => {
                if !link.features.notice(&peer, &feature, &method, &body) && may_tell_the_window(&feature, &method) {
                    link.phone.tell_ui_about(&peer, &feature, &method, body);
                }
            }
            Event::Stream(stream) => {
                let (feature, features) = (stream.feature.clone(), link.features.clone());
                async_runtime::spawn(async move {
                    if let Err(err) = features.stream(&feature, stream).await {
                        tracing::warn!("{feature} stream: {err:#}");
                    }
                });
            }
            Event::Call(call) => {
                let features = link.features.clone();
                async_runtime::spawn(async move {
                    match features.answer(&call.peer, &call.feature, &call.method, &call.body).await {
                        Some(Ok(body)) => call.responder.ok(body),
                        Some(Err(err)) => call.responder.err(format!("{err:#}")),
                        None => call.responder.err("nothing on the computer answers this"),
                    }
                });
            }
            Event::Paired(_) => {
                crate::fresh::done(&app);
                crate::autostart::enable_once(&app);
                link.settle();
            }
            Event::Unpaired(peer) => {
                link.phone.known.forget(&app, &peer);
                link.settle();
            }
            Event::Route { .. } => {}
        }
        if peers_changed {
            link.phone.tell_peers();
        }
    }
}

fn text_error(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[tauri::command]
pub fn device(link: State<'_, Link>) -> Value {
    json!({ "id": link.node.id().to_string(), "name": link.node.device().name })
}

#[tauri::command]
pub fn peers(link: State<'_, Link>) -> Vec<Shown> {
    link.phone.shown()
}

#[tauri::command(async)]
pub fn unpair(link: State<'_, Link>, id: String) -> Result<(), String> {
    let peer: PeerId = id.parse().map_err(|_| "invalid device id".to_owned())?;
    link.node.unpair(&peer).map_err(text_error)
}

#[tauri::command]
pub async fn call(
    link: State<'_, Link>,
    feature: String,
    method: String,
    body: Value,
    peer: Option<String>,
) -> Result<Value, String> {
    #[cfg(windows)]
    crate::page_asks();
    link.call_on(peer.as_deref(), &feature, &method, body).await.map_err(text_error)
}

/// The phone the UI shows.
#[tauri::command]
pub fn selected(link: State<'_, Link>) -> Option<String> {
    link.phone.selected().map(|peer| peer.to_string())
}

/// Ends once everything on this side follows the choice.
#[tauri::command(async)]
pub fn select(link: State<'_, Link>, id: String) -> Result<(), String> {
    let peer: PeerId = id.parse().map_err(|_| "invalid device id".to_owned())?;
    link.select(peer).map_err(text_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::tests::{linked, phone};

    #[test]
    fn a_phone_tells_the_window_only_of_its_own_things() {
        for (feature, method) in [("sms", "received"), ("calls", "changed"), ("screen", "asking"), ("system", "battery")] {
            assert!(may_tell_the_window(feature, method), "{feature}/{method}");
        }
        let ours = [
            ("transfer", "saved"), ("transfer", "failed"), ("ai", "asking"), ("ai", "settled"), ("nav", "open"), ("updates", "status"), ("setup", "cable"),
            ("screen", "gone"), ("screen", "failed"), ("helper", "failed"), ("whatsapp", "client"), ("whatsapp", "open"), ("link", "connected"),
        ];
        for (feature, method) in ours {
            assert!(!may_tell_the_window(feature, method), "{feature}/{method}");
        }
    }

    #[test]
    fn a_chosen_phone_stays_chosen_while_it_is_away() {
        assert_eq!(settled(Some(phone(1)), &[linked(1, false), linked(2, true)]), Some(phone(1)));
    }

    #[test]
    fn the_choice_moves_only_when_its_phone_is_not_linked_any_more() {
        assert_eq!(settled(Some(phone(1)), &[linked(2, false), linked(3, true), linked(4, false)]), Some(phone(3)));
        assert_eq!(settled(Some(phone(1)), &[linked(4, false), linked(2, false)]), Some(phone(4)));
        assert_eq!(settled(Some(phone(1)), &[]), None);
        // The first phone that is linked is the one in use.
        assert_eq!(settled(None, &[linked(1, false)]), Some(phone(1)));
    }

    #[test]
    fn a_request_names_its_phone_and_keeps_the_rest() {
        assert_eq!(naming(&json!({ "path": "/a" }), "x"), json!({ "path": "/a", "peer": "x" }));
        assert_eq!(naming(&Value::Null, "x"), json!({ "peer": "x" }));
    }
}
