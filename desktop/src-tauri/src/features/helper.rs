//! Starts the phone's helper, the part of Orither that runs there with adb's rights,
//! whenever it is not running, and keeps it running. Only adb can start it. With the
//! phone plugged in that is one command. Without a cable the phone opens Android's
//! wireless debugging for a moment and this computer's adb reaches it through the link,
//! so a phone that restarted far from its computer comes back without anyone plugging
//! it in.
//!
//! The helper dies whenever the phone's adbd stops, as it does when another computer
//! switches USB debugging to Wi-Fi or authorizations are revoked. The phone notices at
//! once and says why (`helper/lost`), and this computer starts it again, trying for as
//! long as the phone stays connected.

use std::{
    collections::HashMap,
    env, fmt,
    future::Future,
    net::Ipv4Addr,
    path::PathBuf,
    process::Output,
    sync::{Arc, LazyLock, Mutex as Shared},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use orither_link::{Peer, PeerId, Session};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tauri::async_runtime::{self, JoinHandle};
use tokio::{
    net::TcpListener,
    sync::{
        Mutex, Notify,
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    },
    time::{Instant, sleep, timeout},
};

use super::{Feature, Phone};
use crate::preferences;

/// How long the phone may take to say what works on it.
const ACCESS_WITHIN: Duration = Duration::from_secs(3);
/// How long the helper may take to answer once it was started. It takes a second or so, and several
/// while the phone is still busy with its own start.
const STARTS_WITHIN: Duration = Duration::from_secs(20);
const STARTED_CHECK: Duration = Duration::from_millis(250);
/// How long the phone may take to accept this computer's key over the network.
const ONLINE_WITHIN: Duration = Duration::from_secs(15);
const ONLINE_CHECK: Duration = Duration::from_millis(500);
/// After a failure worth waiting out, such as a phone not on Wi-Fi yet, the first retry
/// comes after this, and each next one waits twice as long, up to [`LAST_RETRY`].
const FIRST_RETRY: Duration = Duration::from_secs(10);
const LAST_RETRY: Duration = Duration::from_secs(10 * 60);
/// While the person has to do something first, such as plug the phone in, the cable is
/// looked for this often. Nothing reaches the phone for it.
const LOOK_FOR_USB: Duration = Duration::from_secs(20);
/// A phone says when its helper dies, and is asked anyway now and then, in case it could not.
const ASK_ANYWAY: Duration = Duration::from_secs(5 * 60);
/// When this computer last reached each phone over USB, which is what keeps Android from
/// forgetting its key: connections over Wi-Fi do not count.
const CONTACT: &str = "helper-contact";
/// The last of each phone's helper deaths that the person heard about, by its time.
const EXPLAINED: &str = "helper-explained";
/// Android's own limit, when the phone keeps it: a key lapses 7 days after its last USB use.
const DEFAULT_KEY_TIMEOUT_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// How long the phone may take over [`network`]: it waits a minute for the person, and before that for
/// a question that is open already.
const NETWORK_WITHIN: Duration = Duration::from_secs(135);

const NEEDS_USB: &str =
    "Connect your phone to this computer with a USB cable once, so that all of Orither can start on it.";
const NEEDS_TRUST: &str = "Allow USB debugging on your phone, with Always allow from this computer ticked.";
const NEEDS_WIFI: &str = "Connect your phone to Wi-Fi, so that all of Orither can start on it without a cable.";
const NEEDS_KEY: &str = "Your phone no longer knows this computer. Plug it into this computer once and allow USB debugging, with Always allow ticked.";
const REVOKED: &str = "Your phone no longer knows this computer: its USB debugging authorizations were revoked. Plug it into this computer once and allow USB debugging, with Always allow ticked.";
const EXPIRED: &str = "Your phone forgot this computer, as Android does 7 days after the cable was last used. Plug it into this computer once and allow USB debugging.";
const TEMPORARY: &str = "Your phone allowed this computer only until USB debugging restarted, as Always allow was not ticked. Plug it into this computer once and allow USB debugging, with Always allow from this computer ticked.";
const UNREACHABLE: &str = "Your phone's wireless debugging did not answer.";
const NOT_ALLOWED: &str =
    "Wireless debugging is not allowed on your phone's Wi-Fi. Allow it in Orither on your phone, or plug the phone in once.";
const DEVELOPER_OFF: &str =
    "Developer options are off on your phone. Turn them on again, with USB debugging, so that all of Orither can start.";
const DID_NOT_START: &str = "Not all of Orither started on your phone.";

/// One start at a time, since each one goes through the same adb and the same phone.
static STARTING: Mutex<()> = Mutex::const_new(());

/// Why the helper could not start, when trying again a little later may help.
#[derive(Debug)]
struct Later(&'static str);

impl fmt::Display for Later {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Later {}

#[derive(Deserialize)]
struct Status {
    running: bool,
    launch: String,
    model: String,
    /// Whether the phone can open its wireless debugging.
    recovers: bool,
    /// Why the helper last stopped, when that was recent.
    #[serde(default)]
    stopped: Option<Stopped>,
}

/// Why the phone's helper stopped, as the phone saw it (`helper/lost`, and `stopped` in `helper/status`).
#[derive(Deserialize, Clone, Debug, PartialEq)]
struct Stopped {
    /// One of the phone's `Why` ids.
    why: String,
    /// When, in milliseconds since 1970.
    at: u64,
    /// `adb_allowed_connection_time` before it stopped: empty for Android's default, 0 for never.
    #[serde(default)]
    timeout: String,
    /// The keys adbd kept before it stopped, by fingerprint.
    #[serde(default)]
    keys: Vec<String>,
}

async fn status(session: &Session) -> Result<Status> {
    Ok(serde_json::from_value(session.call("helper", "status", json!({})).await?)?)
}

/// Whether the phone's own Wireless debugging may bring the helper back after a restart, on the network
/// the phone is on (`helper/network`).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Network {
    Allowed,
    /// Allowed without the tick, which a restart ends.
    Once,
    Refused,
    Unanswered,
    /// Not allowed yet, as far as the phone knows.
    Unknown,
    NoWifi,
    /// This Android has no Wireless debugging.
    Never,
    Developer,
    Permission,
}

/// Asks the phone how it stands with the network, and has Android ask the person if `ask` is set.
pub async fn network(session: &Session, ask: bool) -> Result<Network> {
    #[derive(Deserialize)]
    struct Said {
        state: Network,
    }
    let _opening = ask.then(|| Opening::on(session.peer()));
    let said = timeout(NETWORK_WITHIN, session.call("helper", "network", json!({ "ask": ask }))).await;
    let said: Said = serde_json::from_value(said.context("the phone did not say whether it may bring the helper back")??)?;
    Ok(said.state)
}

/// Those that draw Android's question about the network themselves, by the phone that asks it.
static DRAWN: LazyLock<Shared<HashMap<PeerId, Arc<Notify>>>> = LazyLock::new(Default::default);

/// Hears when Android asks the person about the phone's network, for as long as it lives.
pub struct Question(PeerId, Arc<Notify>);

impl Question {
    pub fn of(peer: PeerId) -> Self {
        let asked = Arc::new(Notify::new());
        DRAWN.lock().unwrap().insert(peer, asked.clone());
        Self(peer, asked)
    }

    pub async fn asked(&self) {
        self.1.notified().await;
    }
}

impl Drop for Question {
    fn drop(&mut self) {
        DRAWN.lock().unwrap().remove(&self.0);
    }
}

/// The phones that open Wireless debugging now, once for each time they do. Android may be asking the
/// person meanwhile, and its question goes with the app that brought it up.
static OPENING: Shared<Vec<PeerId>> = Shared::new(Vec::new());

struct Opening(PeerId);

impl Opening {
    fn on(peer: PeerId) -> Self {
        OPENING.lock().unwrap().push(peer);
        Self(peer)
    }

    fn is_on(peer: &PeerId) -> bool {
        OPENING.lock().unwrap().contains(peer)
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        let mut opening = OPENING.lock().unwrap();
        if let Some(at) = opening.iter().position(|peer| *peer == self.0) {
            opening.remove(at);
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
enum Opened {
    Ready { port: u16 },
    Permission,
    Wifi,
    Unreachable,
    Denied,
    Unfamiliar,
    Developer,
}

/// Starts the helper on the phone, unless it is running already.
pub async fn ensure_engine(phone: &Phone, session: &Session) -> Result<()> {
    let _alone = STARTING.lock().await;
    let status = status(session).await?;
    start(phone, session, &status, false).await
}

/// Readies the phone for one of the things its `access/list` names: nothing to do where its app
/// does that by itself, and otherwise its helper has to run.
pub async fn ensure_able(phone: &Phone, session: &Session, thing: &str) -> Result<()> {
    if let Ok(Ok(works)) = timeout(ACCESS_WITHIN, session.call("access", "list", Value::Null)).await
        && by_app(&works, thing)
    {
        return Ok(());
    }
    ensure_engine(phone, session).await
}

/// Whether the phone's app itself does `thing` now.
fn by_app(works: &Value, thing: &str) -> bool {
    works["items"].as_array().into_iter().flatten().any(|item| {
        item["id"] == thing && item["by"] == "app" && matches!(item["state"].as_str(), Some("ready" | "asks"))
    })
}

/// Starts the helper as `status` found it, under [`STARTING`]. `asked` as for [`open`].
async fn start(phone: &Phone, session: &Session, status: &Status, asked: bool) -> Result<()> {
    if status.running {
        return Ok(());
    }
    let found = usb(&status.model, &status.launch).await;
    match found {
        Ok(Usb::Ready(serial)) => {
            tracing::info!("starting the helper over the cable, at {serial}");
            launch(session, &serial, &status.launch).await?;
            touched(phone, &session.peer());
        }
        _ if status.recovers => {
            if let Err(err) = wake(phone, session, status, asked).await {
                // Refused over Wi-Fi with a phone asking on USB: it is likely this one, plugged in to fix that.
                if matches!(found, Ok(Usb::Unauthorized)) && err.to_string() == NEEDS_KEY {
                    bail!(NEEDS_TRUST);
                }
                return Err(err);
            }
        }
        Ok(Usb::Unauthorized) => bail!(NEEDS_TRUST),
        Ok(Usb::Absent) => bail!(NEEDS_USB),
        Err(err) => return Err(err),
    }
    until_it_runs(|| async { Ok(self::status(session).await?.running) }).await
}

/// Starts the helper without a cable. `asked` as for [`open`].
async fn wake(phone: &Phone, session: &Session, status: &Status, asked: bool) -> Result<()> {
    let woke = async {
        let port = open(session, asked).await?;
        phone.tell_ui("helper", "waking", json!({}));
        reach(session, port, |serial| async move { launch(session, &serial, &status.launch).await }).await
    }
    .await;
    phone.tell_ui("helper", "woke", json!({}));
    woke
}

/// Waits for the helper that was just started to answer, which `runs` asks.
async fn until_it_runs<F: Future<Output = Result<bool>>>(runs: impl Fn() -> F) -> Result<()> {
    let deadline = Instant::now() + STARTS_WITHIN;
    while Instant::now() < deadline {
        sleep(STARTED_CHECK).await;
        if runs().await? {
            return Ok(());
        }
    }
    bail!(Later(DID_NOT_START))
}

async fn adb(args: &[&str]) -> Result<Output> {
    crate::adb::run(args).await
}

async fn shell(serial: &str, command: &str) -> Result<()> {
    if !adb(&["-s", serial, "shell", command]).await?.status.success() {
        bail!(DID_NOT_START);
    }
    Ok(())
}

/// Starts the helper with `command` on the phone adb knows as `serial`, once it is this computer's
/// turn: a start replaces the helper that runs, and another computer may be at it. The phone answers
/// when that one's helper runs, which leaves nothing to do here, or when nothing came of it.
async fn launch(session: &Session, serial: &str, command: &str) -> Result<()> {
    if session.call("helper", "turn", Value::Null).await?["start"] == true {
        return shell(serial, command).await;
    }
    tracing::info!("another one started the helper meanwhile");
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Usb {
    Ready(String),
    /// Some phone waits for its user to allow this computer, likely this one.
    Unauthorized,
    Absent,
}

/// Finds this phone on USB: a device of its model that has this very install of Orither,
/// since phones of one model look alike to adb (two emulators of one image do too), and
/// the launch command must not reach another phone, where it would stop that phone's
/// engine. `launch` names the install by its APK's path, which Android picks at random.
async fn usb(model: &str, launch: &str) -> Result<Usb> {
    let listed = adb(&["devices", "-l"]).await?;
    let (candidates, asking) = find(&String::from_utf8_lossy(&listed.stdout), model);
    for serial in &candidates {
        if installed_on(serial, launch).await? {
            return Ok(Usb::Ready(serial.clone()));
        }
    }
    Ok(if asking { Usb::Unauthorized } else { Usb::Absent })
}

/// Whether the phone on USB as `serial` has the install of Orither that `launch`, a linked
/// phone's launch command, starts the engine from: whether that linked phone is this one.
pub async fn installed_on(serial: &str, launch: &str) -> Result<bool> {
    let Some(apk) = apk_of(launch) else { return Ok(false) };
    let said = adb(&["-s", serial, "shell", "pm", "path", PACKAGE]).await?;
    Ok(has_install(&String::from_utf8_lossy(&said.stdout), apk))
}

const PACKAGE: &str = "dev.orither";

/// The devices on USB of `model`, which adb lists only once a phone has allowed this
/// computer, and whether some phone still waits for its user to allow it, likely this one.
fn find(listed: &str, model: &str) -> (Vec<String>, bool) {
    let model = format!("model:{}", model.replace(' ', "_"));
    let mut found = Vec::new();
    let mut asking = false;
    for line in listed.lines().skip(1) {
        let mut words = line.split_whitespace();
        let (Some(serial), Some(state)) = (words.next(), words.next()) else { continue };
        // Devices over the network have an address for a name.
        if serial.contains(':') {
            continue;
        }
        match state {
            "device" if words.any(|word| word == model) => found.push(serial.to_owned()),
            "unauthorized" => asking = true,
            _ => {}
        }
    }
    (found, asking)
}

/// The APK the launch command runs the engine from.
fn apk_of(launch: &str) -> Option<&str> {
    launch.split_whitespace().find_map(|word| word.strip_prefix("CLASSPATH=")).filter(|apk| apk.ends_with(".apk"))
}

/// Whether `pm path` lists `apk`, so that the phone it ran on has that install.
fn has_install(said: &str, apk: &str) -> bool {
    said.lines().any(|line| line.trim().strip_prefix("package:") == Some(apk))
}

/// Has the phone open its wireless debugging, and returns the port it is on. `asked` says that the
/// person pressed a button for it here, so Android may ask them on the phone. Without that, the
/// phone lets it ask only once after they did something there.
async fn open(session: &Session, asked: bool) -> Result<u16> {
    let _opening = Opening::on(session.peer());
    let opened = session.call("helper", "open", json!({ "quiet": false, "asked": asked })).await?;
    match serde_json::from_value(opened)? {
        Opened::Ready { port } => Ok(port),
        Opened::Permission => bail!(NEEDS_USB),
        Opened::Wifi => bail!(Later(NEEDS_WIFI)),
        Opened::Unreachable => bail!(Later(UNREACHABLE)),
        // Nobody was asked, or the answer was no, or there was none.
        Opened::Denied | Opened::Unfamiliar => bail!(NOT_ALLOWED),
        Opened::Developer => bail!(DEVELOPER_OFF),
    }
}

/// Reaches the phone's adbd at the `port` it opened, carried by the link, and hands `act` the
/// serial adb knows it by for the moment. The phone then closes its wireless debugging again.
async fn reach<T, F, Fut>(session: &Session, port: u16, act: F) -> Result<T>
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = Result<T>>,
{
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let serial = listener.local_addr()?.to_string();
    let carrying = async_runtime::spawn(carry(listener, session.clone(), port));
    let reached = async {
        log_in(&serial).await?;
        tracing::info!("the phone let this computer in over Wireless debugging: its port {port}, carried by the link to {serial}");
        act(serial.clone()).await
    }
    .await;
    let _ = adb(&["disconnect", &serial]).await;
    carrying.abort();
    let _ = session.notify("helper", "close", json!({}));
    reached
}

/// Runs `act` with this computer's adb reaching the phone with no cable: the phone opens its
/// wireless debugging for the moment, and the link carries adb to it, as for starting the helper
/// after a restart. Only for a phone that allows it (`After restarts`, [`recovers`]).
pub async fn through_wireless<T, F, Fut>(session: &Session, act: F) -> Result<T>
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = Result<T>>,
{
    let _alone = STARTING.lock().await;
    let port = open(session, false).await?;
    reach(session, port, act).await
}

/// Whether the phone's helper runs.
pub async fn runs(session: &Session) -> Result<bool> {
    Ok(status(session).await?.running)
}

/// Whether the phone lets this computer's adb in over wireless debugging, through the link.
pub async fn recovers(session: &Session) -> Result<bool> {
    Ok(status(session).await?.recovers)
}

/// The serial adb knows this phone by on USB, when it is plugged in and allows this computer.
pub async fn on_usb(session: &Session) -> Result<Option<String>> {
    let status = status(session).await?;
    Ok(match usb(&status.model, &status.launch).await? {
        Usb::Ready(serial) => Some(serial),
        Usb::Unauthorized | Usb::Absent => None,
    })
}

/// Carries each connection adb makes to `listener` to the phone's adbd.
async fn carry(listener: TcpListener, session: Session, port: u16) {
    while let Ok((socket, _)) = listener.accept().await {
        let session = session.clone();
        async_runtime::spawn(async move {
            let (reader, writer) = socket.into_split();
            let carried = match session.open("helper", "connect", json!({ "port": port })).await {
                Ok(stream) => stream.bridge(reader, writer).await,
                Err(err) => Err(err),
            };
            if let Err(err) = carried {
                tracing::debug!("carrying adb: {err:#}");
            }
        });
    }
}

/// What `adb connect` said about the phone's adbd through the link.
#[derive(Debug, PartialEq)]
enum Connect {
    Connected,
    /// adbd refused this computer's key over TLS.
    Refused,
    Failed,
}

/// Reads `adb connect`. Older adb says it failed to authenticate. adb 37 says only "failed to
/// connect to <serial>", with no reason after it, as adbd ends the TLS handshake: a failure to
/// reach the address itself names a reason, and the address is this computer's own listener,
/// which always answers.
fn connect_said(said: &str, serial: &str) -> Connect {
    let said = said.trim();
    if said.contains("connected to") && !said.contains("failed") {
        Connect::Connected
    } else if said.contains("authenticate") || said == format!("failed to connect to {serial}") {
        Connect::Refused
    } else {
        Connect::Failed
    }
}

/// Connects adb, and waits for the phone to accept this computer's key. A phone that refuses
/// it over TLS no longer knows this computer, and only the cable fixes that.
async fn log_in(serial: &str) -> Result<()> {
    let mut refusals = 0;
    loop {
        let connected = adb(&["connect", serial]).await?;
        let said = String::from_utf8_lossy(&connected.stdout);
        match connect_said(&said, serial) {
            Connect::Connected => break,
            // Twice, so that one handshake cut short by a slow link is not taken for a refusal.
            Connect::Refused if refusals == 0 => {
                refusals += 1;
                sleep(ONLINE_CHECK).await;
            }
            Connect::Refused => bail!(NEEDS_KEY),
            Connect::Failed => {
                tracing::debug!("adb connect: {}", said.trim());
                bail!(Later(UNREACHABLE));
            }
        }
    }
    let deadline = Instant::now() + ONLINE_WITHIN;
    while Instant::now() < deadline {
        let state = adb(&["-s", serial, "get-state"]).await?;
        if String::from_utf8_lossy(&state.stdout).trim() == "device" {
            tracing::info!("adb is connected, at {serial}");
            return Ok(());
        }
        sleep(ONLINE_CHECK).await;
    }
    bail!(NEEDS_KEY)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// When this computer last reached each phone over USB, in seconds since 1970.
fn contacts(phone: &Phone) -> HashMap<String, u64> {
    preferences::read(&phone.app, CONTACT).unwrap_or_default()
}

fn touched(phone: &Phone, peer: &PeerId) {
    let mut contacts = contacts(phone);
    contacts.insert(peer.to_string(), now());
    preferences::write(&phone.app, CONTACT, &contacts);
}

/// The file adb keeps this computer's public key in, under the home folder. adb 37 takes
/// it from there even with `ANDROID_USER_HOME` set.
fn key_file() -> Option<PathBuf> {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(PathBuf::from(home).join(".android").join("adbkey.pub"))
}

/// This computer's adb key, named the way the phone names the keys it keeps.
fn own_key() -> Option<String> {
    let text = std::fs::read_to_string(key_file()?).ok()?;
    Some(fingerprint(text.split_whitespace().next()?))
}

fn fingerprint(key: &str) -> String {
    Sha256::digest(key.as_bytes()).iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

/// Says why the phone stopped knowing this computer, when its helper stopped: `stopped`
/// is what the phone said then, `last_usb` when this computer last reached it by cable.
fn refused(stopped: Option<&Stopped>, mine: Option<&str>, last_usb: Option<u64>, now_secs: u64) -> &'static str {
    let Some(stopped) = stopped else { return NEEDS_KEY };
    if let Some(mine) = mine {
        // Kept keys are those allowed with Always allow. Others last until adbd restarts.
        if !stopped.keys.is_empty() && !stopped.keys.iter().any(|key| key == mine) {
            return TEMPORARY;
        }
    }
    let limit = match stopped.timeout.trim() {
        "0" => return REVOKED,
        "" => DEFAULT_KEY_TIMEOUT_MS,
        set => set.parse().unwrap_or(DEFAULT_KEY_TIMEOUT_MS),
    };
    match last_usb {
        Some(last) if (last + limit / 1000) < now_secs => EXPIRED,
        Some(_) => REVOKED,
        None => NEEDS_KEY,
    }
}

/// Why the helper stopped, in words.
fn words(why: &str) -> &'static str {
    match why {
        "developer-options" => "Developer options were turned off on your phone, which turns USB debugging off.",
        "usb-debugging" => "USB debugging was turned off on your phone.",
        "tcpip" => "A computer switched your phone's USB debugging to Wi-Fi (adb tcpip), which restarts it.",
        "usb" => "A computer switched your phone's USB debugging back to USB (adb usb), which restarts it.",
        "usb-mode" => "Your phone's USB mode changed, which restarts USB debugging on it.",
        "restarted" => "USB debugging restarted on your phone, as it does when its authorizations are revoked or it is turned off and on.",
        "stopped" => "It stopped by itself.",
        _ => "USB debugging stopped on your phone.",
    }
}

/// Why the helper stopped, as the phone guesses the moment it dies. That adbd restarted is only
/// sure once the next helper has looked, so the guess says "most likely".
fn guessed(why: &str) -> &'static str {
    match why {
        "restarted" => "Most likely USB debugging restarted on your phone, as it does when another computer switches it to Wi-Fi, when its authorizations are revoked, or when it is turned off and on.",
        why => words(why),
    }
}

/// What the person hears once the helper runs again after `stopped`.
fn back(stopped: &Stopped) -> String {
    let words = words(&stopped.why);
    if stopped.why == "usb-debugging" {
        format!("{words} Orither turned it on again, as a part of it needs that.")
    } else {
        words.to_owned()
    }
}

/// What the phone said, which the helper's supervisor acts on.
enum Heard {
    Lost(Stopped),
    /// Something changed that may let a start work now, such as the person allowing Wireless
    /// debugging after the phone stopped waiting, or turning Developer options back on.
    Retry,
    /// The person at the computer asked for another try, and hears what comes of it.
    Asked,
}

/// What the supervisor is waiting for.
#[derive(Debug, PartialEq)]
enum Next {
    /// The helper runs: until the phone says it stopped.
    Running,
    /// Something worth waiting out: try again after this long.
    Retry(Duration),
    /// The person has to do something first, such as plug the phone in.
    Person,
}

/// The wait after `failures` failures in a row that are worth waiting out.
fn backoff(failures: u32) -> Duration {
    FIRST_RETRY.saturating_mul(1 << failures.min(16)).min(LAST_RETRY)
}

/// Keeps the phone's helper running for as long as `session` lasts: starts it, and again
/// whenever the phone says it stopped, waiting out failures with a growing pause and no end.
async fn supervise(phone: Phone, session: Session, mut heard: UnboundedReceiver<Heard>) {
    let peer = session.peer();
    let mine = own_key();
    let mut failures = 0;
    let mut next = Next::Retry(Duration::ZERO);
    // The phone's model and launch command, to look for it on USB without asking it.
    let mut known: Option<(String, String)> = None;
    // The newest death the phone told of, which explains a refusal, and the last one explained.
    let mut stopped: Option<Stopped> = None;
    let mut told: Option<String> = None;
    while session.is_alive() {
        let wait = match next {
            Next::Running => ASK_ANYWAY,
            Next::Retry(wait) => wait,
            Next::Person => LOOK_FOR_USB,
        };
        let mut asked = false;
        let kicked = match timeout(wait, heard.recv()).await {
            Ok(Some(Heard::Lost(lost))) => {
                stopped = Some(lost);
                true
            }
            Ok(Some(Heard::Retry)) => true,
            Ok(Some(Heard::Asked)) => {
                told = None;
                asked = true;
                true
            }
            Ok(None) => return,
            Err(_) => false,
        };
        // Waiting on the person: only the cable can change that, and looking costs the phone nothing.
        if next == Next::Person && !kicked {
            let on_usb = match &known {
                Some((model, launch)) => matches!(usb(model, launch).await, Ok(Usb::Ready(_) | Usb::Unauthorized)),
                None => false,
            };
            if !on_usb {
                continue;
            }
        }
        let attempt = async {
            let _alone = STARTING.lock().await;
            let status = status(&session).await?;
            let result = start(&phone, &session, &status, asked).await;
            Ok::<_, anyhow::Error>((status, result))
        }
        .await;
        let (status, result) = match attempt {
            Ok(done) => done,
            // The phone did not answer: the session is going, or about to.
            Err(err) => {
                tracing::debug!("the helper's status: {err:#}");
                next = Next::Retry(backoff(failures));
                failures += 1;
                continue;
            }
        };
        known = Some((status.model.clone(), status.launch.clone()));
        if let Some(latest) = status.stopped.clone()
            && stopped.as_ref().is_none_or(|known| known.at <= latest.at)
        {
            stopped = Some(latest);
        }
        match result {
            Ok(()) => {
                failures = 0;
                told = None;
                if next != Next::Running {
                    tracing::info!("the phone's helper runs");
                }
                next = Next::Running;
                // Says why it had stopped, once, with the phone's better answer now that it runs.
                let after = match status.running {
                    true => status.stopped,
                    false => self::status(&session).await.ok().and_then(|now| now.stopped),
                };
                if let Some(after) = after.or_else(|| stopped.clone()) {
                    let mut explained: HashMap<String, u64> = preferences::read(&phone.app, EXPLAINED).unwrap_or_default();
                    if explained.get(&peer.to_string()) != Some(&after.at) {
                        explained.insert(peer.to_string(), after.at);
                        preferences::write(&phone.app, EXPLAINED, &explained);
                        phone.tell_ui("helper", "back", json!({ "why": back(&after) }));
                    }
                }
            }
            Err(err) if err.is::<Later>() => {
                tracing::debug!("the helper did not start, trying again: {err:#}");
                next = Next::Retry(backoff(failures));
                failures += 1;
            }
            Err(err) => {
                let mut error = format!("{err:#}");
                if error == NEEDS_KEY {
                    let last_usb = contacts(&phone).get(&peer.to_string()).copied();
                    error = refused(stopped.as_ref(), mine.as_deref(), last_usb, now()).to_owned();
                }
                tracing::debug!("the helper did not start: {error}");
                // Only a phone that was set up to come back without the cable, or one whose helper
                // just stopped, expects to hear of it.
                if (status.recovers || stopped.is_some()) && told.as_deref() != Some(&error) {
                    tell_failed(&phone, &peer, &error);
                }
                told = Some(error);
                next = Next::Person;
            }
        }
    }
}

/// Says that the helper does not run. Where only the network stands in the way, Android can ask again.
fn tell_failed(phone: &Phone, peer: &PeerId, error: &str) {
    phone.tell_ui("helper", "failed", json!({ "error": error, "network": error == NOT_ALLOWED, "phone": peer.to_string() }));
}

/// Has Android ask about the network now, while the person is at the phone, rather than after a
/// restart, and tells what came of it.
async fn rehearse(phone: Phone, session: Session) {
    let _alone = STARTING.lock().await;
    let Ok(status) = status(&session).await else { return };
    phone.tell_ui("helper", "rehearsing", json!({}));
    let came = async {
        if status.running {
            return match network(&session, false).await? {
                Network::Allowed => Ok(Network::Allowed),
                _ => network(&session, true).await,
            };
        }
        // The same question lets this computer start the helper, for which a yes without the tick is enough.
        wake(&phone, &session, &status, true).await?;
        until_it_runs(|| async { runs(&session).await }).await?;
        Ok(match network(&session, false).await? {
            Network::Unknown => Network::Once,
            known => known,
        })
    }
    .await;
    match came {
        Err(err) if !status.running => tell_failed(&phone, &session.peer(), &format!("{err:#}")),
        came => {
            let (title, detail, again) = after_restart(came);
            phone.tell_ui("helper", "rehearsed", json!({ "title": title, "detail": detail, "again": again, "phone": session.peer().to_string() }));
        }
    }
}

/// What becomes of the helper, which runs now, after a restart of the phone: in words, and whether
/// asking again can change it.
fn after_restart(came: Result<Network>) -> (&'static str, String, bool) {
    const NOT_COVERED: &str = "Restarts are not covered";
    let came = came.or_else(|err| if err.to_string() == NOT_ALLOWED { Ok(Network::Refused) } else { Err(err) });
    let (title, detail, again) = match came {
        Ok(Network::Allowed) => return ("Restarts are covered", "Your phone starts Orither again by itself".into(), false),
        Ok(Network::Once) => (
            "After a restart, your phone asks again",
            "Press Ask again and tick Always allow on this network, and it starts Orither by itself.",
            true,
        ),
        Ok(Network::Refused | Network::Unanswered | Network::Unknown) => {
            (NOT_COVERED, "After one, plug the phone in once. Or press Ask again now and tap Allow on the phone.", true)
        }
        Ok(Network::NoWifi) => (NOT_COVERED, "Connect the phone to Wi-Fi and press Ask again.", true),
        Ok(Network::Never | Network::Developer | Network::Permission) => (NOT_COVERED, "After one, plug the phone in once.", false),
        Err(err) => return (NOT_COVERED, format!("Everything works now. {err:#}"), true),
    };
    (title, format!("Everything works now. {detail}"), again)
}

/// Each connected phone's supervisor, and how to reach it.
struct Supervisor {
    heard: UnboundedSender<Heard>,
    task: JoinHandle<()>,
}

pub struct Helper {
    phone: Phone,
    supervisors: Shared<HashMap<PeerId, Supervisor>>,
}

impl Helper {
    pub fn new(phone: Phone) -> Arc<dyn Feature> {
        Arc::new(Self { phone, supervisors: Shared::new(HashMap::new()) })
    }

    fn tell(&self, peer: &PeerId, heard: Heard) {
        if let Some(supervisor) = self.supervisors.lock().unwrap().get(peer) {
            let _ = supervisor.heard.send(heard);
        }
    }
}

#[async_trait::async_trait]
impl Feature for Helper {
    fn id(&self) -> &'static str {
        "helper"
    }

    /// `rehearse` has the phone ask about its network again, as when Android's question went unseen.
    /// `start {phone}` tries once more to start that phone's helper, which asks too.
    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        match method {
            "rehearse" => {
                if let Ok(session) = self.phone.session_for(body["peer"].as_str()) {
                    async_runtime::spawn(rehearse(self.phone.clone(), session));
                }
            }
            "start" => {
                if let Some(peer) = body["phone"].as_str().and_then(|id| id.parse().ok()) {
                    self.tell(&peer, Heard::Asked);
                }
            }
            _ => return None,
        }
        Some(Ok(Value::Null))
    }

    /// Other features lean on the helper, so it should not wait to be needed.
    fn connected(&self, session: &Session) {
        let (heard, hearing) = unbounded_channel();
        let task = async_runtime::spawn(supervise(self.phone.clone(), session.clone(), hearing));
        let replaced = self.supervisors.lock().unwrap().insert(session.peer(), Supervisor { heard, task });
        if let Some(old) = replaced {
            old.task.abort();
        }
    }

    fn in_use(&self, peer: &PeerId) -> bool {
        Opening::is_on(peer)
    }

    fn replaced(&self, old: &PeerId, new: &Peer) {
        for name in [CONTACT, EXPLAINED] {
            preferences::hand_over_file(&self.phone.app, name, old, &new.id);
        }
    }

    fn disconnected(&self, peer: &PeerId) {
        if let Some(gone) = self.supervisors.lock().unwrap().remove(peer) {
            gone.task.abort();
        }
    }

    fn notice(&self, peer: &PeerId, method: &str, body: &Value) -> bool {
        match method {
            "lost" => {
                let Ok(stopped) = serde_json::from_value::<Stopped>(body.clone()) else { return true };
                tracing::info!("the phone's helper stopped: {}", stopped.why);
                self.phone.tell_ui("helper", "lost", json!({ "why": guessed(&stopped.why) }));
                self.tell(peer, Heard::Lost(stopped));
            }
            "retry" => self.tell(peer, Heard::Retry),
            "asking" => match DRAWN.lock().unwrap().get(peer) {
                Some(asked) => asked.notify_one(),
                None => return false,
            },
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTED: &str = "List of devices attached\n\
        127.0.0.1:40111 device product:pirates model:POCO_F7 device:pirates transport_id:4\n\
        R5CT1234 device usb:1-2 product:a54 model:SM_A546B device:a54x transport_id:2\n\
        8f1c2d3e device usb:1-1 product:pirates model:POCO_F7 device:pirates transport_id:3\n";

    #[test]
    fn phones_on_usb_are_found_by_their_model() {
        assert_eq!(find(LISTED, "POCO F7"), (vec!["8f1c2d3e".to_owned()], false));
        assert_eq!(find(LISTED, "SM-A556B"), (vec![], false));
        // Two of one model: both are candidates, told apart by their install.
        let twins = "List of devices attached\n\
            emulator-5580 device product:sdk_gphone64_x86_64 model:sdk_gphone64_x86_64 transport_id:1\n\
            emulator-5582 device product:sdk_gphone64_x86_64 model:sdk_gphone64_x86_64 transport_id:2\n";
        assert_eq!(find(twins, "sdk_gphone64_x86_64").0, ["emulator-5580", "emulator-5582"]);
    }

    #[test]
    fn what_the_phones_app_does_itself_needs_no_helper() {
        let works = json!({ "engine": false, "items": [
            { "id": "screen", "state": "asks", "by": "app", "missing": [], "limits": ["asks-each-time"] },
            { "id": "touch", "state": "off", "by": null, "missing": ["accessibility"], "limits": [] },
            { "id": "camera", "state": "ready", "by": "engine", "missing": [], "limits": [] },
        ] });
        assert!(by_app(&works, "screen"));
        assert!(!by_app(&works, "touch"));
        assert!(!by_app(&works, "camera"));
        assert!(!by_app(&works, "nothing"));
        assert!(!by_app(&Value::Null, "screen"));
    }

    #[test]
    fn a_phone_is_in_use_until_its_last_question_is_over() {
        let phone = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a".parse().unwrap();
        let (setup, start) = (Opening::on(phone), Opening::on(phone));
        drop(setup);
        assert!(Opening::is_on(&phone));
        drop(start);
        assert!(!Opening::is_on(&phone));
    }

    #[test]
    fn a_phone_still_asking_is_told_apart_from_none() {
        let asking = "List of devices attached\n8f1c2d3e unauthorized usb:1-1 transport_id:5\n";
        assert_eq!(find(asking, "POCO F7"), (vec![], true));
        assert_eq!(find("List of devices attached\n\n", "POCO F7"), (vec![], false));
    }

    #[test]
    fn a_phone_is_told_from_its_twin_by_its_install() {
        let apk = "/data/app/~~v9AoNKWVxIZdY72oBm7EqQ==/dev.orither--YUyTmXVJb8Sz7fZjUeUww==/base.apk";
        let launch = format!(
            "E=dev.orither.engine; pkill -f \"$E[.]Main\"; mkdir -p /data/local/tmp/orither; CLASSPATH={apk} setsid nohup app_process / $E.Main 5d43 >/data/local/tmp/orither/engine.log 2>&1 &"
        );
        assert_eq!(apk_of(&launch), Some(apk));
        assert_eq!(apk_of("something else"), None);
        assert!(has_install(&format!("package:{apk}\r\n"), apk));
        // The twin's own install, or none at all.
        assert!(!has_install("package:/data/app/~~Qq1==/dev.orither--Zz2==/base.apk\n", apk));
        assert!(!has_install("", apk));
    }

    /// A phone that just restarted took more than two seconds, which once counted as a failure.
    #[test]
    fn a_helper_that_starts_slowly_is_waited_for() {
        let answers = |after: u32| {
            let asked = std::cell::Cell::new(0);
            async_runtime::block_on(async move {
                until_it_runs(|| {
                    asked.set(asked.get() + 1);
                    let runs = asked.get() > after;
                    async move { Ok(runs) }
                })
                .await
            })
        };
        assert!(answers(9).is_ok());
        let gone = async_runtime::block_on(until_it_runs(|| async { bail!("connection lost") })).unwrap_err();
        assert!(!gone.is::<Later>());
    }

    #[test]
    fn every_answer_about_the_network_is_understood() {
        for state in ["allowed", "once", "refused", "unanswered", "unknown", "no-wifi", "never", "developer", "permission"] {
            assert!(serde_json::from_value::<Network>(json!(state)).is_ok(), "{state}");
        }
    }

    #[test]
    fn only_a_yes_for_good_promises_a_restart() {
        use Network::*;
        let covered = |came| after_restart(came).0 == "Restarts are covered";
        assert!(covered(Ok(Allowed)));
        for state in [Once, Refused, Unanswered, Unknown, NoWifi, Never, Developer, Permission] {
            assert!(!covered(Ok(state)), "{state:?}");
        }
        assert!(!covered(Err(anyhow::anyhow!(UNREACHABLE))));
        // As the helper is started, a no comes as an error.
        assert_eq!(after_restart(Err(anyhow::anyhow!(NOT_ALLOWED))), after_restart(Ok(Refused)));
        assert!(after_restart(Ok(Refused)).2 && !after_restart(Ok(Never)).2);
    }

    #[test]
    fn every_answer_to_open_is_understood() {
        let ready: Opened = serde_json::from_value(json!({ "state": "ready", "port": 37099 })).unwrap();
        assert!(matches!(ready, Opened::Ready { port: 37099 }));
        for state in ["permission", "wifi", "unreachable", "denied", "unfamiliar", "developer"] {
            assert!(serde_json::from_value::<Opened>(json!({ "state": state })).is_ok(), "{state}");
        }
    }

    #[test]
    fn only_some_failures_are_worth_waiting_out() {
        assert!(anyhow::anyhow!(Later(NEEDS_WIFI)).is::<Later>());
        assert!(anyhow::anyhow!(Later(DID_NOT_START)).is::<Later>());
        assert!(!anyhow::anyhow!(NOT_ALLOWED).is::<Later>());
        assert!(!anyhow::anyhow!(DEVELOPER_OFF).is::<Later>());
    }

    #[test]
    fn a_refused_key_is_told_from_a_failed_connection() {
        let serial = "127.0.0.1:36391";
        assert_eq!(connect_said("connected to 127.0.0.1:36391\n", serial), Connect::Connected);
        // adb 37.0.1, as adbd's TLS refused the key on the Android 16 emulator.
        assert_eq!(connect_said("failed to connect to 127.0.0.1:36391\n", serial), Connect::Refused);
        assert_eq!(connect_said("failed to authenticate to 127.0.0.1:36391", serial), Connect::Refused);
        assert_eq!(connect_said("failed to connect to '127.0.0.1:36391': Connection refused", serial), Connect::Failed);
        assert_eq!(connect_said("", serial), Connect::Failed);
    }

    #[test]
    fn retries_slow_down_but_never_end() {
        assert_eq!(backoff(0), FIRST_RETRY);
        assert_eq!(backoff(1), FIRST_RETRY * 2);
        assert_eq!(backoff(40), LAST_RETRY);
        assert_eq!(backoff(u32::MAX), LAST_RETRY);
    }

    #[test]
    fn a_status_says_why_the_helper_stopped_where_the_phone_knows() {
        let runs = json!({ "running": true, "launch": "x", "model": "POCO F7", "recovers": true, "stopped": null });
        let status: Status = serde_json::from_value(runs).unwrap();
        assert!(status.running && status.stopped.is_none());
        let stopped = json!({ "running": false, "launch": "x", "model": "m", "recovers": true,
            "stopped": { "why": "tcpip", "at": 5, "timeout": "", "keys": ["ab"] } });
        let status: Status = serde_json::from_value(stopped).unwrap();
        assert_eq!(status.stopped.unwrap().why, "tcpip");
    }

    #[test]
    fn a_refusal_after_a_death_says_why() {
        let day = 24 * 60 * 60;
        let now = 100 * day;
        let stopped = |timeout: &str, keys: &[&str]| Stopped {
            why: "restarted".into(),
            at: 0,
            timeout: timeout.into(),
            keys: keys.iter().map(|key| key.to_string()).collect(),
        };
        // Without a death to go by, or a cable ever used, it cannot tell.
        assert_eq!(refused(None, Some("mine"), Some(now), now), NEEDS_KEY);
        assert_eq!(refused(Some(&stopped("", &["mine"])), Some("mine"), None, now), NEEDS_KEY);
        // A key that was not kept lasts only until adbd restarts.
        assert_eq!(refused(Some(&stopped("", &["other"])), Some("mine"), Some(now), now), TEMPORARY);
        // Never forgotten, so revoked.
        assert_eq!(refused(Some(&stopped("0", &["mine"])), Some("mine"), Some(now - 30 * day), now), REVOKED);
        // Forgotten after Android's 7 days, or the phone's own limit.
        assert_eq!(refused(Some(&stopped("", &["mine"])), Some("mine"), Some(now - 8 * day), now), EXPIRED);
        assert_eq!(refused(Some(&stopped("", &["mine"])), Some("mine"), Some(now - 2 * day), now), REVOKED);
        let hour_ms = 60 * 60 * 1000;
        assert_eq!(refused(Some(&stopped(&hour_ms.to_string(), &["mine"])), Some("mine"), Some(now - 2 * 3600), now), EXPIRED);
        // An empty list may only mean the phone could not read it.
        assert_eq!(refused(Some(&stopped("", &[])), Some("mine"), Some(now - day), now), REVOKED);
    }

    #[test]
    fn a_key_is_named_as_the_phone_names_it() {
        // The phone's DebuggingTest pins the same value for the same text.
        assert_eq!(fingerprint(""), "e3b0c44298fc1c14");
        assert_eq!(fingerprint("QAAAABX7vjnD").len(), 16);
    }

    #[test]
    fn every_reason_has_words() {
        for why in ["developer-options", "usb-debugging", "tcpip", "usb", "usb-mode", "restarted", "stopped"] {
            assert_ne!(words(why), words("something new"), "{why}");
        }
        let off = Stopped { why: "usb-debugging".into(), at: 0, timeout: String::new(), keys: vec![] };
        assert!(back(&off).contains("turned it on again"));
    }
}
