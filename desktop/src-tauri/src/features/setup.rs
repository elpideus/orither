//! Sets a phone up over one USB cable: installs the Orither app that matches this computer, links
//! it, starts its helper and turns everything on. The person only turns on USB debugging and plugs
//! the phone in. Nothing is installed from a file on the phone, which is what Android's restricted
//! settings and Play Protect's checks on downloaded apps are about.
//!
//! The UI lists the phones adb sees with `setup.devices` and starts with `setup.start {serial, invite?}`,
//! passing the pairing link it shows so that setup does not replace it.
//! It hears `setup.progress {serial, step}` for each step, then `setup.done {serial, missing}`
//! with what Android kept off, or `setup.failed {serial, error}`.
//!
//! A linked phone's app is also updated with no cable at all: `setup.phone-app {peer}` says which
//! version it has, and `setup.update {peer}` installs this computer's (see [`Setup::update`]). The
//! UI hears `setup.updating {peer, step}`, then `setup.updated {peer, version}` or
//! `setup.update-failed {peer, error}`, and `setup.phone-app {peer, ...}` as each phone connects,
//! what `phone-app` answers. A phone that connects with an older app gets a
//! notification, once for each version of Orither here, whose click opens Settings, where its
//! Update button is.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use orither_link::{PeerId, Session};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tauri::{Manager, async_runtime};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    time::{Instant, sleep, timeout},
};

use super::{
    Feature, Phone, helper,
    notifications::{self, Own, OwnNote},
};
use crate::{adb, preferences};

const ID: &str = "setup";
const PACKAGE: &str = "dev.orither";
const RELEASES: &str = "https://github.com/elpideus/orither/releases/download";
const APK: &str = "Orither-android-arm64.apk";
/// An APK to install instead of the release's, for builds that have no release yet.
const APK_OVERRIDE: &str = "ORITHER_PHONE_APK";
/// After this long, an install is waiting for the person to confirm something on the phone.
const CONFIRM_AFTER: Duration = Duration::from_secs(4);
const INSTALL_WITHIN: Duration = Duration::from_secs(300);
/// The phone asks before it follows a pairing link, so this waits for the person too.
const LINK_WITHIN: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(500);
/// How often setup asks whether a phone linked before is back, while it waits for the link.
const RECHECK_LINKED: Duration = Duration::from_secs(2);
/// How long the phone may take to check an update it was sent.
const CHECK_WITHIN: Duration = Duration::from_secs(120);
/// How long an update may take from installing to the phone being back with the new version:
/// Play Protect's look, compiling, and the link finding its way again.
const BACK_WITHIN: Duration = Duration::from_secs(240);
const ABOUT_WITHIN: Duration = Duration::from_secs(5);
/// How long after a phone connects its app is looked at, once the link settled.
const LOOK_AFTER: Duration = Duration::from_secs(3);
/// The phones told their app needs updating, each with the version here it was told of.
const TOLD: &str = "phone-updates-told";
const NO_WAY: &str = "Orither on this phone is too old to update itself, and this computer cannot reach it any other way. \
Plug the phone in once and choose Update again, or allow After restarts in Orither on the phone. Later versions update with no cable.";

/// A phone adb sees.
#[derive(Serialize)]
struct Device {
    serial: String,
    model: String,
    /// `ready`, `unauthorized` (waiting for the person to allow this computer) or `offline`.
    state: &'static str,
    /// The version of Orither on it, if any.
    app: Option<String>,
    /// Where it is plugged in, as adb names it (`usb:1-9`), for telling which phones it lists.
    #[serde(skip)]
    usb: Option<String>,
}

pub struct Setup {
    phone: Phone,
    /// Phones being set up now, by serial.
    running: Mutex<HashSet<String>>,
    /// Linked phones whose app is being updated now.
    updating: Mutex<HashSet<PeerId>>,
    notes: Own,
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

impl Setup {
    pub fn new(phone: Phone, notes: Own) -> Arc<Self> {
        Arc::new(Self { phone, running: Mutex::new(HashSet::new()), updating: Mutex::new(HashSet::new()), notes })
    }

