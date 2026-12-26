//! The features that need code on the computer, not just in the UI. Adding one
//! means writing a [`Feature`] and listing it in [`Features::install`].

mod cable;
mod calls;
mod clipboard;
pub mod devices;
mod diagnosis;
mod drag;
pub mod firewall;
mod hardware;
#[cfg(windows)]
pub use hardware::take_camera_away;
mod helper;
mod ignored;
mod input;
mod kept;
#[cfg(test)]
mod linked;
pub mod logs;
#[cfg(all(target_os = "linux", feature = "monitor"))]
mod monitor;
#[cfg(all(any(target_os = "linux", windows), feature = "monitor"))]
mod screens;
mod nearby;
mod notifications;
pub use notifications::say_it_stays;
// Only Linux's notifications ask for it.
#[cfg_attr(not(all(target_os = "linux", feature = "monitor")), allow(dead_code))]
mod on_show;
pub mod screen;
mod setup;
mod share;
#[cfg(all(any(target_os = "linux", windows), feature = "monitor"))]
mod starts;
mod texts;
pub mod transfer;
mod updates;
pub use updates::restarted_by_click;
mod viewer;
pub mod whatsapp;

#[cfg(target_os = "linux")]
use std::sync::atomic::AtomicBool;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use orither_link::{IncomingStream, Node, Peer, PeerId, PeerStatus, Session};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use self::ignored::Ignored;
#[cfg(all(any(target_os = "linux", windows), feature = "monitor"))]
use crate::link::Link;

/// A message for the UI, in the same shape as one from the phone.
#[derive(Clone, Serialize)]
struct Notice {
    pub feature: String,
    pub method: String,
    pub body: Value,
    /// The phone it is about, when it is about one.
    pub peer: Option<String>,
}

/// What a feature needs to reach the phones and the UI.
#[derive(Clone)]
pub struct Phone {
    pub app: AppHandle,
    pub node: Node,
    /// What each phone is called and looks like here.
    pub known: devices::Known,
    /// The phone in use: the one the UI shows, and the one meant wherever none is named. There is one
    /// as long as a phone is linked, see [`Link::settle`](crate::link::Link).
    selected: Arc<Mutex<Option<PeerId>>>,
    /// The phones that cannot use this computer now, see [`Self::ignore`].
    pub ignored: Ignored,
    /// Whether the desktop may be asking the person to let phones control it. A yes counts for every
    /// phone, so none that is a second screen may tap it there.
    #[cfg(target_os = "linux")]
    pub control_asked: Arc<AtomicBool>,
}

impl Phone {
    pub fn new(app: AppHandle, node: Node, selected: Option<PeerId>) -> Self {
        Self {
            known: devices::Known::read(&app),
            app,
            node,
            selected: Arc::new(Mutex::new(selected)),
            ignored: Ignored::default(),
            #[cfg(target_os = "linux")]
            control_asked: Arc::default(),
        }
    }

    /// The phone in use. While that is away nothing is asked of another in its place.
    pub fn session(&self) -> Result<Session> {
        self.session_of(&self.selected().context("no phone is linked")?)
    }

    /// A particular phone, connected.
    pub fn session_of(&self, peer: &PeerId) -> Result<Session> {
        self.node.session(peer).with_context(|| away(&self.peers(), peer))
    }

    /// The phone that a request names by its id, or the one in use.
    pub fn session_for(&self, peer: Option<&str>) -> Result<Session> {
        match peer {
            Some(peer) => self.session_of(&peer.parse().context("invalid device id")?),
            None => self.session(),
        }
    }

    /// The linked phones, each under the name it has here.
    pub fn peers(&self) -> Vec<PeerStatus> {
        self.known.named(self.node.peers())
    }

    /// The same as the UI gets them, with what each looks like.
    pub fn shown(&self) -> Vec<devices::Shown> {
        self.known.shown(&self.node)
    }

    /// Gives the UI that list, once something in it changed.
    pub fn tell_peers(&self) {
        let _ = self.app.emit("peers", &self.shown());
    }

    /// What the phone is called.
    pub fn name(&self, peer: &PeerId) -> String {
        let known = self.peers().into_iter().find(|status| status.peer.id == *peer);
        known.map_or_else(|| "Your phone".into(), |status| status.peer.device.name)
    }

    pub fn selected(&self) -> Option<PeerId> {
        *self.selected.lock().unwrap()
    }

    /// Returns whether the choice changed.
    pub fn select(&self, peer: Option<PeerId>) -> bool {
        let mut selected = self.selected.lock().unwrap();
        let changed = *selected != peer;
        *selected = peer;
        changed
    }

