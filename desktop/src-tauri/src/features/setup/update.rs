//! Updates the Orither app of a linked phone with no cable at all: `setup.phone-app {peer}` says which
//! version it has, and `setup.update {peer}` installs this computer's (see [`Updates::update`]). The
//! UI hears `setup.updating {peer, step, percent?}`, then `setup.updated {peer, version}` or
//! `setup.update-failed {peer, error}`, and `setup.phone-app {peer, ...}` as each phone connects,
//! what `phone-app` answers. When Orither does it with nobody pressing Update is in `unasked.rs`.
//!
//! A phone keeps the edition it has. Only setup over a cable, which says so first, replaces the
//! smaller app with the full one.

use std::{
    collections::HashSet,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Result, bail};
use orither_link::{PeerId, Session};
use serde_json::{Value, json};
use tauri::async_runtime;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    time::{Instant, sleep, timeout},
};

use super::{
    ID,
    install::{self, Edition, INSTALL_WITHIN, adb_install, outdated},
};
use crate::{
    features::{Phone, helper, notifications::Own},
};

/// How often to ask whether a phone is back with the update.
const RECHECK_LINKED: Duration = Duration::from_secs(2);
/// How long the phone may take to check an update it was sent.
const CHECK_WITHIN: Duration = Duration::from_secs(120);
/// How long an update may take from installing to the phone being back with the new version:
/// Play Protect's look, compiling, and the link finding its way again.
const BACK_WITHIN: Duration = Duration::from_secs(240);
const ABOUT_WITHIN: Duration = Duration::from_secs(5);
pub const NO_WAY: &str = "A part of Orither is not running on this phone, and this computer cannot reach the phone any other way. \
Plug it in once and choose Update again, or allow After restarts in Orither on the phone.";

/// The ways an update may take.
#[derive(Clone, Copy, PartialEq)]
pub enum Way {
    /// Those on which the phone asks nothing, as nobody pressed Update, and only while nothing of
    /// the phone is in use, here or at another computer.
    Unasked,
    /// Also adb over wireless debugging, which the phone may ask about. What the phone is in use for
    /// here ends, as the person sees, but nothing at another computer.
    Any,
}