    /// Looks at the app of a phone that connected, and says in a notification when it is older
    /// than this computer's: once for each version of Orither here, as phones connect again and
    /// again. A click opens Settings, where its Update button is. A phone up to date takes back
    /// what was said.
    async fn look_at(self: Arc<Self>, peer: PeerId) {
        sleep(LOOK_AFTER).await;
        let Ok(app) = self.phone_app(&peer).await else { return };
        self.tell_about(&peer, "phone-app", app.clone());
        let key = update_key(&peer);
        if app["outdated"] != true {
            return self.notes.close(key);
        }
        if app["updating"] == true {
            return;
        }
        let ours = self.version();
        let mut told: HashMap<String, String> = preferences::read(&self.phone.app, TOLD).unwrap_or_default();
        if told.get(&peer.to_string()) == Some(&ours) {
            return;
        }
        let name = self.phone.node.peers().into_iter().find(|status| status.peer.id == peer).map(|status| status.peer.device.name);
        let (title, text) = update_words(name.as_deref(), app["installed"].as_str(), &ours);
        self.notes.show(OwnNote {
            key,
            app: notifications::opens("settings"),
            label: "Orither".into(),
            title,
            text,
            icon: notifications::orither_icon(&self.phone.app),
            conversation: None,
        });
        told.insert(peer.to_string(), ours);
        preferences::write(&self.phone.app, TOLD, &told);
    }

    fn tell_about(&self, peer: &PeerId, method: &str, mut body: Value) {
        body["peer"] = json!(peer.to_string());
        self.phone.tell_ui(ID, method, body);
    }

    /// Which version of the app a linked phone has, as far as it says: versions before this
    /// feature say nothing, and count as older.
    async fn phone_app(&self, peer: &PeerId) -> Result<Value> {
        let session = self.phone.session_of(peer)?;
        let about = session.call("system", "about", json!({})).await?;
        let installed = about["app"]["version"].as_str().map(str::to_owned);
        let ours = self.version();
        let behind = installed.as_deref().is_none_or(|installed| outdated(Some(installed), &ours));
        let updating = self.updating.lock().unwrap().contains(peer);
        Ok(json!({ "installed": installed, "ours": ours, "outdated": behind, "updating": updating }))
    }

    async fn run_update(self: Arc<Self>, peer: PeerId) {
        let result = self.update(&peer).await;
        self.updating.lock().unwrap().remove(&peer);
        match result {
            Ok(version) => {
                self.notes.close(update_key(&peer));
                self.tell_about(&peer, "updated", json!({ "version": version }));
            }
            Err(err) => {
                tracing::warn!("updating the app on {}: {err:#}", peer.fmt_short());
                self.tell_about(&peer, "update-failed", json!({ "error": format!("{err:#}") }));
            }
        }
    }