    /// Has nothing that `peer` does reach this computer for as long as what this returns lives,
    /// and lets go of what it holds down: the person is asked about it, and it must not answer.
    #[cfg(all(any(target_os = "linux", windows), feature = "monitor"))]
    pub fn ignore(&self, peer: PeerId) -> ignored::Ignoring {
        let ignoring = self.ignored.add(peer);
        if let Some(link) = self.app.try_state::<Link>() {
            link.let_go(&peer);
        }
        ignoring
    }

    pub fn tell_ui(&self, feature: &str, method: &str, body: Value) {
        let _ = self.app.emit("notice", Notice { feature: feature.into(), method: method.into(), body, peer: None });
    }

    /// Tells the UI something about one phone in particular.
    pub fn tell_ui_about(&self, peer: &PeerId, feature: &str, method: &str, body: Value) {
        let notice = Notice { feature: feature.into(), method: method.into(), body, peer: Some(peer.to_string()) };
        let _ = self.app.emit("notice", notice);
    }
}

/// What the person reads when `peer` is needed and away. It has to be said which, once there are several.
fn away(linked: &[PeerStatus], peer: &PeerId) -> String {
    match linked.iter().find(|status| status.peer.id == *peer) {
        Some(status) if linked.len() > 1 => format!("{} is not connected", status.peer.device.name),
        Some(_) => "your phone is not connected".into(),
        None => "that phone is not linked any more".into(),
    }
}

/// Everything here is optional, so a feature implements only what it needs.
#[async_trait]
pub trait Feature: Send + Sync {
    fn id(&self) -> &'static str;

    /// Answers a call from the UI, or returns `None` to pass it on to the phone. A call for one phone
    /// in particular has that phone's id as `peer` in its body.
    async fn command(&self, _method: &str, _body: &Value) -> Option<Result<Value>> {
        None
    }

    fn connected(&self, _session: &Session) {}

    fn disconnected(&self, _peer: &PeerId) {}

    /// This phone is ignored from now on, see [`Phone::ignore`]: whatever it holds down comes up.
    fn let_go(&self, _peer: &PeerId) {}

    /// The UI now shows another phone. `session` is that phone, if it is connected.
    fn switched(&self, _session: Option<&Session>) {}

    /// Answers a call from a phone, or returns `None` when this feature takes none.
    async fn answer(&self, _peer: &PeerId, _method: &str, _body: &Value) -> Option<Result<Value>> {
        None
    }

    /// Whether something of this phone is open here that would end with its app, as a call or its screen.
    fn in_use(&self, _peer: &PeerId) -> bool {
        false
    }

    /// The phone linked as `old` is linked anew as `new`, for certain: what is kept for it goes along.
    /// Both are still linked.
    fn replaced(&self, _old: &PeerId, _new: &Peer) {}

    /// Orither is quitting: undo anything that would outlast it.
    fn stopping(&self) {}

    /// Something was turned on or off on this phone, or its helper came or went, as its app tells.
    fn access_changed(&self, _peer: &PeerId) {}

    /// Takes a message from the phone. Returns false to pass it on to the UI.
    fn notice(&self, _peer: &PeerId, _method: &str, _body: &Value) -> bool {
        false
    }

    async fn stream(&self, stream: IncomingStream) -> Result<()> {
        bail!("{} takes no stream {}", self.id(), stream.method)
    }
}

#[derive(Clone)]
pub struct Features {
    installed: Arc<HashMap<&'static str, Arc<dyn Feature>>>,
}

impl Features {
    pub fn install(phone: Phone) -> Self {
        let notes = notifications::queue();
        let screen = screen::Screen::new(phone.clone(), notes.own());
        // Setup says when a phone's app needs updating.
        let setup_notes = notes.own();
        // Calls show the phones that ring.
        let call_notes = notes.own();
        // The window says once that closing it leaves Orither running.
        phone.app.manage(notes.own());
        #[allow(unused_mut)]
        let mut features: Vec<Arc<dyn Feature>> = vec![
            nearby::Nearby::start(phone.clone()),
            cable::Cable::start(phone.clone()),
            diagnosis::Diagnosis::new(phone.clone()),
            devices::Devices::new(phone.clone()),
            Arc::new(devices::ThisComputer),
            transfer::Transfer::new(phone.clone()),
            drag::Drag::new(phone.clone()),
            viewer::Viewer::new(phone.clone()),
            share::Share::new(phone.clone(), notes.own()),
            texts::Texts::new(phone.clone()),
            clipboard::Clipboard::start(phone.clone()),
            whatsapp::WhatsApp::new(phone.clone(), notes.own()),
            Arc::new(screen.clone()),
            notifications::Notifications::start(phone.clone(), screen, notes),
            helper::Helper::new(phone.clone()),
            calls::Calls::start(phone.clone(), call_notes),
            input::RemoteInput::start(phone.clone()),
            Arc::new(updates::Handle(updates::Updates::start(phone.clone()))),
            setup::Setup::start(phone.clone(), setup_notes),
            hardware::Hardware::new(phone.clone()),
            crate::agents::Agents::new(phone.clone()),
            logs::Logs::new(phone.clone()),
            firewall::Firewall::new(phone.clone()),
        ];
        #[cfg(all(target_os = "linux", feature = "monitor"))]
        features.push(monitor::WirelessMonitor::new(phone.clone()));
        #[cfg(all(any(target_os = "linux", windows), feature = "monitor"))]
        features.push(screens::ComputerScreens::new(phone));
        let installed = features.into_iter().map(|feature| (feature.id(), feature)).collect();
        Self { installed: Arc::new(installed) }
    }