/// Why an update may work another time as it is.
#[derive(Debug)]
pub struct Later(&'static str);

/// Its cable was pulled, for one.
const LEFT: Later = Later("The phone went away before it had the update. Choose Update once it is back.");
const BUSY: Later = Later("The phone was in use all the time. Choose Update when it is not.");
const ELSEWHERE: Later = Later("Another computer is busy with the phone, and the update would end that. Choose Update again when it is done.");

impl std::fmt::Display for Later {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Later {}

pub struct Updates {
    pub(super) phone: Phone,
    /// Linked phones whose app is being updated now.
    pub(super) updating: Mutex<HashSet<PeerId>>,
    pub(super) notes: Own,
}

impl Updates {
    pub fn new(phone: Phone, notes: Own) -> Arc<Self> {
        Arc::new(Self { phone, updating: Mutex::default(), notes })
    }

    /// Starts an update, unless one of this phone runs.
    pub fn start(self: &Arc<Self>, peer: PeerId) {
        let updates = self.clone();
        async_runtime::spawn(async move { updates.run_update(peer, Way::Any).await });
    }

    pub(super) fn tell_about(&self, peer: &PeerId, method: &str, mut body: Value) {
        body["peer"] = json!(peer.to_string());
        self.phone.tell_ui(ID, method, body);
    }

    /// Which version of the app a linked phone has, and how that compares with this computer's.
    pub async fn phone_app(&self, peer: &PeerId) -> Result<Value> {
        let about = self.phone.session_of(peer)?.call("system", "about", json!({})).await?;
        Ok(self.compared(peer, &about))
    }

    /// What `phone-app` answers, from what the phone said of itself.
    pub(super) fn compared(&self, peer: &PeerId, about: &Value) -> Value {
        let installed = about["app"]["version"].as_str();
        let ours = self.version();
        let updating = self.updating.lock().unwrap().contains(peer);
        json!({
            "installed": installed,
            "ours": ours,
            "outdated": outdated(installed, &ours),
            "newer": installed.is_some_and(|installed| outdated(Some(&ours), installed)),
            "updating": updating,
        })
    }

    /// Updates a phone's app and has the UI follow it. `None`: an update of it runs already.
    pub(super) async fn run_update(&self, peer: PeerId, way: Way) -> Option<Result<()>> {
        if !self.updating.lock().unwrap().insert(peer) {
            return None;
        }
        let result = self.update(&peer, way).await;
        self.updating.lock().unwrap().remove(&peer);
        Some(match result {
            Ok(version) => {
                self.updated(&peer);
                self.tell_about(&peer, "updated", json!({ "version": version }));
                Ok(())
            }
            Err(err) => {
                tracing::warn!("updating the app on {}: {err:#}", peer.fmt_short());
                self.tell_about(&peer, "update-failed", json!({ "error": format!("{err:#}") }));
                Err(err)
            }
        })
    }

    /// Installs this computer's version of the app on a linked phone, wherever it is. The phone
    /// gets the APK over the link, and its own helper installs it and starts again from it. Where
    /// the helper cannot, this computer's adb does it: over USB when the phone is plugged in, or
    /// through the link with wireless debugging opened for the moment, as when the helper starts
    /// after a restart. Installing ends the app, so it worked once the phone is back with the new
    /// version.
    async fn update(&self, peer: &PeerId, way: Way) -> Result<String> {
        let ours = self.version();
        let session = self.phone.session_of(peer)?;
        match self.hand_over(peer, &session, &ours, way).await {
            Ok(()) => self.back_updated(peer, &ours).await,
            Err(_) if !session.is_alive() => bail!(LEFT),
            Err(err) => Err(err),
        }
    }

    /// Gets this computer's app onto the phone, up to where Android installs it.
    async fn hand_over(&self, peer: &PeerId, session: &Session, ours: &str, way: Way) -> Result<()> {
        let about = session.call("system", "about", json!({})).await?;
        if let Some(theirs) = about["app"]["version"].as_str()
            && !outdated(Some(theirs), ours)
        {
            bail!("Orither on the phone is up to date: it has {theirs}, and this computer {ours}.");
        }
        if way == Way::Any && !is_free_elsewhere(session).await {
            bail!(ELSEWHERE);
        }
        self.tell_about(peer, "updating", json!({ "step": "download" }));
        let edition = Edition::of(about["app"]["edition"].as_str());
        let apk = install::apk(&self.phone.app, edition).await?;

        self.tell_about(peer, "updating", json!({ "step": "send" }));
        let may_end = async || match way {
            Way::Unasked if !self.gets_quiet(session).await => Err(BUSY),
            Way::Any if !is_free_elsewhere(session).await => Err(ELSEWHERE),
            _ => Ok(()),
        };
        let sent = |percent| self.tell_about(peer, "updating", json!({ "step": "send", "percent": percent }));
        match send_update(session, &apk, sent, may_end).await {
            Sent::Installing => return Ok(()),
            Sent::Refused(why) => bail!("The phone did not install the update: {why}"),
            Sent::Failed(err) if err.is::<Later>() || !session.is_alive() => return Err(err),
            Sent::Failed(err) => tracing::info!("the phone's helper could not take the update, so adb will: {err:#}"),
        }

        let install = |serial: String| {
            let apk = apk.clone();
            async move {
                let said = adb_install(&serial, &apk, INSTALL_WITHIN).await?;
                // Without a cable the answer often goes with the app it ended; the phone coming
                // back says whether it worked.
                if said.contains("Failure") || said.contains("INSTALL_FAILED") {
                    bail!(install::refusal(&said));
                }
                Ok(())
            }
        };
        if let Some(serial) = helper::on_usb(session).await? {
            may_end().await?;
            self.tell_about(peer, "updating", json!({ "step": "install" }));
            install(serial).await?;
        } else if way == Way::Any && helper::recovers(session).await? {
            may_end().await?;
            self.tell_about(peer, "updating", json!({ "step": "install" }));
            helper::through_wireless(session, install).await?;
        } else {
            bail!(NO_WAY);
        }
        Ok(())
    }

    /// Waits for the phone to come back with version `ours`, then sees that its helper runs.
    async fn back_updated(&self, peer: &PeerId, ours: &str) -> Result<String> {
        self.tell_about(peer, "updating", json!({ "step": "restart" }));
        let deadline = Instant::now() + BACK_WITHIN;
        while Instant::now() < deadline {
            sleep(RECHECK_LINKED).await;
            let Some(session) = self.phone.node.session(peer) else { continue };
            let Ok(Ok(about)) = timeout(ABOUT_WITHIN, session.call("system", "about", json!({}))).await else { continue };
            let Some(version) = about["app"]["version"].as_str().map(str::to_owned) else { continue };
            if outdated(Some(&version), ours) {
                continue;
            }
            // The phone's helper starts again from the update by itself; one updated by adb
            // still runs the old one, which this computer replaces as it would after a restart.
            let phone = self.phone.clone();
            async_runtime::spawn(async move {
                if let Err(err) = helper::ensure_engine(&phone, &session).await {
                    tracing::info!("the helper after an update: {err:#}");
                }
            });
            return Ok(version);
        }
        bail!("The phone did not come back with Orither {ours} within 4 minutes. Open Orither on the phone, then look again.")
    }

    pub(super) fn version(&self) -> String {
        self.phone.app.package_info().version.to_string()
    }
}

/// Whether an update would end nothing that another computer has of the phone now, which the phone
/// asks them, nor an update of theirs.
pub(super) async fn is_free_elsewhere(session: &Session) -> bool {
    session.call("update", "free", Value::Null).await.is_ok_and(|free| free == true)
}

/// How sending an update to the phone's own helper went, short of the phone coming back.
enum Sent {
    /// The phone has it, and installing ended the app as it should.
    Installing,
    /// The phone checked it and said no, or Android did: no other way would do better.
    Refused(String),
    /// The phone's helper could not take it, and adb might.
    Failed(anyhow::Error),
}

/// Sends `apk` to the phone's `update` feature, which checks it and has its helper install it.
/// The phone answers once it checked it, and again only if installing failed: installing ends
/// the app, and with it the stream. The phone installs it as soon as it has all of it, so the
/// last byte waits for `may_end`. `sent` hears each new percent, as this takes long through a relay.
async fn send_update(session: &Session, apk: &Path, sent: impl FnMut(u64), may_end: impl AsyncFnOnce() -> Result<(), Later>) -> Sent {
    let opening = async {
        let size = tokio::fs::metadata(apk).await?.len();
        anyhow::Ok((size, session.open("update", "install", json!({ "size": size })).await?))
    };
    let (size, mut stream) = match opening.await {
        Ok(opened) => opened,
        Err(err) => return Sent::Failed(err),
    };
    let sending = async {
        let mut file = tokio::fs::File::open(apk).await?;
        copy_telling(&mut (&mut file).take(size.saturating_sub(1)), &mut stream.send, size, sent).await?;
        may_end().await?;
        tokio::io::copy(&mut file, &mut stream.send).await?;
        stream.send.finish()?;
        anyhow::Ok(())
    };
    let sending = sending.await;
    let mut answers = BufReader::new(stream.recv);
    let mut line = String::new();
    if let Err(err) = sending {
        // A phone that wants none of it says so before it has it all.
        let said = !err.is::<Later>() && matches!(timeout(ABOUT_WITHIN, answers.read_line(&mut line)).await, Ok(Ok(read)) if read > 0);
        return said.then(|| checked(&line)).flatten().unwrap_or(Sent::Failed(err));
    }
    match timeout(CHECK_WITHIN, answers.read_line(&mut line)).await {
        Ok(Ok(read)) if read > 0 => {}
        Ok(Ok(_)) => return Sent::Failed(anyhow::anyhow!("the phone said nothing about the update")),
        Ok(Err(err)) => return Sent::Failed(err.into()),
        Err(_) => return Sent::Failed(anyhow::anyhow!("the phone did not check the update in time")),
    }
    if let Some(stop) = checked(&line) {
        return stop;
    }
    line.clear();
    match timeout(INSTALL_WITHIN, answers.read_line(&mut line)).await {
        Ok(Ok(read)) if read > 0 => {
            let failed: Value = serde_json::from_str(&line).unwrap_or_default();
            Sent::Refused(failed["error"].as_str().unwrap_or("installing failed").to_owned())
        }
        // The stream ended with the app it installed over: the phone coming back says the rest.
        _ => Sent::Installing,
    }
}

/// Copies `from` to `to`, and tells `sent` each new percent of `size`.
async fn copy_telling(from: &mut (impl AsyncRead + Unpin), to: &mut (impl AsyncWrite + Unpin), size: u64, mut sent: impl FnMut(u64)) -> std::io::Result<()> {
    let mut part = vec![0; 64 * 1024];
    let (mut done, mut told) = (0, 0);
    loop {
        let read = from.read(&mut part).await?;
        if read == 0 {
            return Ok(());
        }
        to.write_all(&part[..read]).await?;
        done += read as u64;
        let percent = done * 100 / size.max(1);
        if percent > told {
            told = percent;
            sent(percent);
        }
    }
}

/// What the phone's first answer about an update means: nothing when it checked it and goes on.
fn checked(line: &str) -> Option<Sent> {
    let answer: Value = serde_json::from_str(line).unwrap_or_default();
    if answer["checked"] == json!(true) {
        return None;
    }
    if answer["later"] == json!(true) {
        return Some(Sent::Failed(ELSEWHERE.into()));
    }
    let error = answer["error"].as_str().unwrap_or("the phone answered something else").to_owned();
    // The phone's helper is not running: adb may still do it.
    Some(if answer["helper"] == json!(false) { Sent::Failed(anyhow::anyhow!(error)) } else { Sent::Refused(error) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_that_may_work_later_is_told_from_one_that_failed() {
        let later = || -> Result<()> { bail!(BUSY) };
        assert!(later().unwrap_err().is::<Later>());
        assert!(!anyhow::anyhow!(NO_WAY).is::<Later>());
    }

    #[tokio::test]
    async fn sending_tells_each_percent_once() {
        let whole = vec![7; 1_000_000];
        let (mut told, mut arrived) = (Vec::new(), Vec::new());
        copy_telling(&mut whole.as_slice(), &mut arrived, 1_000_000, |percent| told.push(percent)).await.unwrap();
        assert_eq!(arrived, whole);
        assert!(told.windows(2).all(|two| two[0] < two[1]) && told.last() == Some(&100));
    }

    #[test]
    fn reads_what_the_phone_says_of_an_update() {
        assert!(checked(r#"{"checked":true}"#).is_none());
        let older = checked(r#"{"error":"that Orither (0.7.0) is older than this one (0.7.1)","helper":true}"#);
        assert!(matches!(older, Some(Sent::Refused(why)) if why.contains("older")));
        // Its helper cannot install it, so adb gets a try.
        assert!(matches!(checked(r#"{"error":"not running","helper":false}"#), Some(Sent::Failed(_))));
        assert!(matches!(checked("not json"), Some(Sent::Refused(_))));
        // Another computer is at it, and adb would be no better.
        let at_it = checked(r#"{"error":"another update is on its way","helper":true,"later":true}"#);
        assert!(matches!(at_it, Some(Sent::Failed(err)) if err.is::<Later>()));
    }
}