    /// Installs this computer's version of the app on a linked phone, wherever it is. A phone
    /// whose app has this feature gets the APK over the link, and its own helper installs it and
    /// starts again from it. An older app cannot, and takes it from this computer's adb: over
    /// USB when the phone is plugged in, or through the link with wireless debugging opened for
    /// the moment, as when the helper starts after a restart. Installing ends the app, so it
    /// worked once the phone is back with the new version.
    async fn update(&self, peer: &PeerId) -> Result<String> {
        let ours = self.version();
        let session = self.phone.session_of(peer)?;
        let about = session.call("system", "about", json!({})).await?;
        if let Some(theirs) = about["app"]["version"].as_str()
            && !outdated(Some(theirs), &ours)
        {
            bail!("Orither on the phone is up to date: it has {theirs}, and this computer {ours}.");
        }
        self.tell_about(peer, "updating", json!({ "step": "download" }));
        let apk = self.apk().await?;

        if about["app"]["installs"].as_bool() == Some(true) {
            self.tell_about(peer, "updating", json!({ "step": "send" }));
            match send_update(&session, &apk).await {
                Sent::Installing => return self.back_updated(peer, &ours).await,
                Sent::Refused(why) => bail!("The phone did not install the update: {why}"),
                Sent::Failed(err) => tracing::info!("the phone's helper could not take the update, so adb will: {err:#}"),
            }
        }

        let install = |serial: String| {
            let apk = apk.clone();
            let ours = ours.clone();
            async move {
                // A version from before the phone said which it has is known only to adb.
                if let Some(installed) = installed_version(&serial).await
                    && !outdated(Some(&installed), &ours)
                {
                    bail!("Orither on the phone is up to date: it has {installed}, and this computer {ours}.");
                }
                let said = adb_install(&serial, &apk, true, INSTALL_WITHIN).await?;
                let said = if grants_refused(&said) { adb_install(&serial, &apk, false, INSTALL_WITHIN).await? } else { said };
                // Without a cable the answer often goes with the app it ended; the phone coming
                // back says whether it worked.
                if said.contains("Failure") || said.contains("INSTALL_FAILED") {
                    bail!(install_failure(&said));
                }
                Ok(())
            }
        };
        if let Some(serial) = helper::on_usb(&session).await? {
            self.tell_about(peer, "updating", json!({ "step": "install" }));
            install(serial).await?;
        } else if helper::recovers(&session).await? {
            self.tell_about(peer, "updating", json!({ "step": "install" }));
            helper::through_wireless(&session, install).await?;
        } else {
            bail!(NO_WAY);
        }
        self.back_updated(peer, &ours).await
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

    fn version(&self) -> String {
        self.phone.app.package_info().version.to_string()
    }

    fn tell(&self, method: &str, serial: &str, mut body: Value) {
        body["serial"] = json!(serial);
        self.phone.tell_ui(ID, method, body);
    }

    async fn run(self: Arc<Self>, serial: String, invite: Option<String>) {
        let result = self.set_up(&serial, invite).await;
        self.running.lock().unwrap().remove(&serial);
        match result {
            Ok(done) => self.tell("done", &serial, json!({ "missing": done.missing, "advice": done.advice })),
            Err(err) => {
                tracing::warn!("setting up {serial}: {err:#}");
                self.tell("failed", &serial, json!({ "error": format!("{err:#}") }));
            }
        }
    }

    /// `invite` is the pairing link the screen shows, which setup uses rather than replace it.
    async fn set_up(&self, serial: &str, invite: Option<String>) -> Result<Done> {
        let device = devices().await?.into_iter().find(|device| device.serial == serial).context("The phone is no longer connected.")?;
        if device.state == "unauthorized" {
            bail!("Allow USB debugging on your phone, with Always allow from this computer ticked.");
        }
        if device.state != "ready" {
            bail!("The phone is connected but not ready. Unplug it and plug it in again.");
        }

        let mut held_back = false;
        if outdated(device.app.as_deref(), &self.version()) {
            self.tell("progress", serial, json!({ "step": "download" }));
            let apk = self.apk().await?;
            self.tell("progress", serial, json!({ "step": "install" }));
            held_back = !self.install(serial, &apk).await?;
        }

        self.tell("progress", serial, json!({ "step": "link" }));
        let session = self.link(serial, &device.model, invite).await?;

        self.tell("progress", serial, json!({ "step": "helper" }));
        helper::ensure_engine(&self.phone, &session).await?;

        self.tell("progress", serial, json!({ "step": "allow" }));
        let allowed = session.call("helper", "allow", json!({})).await?;
        let missing: Vec<String> =
            allowed["missing"].as_array().map(|missing| missing.iter().filter_map(|name| name.as_str().map(str::to_owned)).collect()).unwrap_or_default();
        if !held_back {
            let said = adb::run(&["-s", serial, "shell", XIAOMI_PROPERTIES]).await?.stdout;
            held_back = is_xiaomi(&said) && (!missing.is_empty() || xiaomi_input_off(&said));
        }
        Ok(Done { missing, advice: held_back.then(|| XIAOMI_SECURITY.to_owned()) })
    }

    /// The Android app of this computer's version, downloaded once and checked against the release's checksums.
    async fn apk(&self) -> Result<PathBuf> {
        if let Some(path) = std::env::var_os(APK_OVERRIDE).filter(|path| !path.is_empty()) {
            return Ok(path.into());
        }
        let version = self.version();
        let folder = self.phone.app.path().app_cache_dir()?.join("phone-app");
        let path = folder.join(format!("Orither-{version}.apk"));
        if path.is_file() {
            return Ok(path);
        }
        install_crypto();
        let client = reqwest::Client::builder().timeout(Duration::from_secs(600)).build()?;
        let base = format!("{RELEASES}/v{version}");
        let sums = client.get(format!("{base}/SHA256SUMS")).send().await.and_then(|reply| reply.error_for_status());
        let sums = match sums {
            Ok(reply) => reply.text().await?,
            Err(err) if err.status().is_some() => bail!("Orither {version} has no published Android app to install. Install the app on the phone yourself."),
            Err(_) => bail!("Could not download the Android app. Check the internet connection."),
        };
        let wanted = sums.lines().find_map(|line| line.strip_suffix(APK)?.split_whitespace().next().map(str::to_owned)).context("The release lists no Android app.")?;
        let bytes = client.get(format!("{base}/{APK}")).send().await.and_then(|reply| reply.error_for_status()).context("Could not download the Android app")?.bytes().await?;
        if hex(&Sha256::digest(&bytes)) != wanted.to_lowercase() {
            bail!("The downloaded Android app did not match the release's checksum, so it was not installed.");
        }
        tokio::fs::create_dir_all(&folder).await?;
        let partial = path.with_extension("part");
        tokio::fs::write(&partial, &bytes).await?;
        tokio::fs::rename(&partial, &path).await?;
        Ok(path)
    }

    /// Installs (or updates) the app with every permission it asks for already granted,
    /// or without them where the phone does not let a computer grant them. Says which.
    async fn install(&self, serial: &str, apk: &Path) -> Result<bool> {
        let said = self.try_install(serial, apk, true).await?;
        if said.contains("Success") {
            return Ok(true);
        }
        if grants_refused(&said) {
            let said = self.try_install(serial, apk, false).await?;
            if said.contains("Success") {
                return Ok(false);
            }
            bail!(install_failure(&said))
        }
        bail!(install_failure(&said))
    }

    /// What adb said about installing the app, granting its permissions or not.
    async fn try_install(&self, serial: &str, apk: &Path, grant: bool) -> Result<String> {
        let mut install = Box::pin(adb_install(serial, apk, grant, INSTALL_WITHIN));
        match timeout(CONFIRM_AFTER, &mut install).await {
            Ok(said) => said,
            Err(_) => {
                // Play Protect, or a phone that confirms installs over USB, is asking on the phone.
                self.tell("progress", serial, json!({ "step": "confirm" }));
                install.await
            }
        }
    }

    /// Links the phone to this computer through a pairing link opened on it, unless it is linked already.
    async fn link(&self, serial: &str, model: &str, invite: Option<String>) -> Result<Session> {
        if let Some(session) = self.linked(serial, model).await {
            return Ok(session);
        }
        let known: HashSet<String> = self.phone.node.peers().into_iter().map(|status| status.peer.id.to_string()).collect();
        let made = invite.is_none();
        let uri = invite.unwrap_or_else(|| self.phone.node.invite().uri);
        // The link goes through the phone's shell, so it is quoted for it.
        let open = format!("am start -a android.intent.action.VIEW -d '{}' {PACKAGE}", uri.replace('\'', ""));
        let opened = adb::run(&["-s", serial, "shell", &open]).await?;
        if !opened.status.success() {
            bail!("Could not open Orither on the phone.");
        }
        let deadline = Instant::now() + LINK_WITHIN;
        let mut checked = Instant::now();
        while Instant::now() < deadline {
            let fresh = self.phone.node.peers().into_iter().find(|status| status.online && !known.contains(&status.peer.id.to_string()));
            if let Some(session) = fresh.and_then(|status| self.phone.node.session(&status.peer.id)) {
                return Ok(session);
            }
            // A phone linked before, whose app was just installed or updated, comes back by
            // itself once the link starts the app: it is no new phone, and setup used to wait
            // for one until it gave up.
            if checked.elapsed() >= RECHECK_LINKED {
                checked = Instant::now();
                if let Some(session) = self.linked(serial, model).await {
                    return Ok(session);
                }
            }
            sleep(POLL).await;
        }
        if made {
            self.phone.node.cancel_invite();
        }
        bail!("The phone did not link. Make sure it is online, then try again.")
    }

    /// The connected phone that is the one on USB as `serial`, if it is linked already. Phones of
    /// one model look alike, so a linked phone of this model counts only if it has the very
    /// install of Orither that is on `serial`; otherwise setup would link, start and allow
    /// everything on another phone.
    async fn linked(&self, serial: &str, model: &str) -> Option<Session> {
        for status in self.phone.node.peers().into_iter().filter(|status| status.online) {
            let Some(session) = self.phone.node.session(&status.peer.id) else { continue };
            let Ok(about) = session.call("helper", "status", json!({})).await else { continue };
            if !about["model"].as_str().is_some_and(|theirs| theirs.replace(' ', "_") == model.replace(' ', "_")) {
                continue;
            }
            let launch = about["launch"].as_str().unwrap_or_default();
            if helper::installed_on(serial, launch).await.unwrap_or(false) {
                return Some(session);
            }
        }
        None
    }
}

/// The `Feature` is implemented on a handle, because a setup outlives the call that starts it.
/// The key of the notification that a phone's app needs updating.
fn update_key(peer: &PeerId) -> String {
    format!("phone-update/{peer}")
}

/// What that notification says: the phone, the version it has where it says, and this
/// computer's.
fn update_words(name: Option<&str>, installed: Option<&str>, ours: &str) -> (String, String) {
    let title = format!("Update Orither on {}", name.unwrap_or("your phone"));
    let text = match installed {
        Some(installed) => format!("It has {installed}, this computer {ours}. Click to update it from Settings, with no cable."),
        None => format!("Its app is older than this computer's {ours}. Click to update it from Settings."),
    };
    (title, text)
}

pub struct Handle(pub Arc<Setup>);

#[async_trait]
impl Feature for Handle {
    fn id(&self) -> &'static str {
        ID
    }

