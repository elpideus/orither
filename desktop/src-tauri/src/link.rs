//! Connects the app to the phone: starts the node, routes what it reports to the
//! features and the UI, and gives the UI one generic way to call the phone.

use anyhow::{Context, Result};
use orither_link::{Event, Invite, Node, NodeConfig, PeerId, PeerStatus, Session};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State, async_runtime};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::{
    features::{Features, Notice, Phone},
    preferences,
};

/// Where the phone the UI shows is remembered.
const SELECTED: &str = "selected-phone";
/// Set once the phones linked before 0.5.0 have been unlinked, see [`unlink_once`].
const UNLINKED: &str = "unlinked-after-pairing-fix";
/// The names of the phones that were, until the UI has told the person.
const UNLINKED_NOTICE: &str = "unlinked-phones";

pub struct Link {
    node: Node,
    features: Features,
    phone: Phone,
    /// The phones this start unlinked, see [`unlink_once`].
    unlinked: Vec<String>,
}

impl Link {
    pub async fn start(app: AppHandle, config: NodeConfig) -> Result<Self> {
        let (node, events) = Node::start(config).await?;
        let unlinked = unlink_once(&app, &node);
        let selected = preferences::read::<String>(&app, SELECTED).and_then(|id| id.parse().ok());
        let phone = Phone::new(app.clone(), node.clone(), selected);
        let features = Features::install(phone.clone());
        async_runtime::spawn(route_events(app, events));
        Ok(Self { node, features, phone, unlinked })
    }

    /// The phones that this start unlinked, which Orither tells the person about at once.
    pub fn unlinked_now(&self) -> &[String] {
        &self.unlinked
    }

    pub async fn shutdown(&self) {
        self.features.stopping();
        self.node.shutdown().await;
    }

    pub fn phone(&self) -> &Phone {
        &self.phone
    }

    /// The phone `peer` names, or the one in use.
    pub fn session_for(&self, peer: Option<&str>) -> Result<Session> {
        match peer {
            Some(peer) => self.phone.session_of(&peer.parse().context("invalid device id")?),
            None => self.phone.session(),
        }
    }

    /// Lets a feature on this side answer, and asks the phone otherwise.
    pub async fn call(&self, feature: &str, method: &str, body: Value) -> Result<Value> {
        self.call_on(None, feature, method, body).await
    }

    /// The same, for a particular phone when `peer` names one.
    pub async fn call_on(&self, peer: Option<&str>, feature: &str, method: &str, body: Value) -> Result<Value> {
        if let Some(handled) = self.features.command(feature, method, &body).await {
            return handled;
        }
        self.session_for(peer)?.call(feature, method, body).await
    }

    /// Puts a phone in focus, and tells the UI, which may not be where the choice came from.
    pub(crate) fn select(&self, peer: Option<PeerId>) {
        if !self.phone.select(peer) {
            return;
        }
        let id = peer.map(|peer| peer.to_string());
        let _ = self.phone.app.emit("selected", &id);
        preferences::write(&self.phone.app, SELECTED, &id);
        let session = peer.and_then(|peer| self.node.session(&peer));
        self.features.switched(session.as_ref());
    }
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
                if let Some(session) = link.node.session(&peer.id) {
                    link.features.connected(&session);
                }
            }
            Event::Disconnected(peer) => link.features.disconnected(&peer),
            Event::Notice { peer, feature, method, body } => {
                if !link.features.notice(&peer, &feature, &method, &body) {
                    let _ = app.emit("notice", Notice { feature, method, body, peer: Some(peer.to_string()) });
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
            Event::Paired(_) => crate::autostart::enable_once(&app),
            Event::Unpaired(_) | Event::Route { .. } => {}
        }
        if peers_changed {
            let _ = app.emit("peers", link.node.peers());
        }
    }
}

/// Up to 0.4.0 a pairing link (`orither://pair/…`) linked a phone the moment it opened,
/// so any web page or app on the phone could link it to someone else's computer with one
/// tap. 0.5.0 asks first. To be sure that only computers the person links again stay
/// linked, it unlinks every phone once, at its first start, and says so. A phone forgets
/// this computer when it next reaches it, since this computer then refuses it. It is done
/// only when every phone went, so one that could not be unlinked is tried again next time.
fn unlink_once(app: &AppHandle, node: &Node) -> Vec<String> {
    if preferences::read::<bool>(app, UNLINKED).unwrap_or(false) {
        return Vec::new();
    }
    let (mut unlinked, mut all) = (Vec::new(), true);
    for status in node.peers() {
        match node.unpair(&status.peer.id) {
            Ok(()) => unlinked.push(status.peer.device.name),
            Err(err) => {
                tracing::warn!("unlinking {} after the pairing fix: {err:#}", status.peer.device.name);
                all = false;
            }
        }
    }
    if all {
        preferences::write(app, UNLINKED, &true);
    }
    if !unlinked.is_empty() {
        let mut told = preferences::read::<Vec<String>>(app, UNLINKED_NOTICE).unwrap_or_default();
        told.extend(unlinked.iter().cloned());
        preferences::write(app, UNLINKED_NOTICE, &told);
        tracing::info!("unlinked {} phone(s) after the pairing fix", unlinked.len());
    }
    unlinked
}

/// The phones the update unlinked, while the UI still has to say so.
#[tauri::command]
pub fn unlinked(app: AppHandle) -> Vec<String> {
    preferences::read(&app, UNLINKED_NOTICE).unwrap_or_default()
}

/// The person has seen why, or linked a phone again.
#[tauri::command]
pub fn forget_unlinked(app: AppHandle) {
    preferences::write(&app, UNLINKED_NOTICE, &Vec::<String>::new());
}

fn text_error(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[tauri::command]
pub fn device(link: State<'_, Link>) -> Value {
    json!({ "id": link.node.id().to_string(), "name": link.node.device().name })
}

#[tauri::command]
pub fn peers(link: State<'_, Link>) -> Vec<PeerStatus> {
    link.node.peers()
}

#[tauri::command(async)]
pub fn invite(link: State<'_, Link>) -> Invite {
    link.node.invite()
}

#[tauri::command(async)]
pub fn cancel_invite(link: State<'_, Link>) {
    link.node.cancel_invite();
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
    link.call_on(peer.as_deref(), &feature, &method, body).await.map_err(text_error)
}

/// The phone the UI shows, if one was chosen.
#[tauri::command]
pub fn selected(link: State<'_, Link>) -> Option<String> {
    link.phone.selected().map(|peer| peer.to_string())
}

#[tauri::command(async)]
pub fn select(link: State<'_, Link>, id: Option<String>) -> Result<(), String> {
    let peer = id.map(|id| id.parse::<PeerId>()).transpose().map_err(|_| "invalid device id".to_owned())?;
    link.select(peer);
    Ok(())
}