    pub async fn command(&self, feature: &str, method: &str, body: &Value) -> Option<Result<Value>> {
        self.installed.get(feature)?.command(method, body).await
    }

    pub fn connected(&self, session: &Session) {
        self.installed.values().for_each(|feature| feature.connected(session));
    }

    pub fn disconnected(&self, peer: &PeerId) {
        self.installed.values().for_each(|feature| feature.disconnected(peer));
    }

    #[cfg(all(any(target_os = "linux", windows), feature = "monitor"))]
    pub fn let_go(&self, peer: &PeerId) {
        self.installed.values().for_each(|feature| feature.let_go(peer));
    }

    pub fn switched(&self, session: Option<&Session>) {
        self.installed.values().for_each(|feature| feature.switched(session));
    }

    pub async fn answer(&self, peer: &PeerId, feature: &str, method: &str, body: &Value) -> Option<Result<Value>> {
        self.installed.get(feature)?.answer(peer, method, body).await
    }

    pub fn in_use(&self, peer: &PeerId) -> bool {
        self.installed.values().any(|feature| feature.in_use(peer))
    }

    pub fn replaced(&self, old: &PeerId, new: &Peer) {
        self.installed.values().for_each(|feature| feature.replaced(old, new));
    }

    pub fn stopping(&self) {
        self.installed.values().for_each(|feature| feature.stopping());
    }

    pub fn notice(&self, peer: &PeerId, feature: &str, method: &str, body: &Value) -> bool {
        if (feature, method) == ("access", "changed") {
            self.installed.values().for_each(|feature| feature.access_changed(peer));
        }
        self.installed.get(feature).is_some_and(|feature| feature.notice(peer, method, body))
    }

    pub async fn stream(&self, feature: &str, stream: IncomingStream) -> Result<()> {
        match self.installed.get(feature) {
            Some(feature) => feature.stream(stream).await,
            None => bail!("no feature {feature} on this side"),
        }
    }
}

/// Whether this is KDE on X11. Its portal offers to share this computer's screens and to let others
/// control it, and then refuses each try with a dialog of its own. So nothing asks it there.
#[cfg(target_os = "linux")]
fn is_kde_on_x11() -> bool {
    kde_on_x11(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(), std::env::var_os("WAYLAND_DISPLAY").is_some())
}

#[cfg(target_os = "linux")]
fn kde_on_x11(desktop: &str, wayland: bool) -> bool {
    !wayland && desktop.split(':').any(|name| name.eq_ignore_ascii_case("KDE"))
}

#[cfg(test)]
pub mod tests {
    use orither_link::{Device, DeviceKind};

    use super::*;

    /// The id of a made-up phone, another for each number.
    pub fn phone(number: u8) -> PeerId {
        let mut tries = std::iter::successors(Some([number; 32]), |bytes| Some(blake3::hash(bytes).into()));
        tries.find_map(|bytes| PeerId::from_bytes(&bytes).ok()).unwrap()
    }

    /// That phone, linked after those with lower numbers.
    pub fn linked(number: u8, online: bool) -> PeerStatus {
        let device = Device { name: format!("Phone {number}"), kind: DeviceKind::Phone };
        PeerStatus { peer: Peer { id: phone(number), device, paired_at: number.into() }, online, route: None }
    }

    #[test]
    fn a_phone_that_is_away_is_named_once_there_are_several() {
        assert_eq!(away(&[linked(1, false)], &phone(1)), "your phone is not connected");
        assert_eq!(away(&[linked(1, true), linked(2, false)], &phone(2)), "Phone 2 is not connected");
        assert_eq!(away(&[linked(1, true)], &phone(2)), "that phone is not linked any more");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_kde_on_x11_is_not_asked() {
        assert!(kde_on_x11("KDE", false));
        for (desktop, wayland) in [("KDE", true), ("GNOME", false), ("ubuntu:GNOME", true), ("", false)] {
            assert!(!kde_on_x11(desktop, wayland), "{desktop} {wayland}");
        }
    }
}