    fn connected(&self, session: &Session) {
        async_runtime::spawn(self.0.clone().look_at(session.peer()));
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        Some(match method {
            "devices" => devices().await.map(|devices| {
                let (held, others) = held(&devices);
                json!({ "adb": adb::available(), "devices": devices, "held": held, "others": others })
            }),
            "stop-adb" => match body["pid"].as_u64() {
                Some(pid) => adb::stop(pid as u32).await.map(|()| Value::Null),
                None => Err(anyhow::anyhow!("stop-adb needs a pid")),
            },
            "restart-adb" => adb::restart().await.map(|()| Value::Null),
            "phone-app" => match peer_of(body) {
                Ok(peer) => self.0.phone_app(&peer).await,
                Err(err) => Err(err),
            },
            "update" => match peer_of(body) {
                Ok(peer) => {
                    if self.0.updating.lock().unwrap().insert(peer) {
                        async_runtime::spawn(self.0.clone().run_update(peer));
                    }
                    Ok(Value::Null)
                }
                Err(err) => Err(err),
            },
            "start" => {
                let Some(serial) = body["serial"].as_str().map(str::to_owned) else { return Some(Err(anyhow::anyhow!("start needs a serial"))) };
                let invite = body["invite"].as_str().map(str::to_owned);
                if self.0.running.lock().unwrap().insert(serial.clone()) {
                    async_runtime::spawn(self.0.clone().run(serial, invite));
                }
                Ok(Value::Null)
            }
            _ => return None,
        })
    }
}

fn peer_of(body: &Value) -> Result<PeerId> {
    body["peer"].as_str().context("no peer")?.parse().context("not a phone's id")
}

/// The phones adb lists. A phone over the network has an address for a serial; the ones Orither's
/// helper makes for itself are left out.
async fn devices() -> Result<Vec<Device>> {
    let listed = adb::run(&["devices", "-l"]).await?;
    let mut devices = Vec::new();
    for line in String::from_utf8_lossy(&listed.stdout).lines().skip(1) {
        let mut words = line.split_whitespace();
        let (Some(serial), Some(state)) = (words.next(), words.next()) else { continue };
        if serial.starts_with("127.0.0.1:") {
            continue;
        }
        let rest: Vec<&str> = words.collect();
        let field = |name: &str| rest.iter().find_map(|word| word.strip_prefix(name));
        let model = field("model:").unwrap_or(serial).replace('_', " ");
        let usb = field("usb:").map(str::to_owned);
        let state = match state {
            "device" => "ready",
            "unauthorized" => "unauthorized",
            _ => "offline",
        };
        let app = if state == "ready" { installed_version(serial).await } else { None };
        devices.push(Device { serial: serial.to_owned(), model, state, app, usb });
    }
    Ok(devices)
}

/// What adb said about installing `apk` on `serial`, granting its permissions or not.
async fn adb_install(serial: &str, apk: &Path, grant: bool, within: Duration) -> Result<String> {
    let apk = apk.to_string_lossy().into_owned();
    let mut args = vec!["-s", serial, "install", "-r"];
    if grant {
        args.push("-g");
    }
    args.push(&apk);
    let output = timeout(within, adb::run(&args)).await.context("The phone did not finish installing Orither.")??;
    Ok(format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)))
}

/// Sends `apk` to the phone's `update` feature, which checks it and has its helper install it.
/// The phone answers once it checked it, and again only if installing failed: installing ends
/// the app, and with it the stream.
async fn send_update(session: &Session, apk: &Path) -> Sent {
    let sent = async {
        let size = tokio::fs::metadata(apk).await?.len();
        let mut stream = session.open("update", "install", json!({ "size": size })).await?;
        let mut file = tokio::fs::File::open(apk).await?;
        tokio::io::copy(&mut file, &mut stream.send).await?;
        stream.send.finish()?;
        anyhow::Ok(BufReader::new(stream.recv))
    };
    let mut answers = match sent.await {
        Ok(answers) => answers,
        Err(err) => return Sent::Failed(err),
    };
    let mut line = String::new();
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

/// What the phone's first answer about an update means: nothing when it checked it and goes on.
fn checked(line: &str) -> Option<Sent> {
    let answer: Value = serde_json::from_str(line).unwrap_or_default();
    if answer["checked"] == json!(true) {
        return None;
    }
    let error = answer["error"].as_str().unwrap_or("the phone answered something else").to_owned();
    // The phone's helper is not running, or too old for this: adb may still do it.
    Some(if answer["helper"] == json!(false) { Sent::Failed(anyhow::anyhow!(error)) } else { Sent::Refused(error) })
}

/// Phones plugged in with USB debugging on that Orither's adb does not list, and while there are
/// any, the other adb servers, since only one server can hold a phone.
fn held(devices: &[Device]) -> (Vec<adb::UsbPhone>, Vec<adb::Server>) {
    let listed: HashSet<&str> = devices.iter().filter_map(|device| device.usb.as_deref()).collect();
    let held: Vec<adb::UsbPhone> = adb::usb_phones().into_iter().filter(|phone| !listed.contains(phone.path.as_str())).collect();
    let others = if held.is_empty() { Vec::new() } else { adb::servers().into_iter().filter(|server| !server.orithers).collect() };
    (held, others)
}

async fn installed_version(serial: &str) -> Option<String> {
    let dump = adb::run(&["-s", serial, "shell", "dumpsys", "package", PACKAGE]).await.ok()?;
    String::from_utf8_lossy(&dump.stdout).lines().find_map(|line| line.trim().strip_prefix("versionName=").map(str::to_owned))
}

/// Whether the phone needs this computer's version of the app: it has none, or an older one.
fn outdated(installed: Option<&str>, ours: &str) -> bool {
    let Some(installed) = installed else { return true };
    match (semver::Version::parse(installed), semver::Version::parse(ours)) {
        (Ok(theirs), Ok(ours)) => theirs < ours,
        _ => false,
    }
}

/// How a setup ended: what Android kept off, and what the person can do about it.
struct Done {
    missing: Vec<String>,
    advice: Option<String>,
}

/// Xiaomi, Redmi and POCO phones let a computer grant permissions, and touch the
/// screen, only with this on.
const XIAOMI_SECURITY: &str = "This phone lets a computer turn things on, and use the screen, only with \
USB debugging (Security settings) on. Turn it on in Settings › Additional settings › Developer options \
(it needs a SIM card and a Xiaomi account), restart the phone, then choose Set up again under Turn everything \
on over USB in Orither's settings.";

/// Whether the phone refused to let adb grant the app's permissions, as Xiaomi's do
/// without USB debugging (Security settings).
fn grants_refused(said: &str) -> bool {
    said.contains("INSTALL_GRANT_RUNTIME_PERMISSIONS") || said.contains("INSTALL_GRANT_ALL_REQUESTED_PERMISSIONS")
}

/// The maker, the brand, and where Xiaomi phones keep "USB debugging (Security settings)",
/// which is not documented and so only taken as a no when it says 0.
const XIAOMI_PROPERTIES: &str = "getprop ro.product.manufacturer; getprop ro.product.brand; getprop persist.security.adbinput";

fn xiaomi_input_off(said: &[u8]) -> bool {
    String::from_utf8_lossy(said).lines().nth(2).is_some_and(|line| line.trim() == "0")
}

/// Whether `getprop` names Xiaomi as the maker or brand, which covers Redmi and POCO too.
fn is_xiaomi(said: &[u8]) -> bool {
    let said = String::from_utf8_lossy(said).to_lowercase();
    ["xiaomi", "redmi", "poco"].iter().any(|name| said.lines().any(|line| line.trim() == *name))
}

/// The line of adb's answer that says what went wrong, without Java's stack.
fn gist(said: &str) -> String {
    let line = said
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && *line != "Performing Streamed Install" && !line.starts_with("at "))
        .unwrap_or("");
    let mut gist: String = line.chars().take(300).collect();
    if gist.len() < line.len() {
        gist.push('…');
    }
    gist
}

/// Words a person can act on, for adb's install failures.
fn install_failure(said: &str) -> String {
    if grants_refused(said) {
        return XIAOMI_SECURITY.to_owned();
    }
    let code = said.split(|c: char| !(c.is_ascii_uppercase() || c == '_')).find(|word| word.starts_with("INSTALL_")).unwrap_or("");
    match code {
        "INSTALL_FAILED_UPDATE_INCOMPATIBLE" => "Orither on your phone came from another build. Uninstall it from the phone, then try again.".into(),
        "INSTALL_FAILED_VERIFICATION_FAILURE" => "Play Protect stopped the install. Try again, and on your phone tap More details, then Install anyway.".into(),
        "INSTALL_FAILED_USER_RESTRICTED" => "Your phone did not allow installing over USB. On Xiaomi phones, turn on Install via USB in Developer options, then try again.".into(),
        "INSTALL_FAILED_NO_MATCHING_ABIS" => "Orither needs a phone with a 64-bit ARM processor.".into(),
        "INSTALL_FAILED_OLDER_SDK" => "Orither needs Android 10 or newer.".into(),
        "INSTALL_FAILED_INSUFFICIENT_STORAGE" => "Your phone is out of storage. Free some space, then try again.".into(),
        _ => format!("Installing Orither on your phone failed: {}", gist(said)),
    }
}

/// The TLS provider the updater uses too, set once for the whole process.
pub(crate) fn install_crypto() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_update_notification_names_the_phone_and_both_versions() {
        let (title, text) = update_words(Some("POCO F7"), Some("0.6.2"), "0.6.5");
        assert_eq!(title, "Update Orither on POCO F7");
        assert_eq!(text, "It has 0.6.2, this computer 0.6.5. Click to update it from Settings, with no cable.");
        // An app from before 0.6 says no version, and may need its cable once.
        let (title, text) = update_words(None, None, "0.6.5");
        assert_eq!(title, "Update Orither on your phone");
        assert!(!text.contains("no cable"));
    }

    #[test]
    fn installs_when_missing_or_older() {
        assert!(outdated(None, "0.2.0"));
        assert!(outdated(Some("0.1.1"), "0.2.0"));
        assert!(!outdated(Some("0.2.0"), "0.2.0"));
        assert!(!outdated(Some("0.3.0"), "0.2.0"));
        assert!(outdated(Some("0.2.0-beta.1"), "0.2.0"));
    }

    #[test]
    fn explains_install_failures() {
        let said = "Performing Streamed Install\nadb: failed to install x.apk: Failure [INSTALL_FAILED_VERIFICATION_FAILURE: Install not allowed]";
        assert!(install_failure(said).starts_with("Play Protect stopped"));
        assert!(install_failure("Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: Existing package signatures do not match]").contains("another build"));
        assert!(install_failure("something odd").contains("something odd"));
    }

    /// What a Xiaomi phone without USB debugging (Security settings) says to `install -g`.
    const XIAOMI_REFUSAL: &str = "Performing Streamed Install\nadb.exe: failed to install C:\\Users\\x\\Orither-0.3.0.apk: \
Exception occurred while executing 'install': java.lang.SecurityException: You need the \
android.permission.INSTALL_GRANT_RUNTIME_PERMISSIONS permission to use the \
PackageManager.INSTALL_GRANT_ALL_REQUESTED_PERMISSIONS flag\n\tat com.android.server.pm.PackageInstallerService.createSessionInternal(PackageInstallerService.java:973)\n\tat com.android.server.pm.PackageInstallerService.createSession(PackageInstallerService.java:715)";

    #[test]
    fn a_phone_that_refuses_grants_is_told_apart() {
        assert!(grants_refused(XIAOMI_REFUSAL));
        assert!(!grants_refused("Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]"));
        assert!(install_failure(XIAOMI_REFUSAL).contains("USB debugging (Security settings)"));
    }

    #[test]
    fn xiaomi_phones_are_known_by_maker_or_brand() {
        assert!(is_xiaomi(b"Xiaomi\nPOCO\n"));
        assert!(is_xiaomi(b"Xiaomi\r\nRedmi\r\n"));
        assert!(!is_xiaomi(b"Google\ngoogle\n"));
        assert!(!is_xiaomi(b"samsung\nsamsung\n"));
    }

    #[test]
    fn xiaomis_input_setting_counts_only_when_it_says_off() {
        assert!(xiaomi_input_off(b"Xiaomi\nPOCO\n0\n"));
        assert!(!xiaomi_input_off(b"Xiaomi\nPOCO\n1\n"));
        assert!(!xiaomi_input_off(b"Xiaomi\nRedmi\n\n"));
        assert!(!xiaomi_input_off(b"Google\ngoogle\n"));
    }

    #[test]
    fn reads_what_the_phone_says_of_an_update() {
        assert!(checked(r#"{"checked":true}"#).is_none());
        let older = checked(r#"{"error":"that Orither (0.4.0) is older than this one (0.5.1)","helper":true}"#);
        assert!(matches!(older, Some(Sent::Refused(why)) if why.contains("older")));
        // Its helper cannot install it, so adb gets a try.
        assert!(matches!(checked(r#"{"error":"not running","helper":false}"#), Some(Sent::Failed(_))));
        assert!(matches!(checked("not json"), Some(Sent::Refused(_))));
    }

    #[test]
    fn takes_a_phone_by_its_id() {
        let id = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        assert_eq!(peer_of(&json!({ "peer": id })).unwrap().to_string(), id);
        assert!(peer_of(&json!({})).is_err());
        assert!(peer_of(&json!({ "peer": "nobody" })).is_err());
    }

    #[test]
    fn a_failure_is_shown_without_the_java_stack() {
        let said = "Performing Streamed Install\nadb: failed to install x.apk: Exception: something broke\n\tat a.b(C.java:1)\n\tat d.e(F.java:2)";
        assert_eq!(gist(said), "adb: failed to install x.apk: Exception: something broke");
    }
}
