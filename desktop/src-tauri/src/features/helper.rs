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
    sync::{Arc, Mutex as Shared},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Result, bail};
use orither_link::{PeerId, Session};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tauri::async_runtime::{self, JoinHandle};
use tokio::{
    net::TcpListener,
    sync::{
        Mutex,
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    },
    time::{Instant, sleep, timeout},
};

use super::{Feature, Phone};
use crate::preferences;

const STARTS_IN: Duration = Duration::from_secs(2);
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
/// A phone that says when its helper dies is asked anyway now and then, in case it could not.
const ASK_ANYWAY: Duration = Duration::from_secs(5 * 60);
/// An older phone says nothing, so it is asked more often.
const ASK_OLD_PHONE: Duration = Duration::from_secs(30);
/// When this computer last reached each phone over USB, which is what keeps Android from
/// forgetting its key: connections over Wi-Fi do not count.
const CONTACT: &str = "helper-contact";
/// The last of each phone's helper deaths that the person heard about, by its time.
const EXPLAINED: &str = "helper-explained";
/// Android's own limit, when the phone keeps it: a key lapses 7 days after its last USB use.
const DEFAULT_KEY_TIMEOUT_MS: u64 = 7 * 24 * 60 * 60 * 1000;

const NEEDS_USB: &str =
    "Connect your phone to this computer with a USB cable once, so that Orither can start its helper on it.";
const NEEDS_TRUST: &str = "Allow USB debugging on your phone, with Always allow from this computer ticked.";
const NEEDS_WIFI: &str = "Connect your phone to Wi-Fi, so that Orither can start its helper without a cable.";
const NEEDS_KEY: &str = "Your phone no longer knows this computer. Plug it into this computer once and allow USB debugging, with Always allow ticked.";
const REVOKED: &str = "Your phone no longer knows this computer: its USB debugging authorizations were revoked. Plug it into this computer once and allow USB debugging, with Always allow ticked.";
const EXPIRED: &str = "Your phone forgot this computer, as Android does 7 days after the cable was last used. Plug it into this computer once and allow USB debugging.";
const TEMPORARY: &str = "Your phone allowed this computer only until USB debugging restarted, as Always allow was not ticked. Plug it into this computer once and allow USB debugging, with Always allow from this computer ticked.";
const UNREACHABLE: &str = "Your phone's wireless debugging did not answer.";
const NOT_ALLOWED: &str = "Wireless debugging was not allowed on your phone's network.";
const UNFAMILIAR: &str = "Your phone is on a network it has not used for this before.";
const DEVELOPER_OFF: &str =
    "Developer options are off on your phone. Turn them on again, with USB debugging, so that Orither can start its helper.";
const DID_NOT_START: &str = "The helper did not start on your phone.";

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
    /// Whether the phone says when its helper dies. Older phones do not.
    #[serde(default)]
    watches: bool,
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
    start(phone, session, &status).await
}

/// Starts the helper as `status` found it, under [`STARTING`].
async fn start(phone: &Phone, session: &Session, status: &Status) -> Result<()> {
    if status.running {
        return Ok(());
    }
    let found = usb(&status.model, &status.launch).await;
    match found {
        Ok(Usb::Ready(serial)) => {
            shell(&serial, &status.launch).await?;
            touched(phone, &session.peer());
        }
        _ if status.recovers => {
            let woke = async {
                let port = open(session).await?;
                phone.tell_ui("helper", "waking", json!({}));
                through_link(session, port, Some(&status.launch)).await
            }
            .await;
            phone.tell_ui("helper", "woke", json!({}));
            if let Err(err) = woke {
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
    sleep(STARTS_IN).await;
    if !self::status(session).await?.running {
        bail!(Later(DID_NOT_START));
    }
    Ok(())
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
        // A launch command without a path is not one this computer knows: only trust a lone phone.
        let installed = if apk_of(launch).is_some() { installed_on(serial, launch).await? } else { candidates.len() == 1 };
        if installed {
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

/// Has the phone open its wireless debugging, and returns the port it is on.
async fn open(session: &Session) -> Result<u16> {
    let opened = session.call("helper", "open", json!({ "quiet": false })).await?;
    match serde_json::from_value(opened)? {
        Opened::Ready { port } => Ok(port),
        Opened::Permission => bail!(NEEDS_USB),
        Opened::Wifi => bail!(Later(NEEDS_WIFI)),
        Opened::Unreachable => bail!(Later(UNREACHABLE)),
        Opened::Denied => bail!(NOT_ALLOWED),
        Opened::Unfamiliar => bail!(UNFAMILIAR),
        Opened::Developer => bail!(DEVELOPER_OFF),
    }
}

/// Reaches the phone's adbd at the `port` it opened, carried by the link, and runs
/// `command` there. The phone then closes its wireless debugging again.
async fn through_link(session: &Session, port: u16, command: Option<&str>) -> Result<()> {
    reach(session, port, |serial| async move {
        match command {
            Some(command) => shell(&serial, command).await,
            None => Ok(()),
        }
    })
    .await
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
    let port = open(session).await?;
    reach(session, port, act).await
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
        format!("{words} Orither turned it on again, as its helper needs it.")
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
    let mut watches = false;
    // The newest death the phone told of, which explains a refusal, and the last one explained.
    let mut stopped: Option<Stopped> = None;
    let mut told: Option<String> = None;
    while session.is_alive() {
        let wait = match next {
            Next::Running => if watches { ASK_ANYWAY } else { ASK_OLD_PHONE },
            Next::Retry(wait) => wait,
            Next::Person => LOOK_FOR_USB,
        };
        let kicked = match timeout(wait, heard.recv()).await {
            Ok(Some(Heard::Lost(lost))) => {
                stopped = Some(lost);
                true
            }
            Ok(Some(Heard::Retry)) => true,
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
            let result = start(&phone, &session, &status).await;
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
        watches = status.watches;
        if let Some(latest) = status.stopped.clone()
            && stopped.as_ref().is_none_or(|known| known.at <= latest.at)
        {
            stopped = Some(latest);
        }
        match result {
            Ok(()) => {
                failures = 0;
                told = None;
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
                    phone.tell_ui("helper", "failed", json!({ "error": error }));
                }
                told = Some(error);
                next = Next::Person;
            }
        }
    }
}

/// Checks the way back without a cable while the user is at the phone, so that
/// Android asks about the network now rather than after a restart.
async fn rehearse(phone: Phone) {
    let Ok(session) = phone.session() else { return };
    let _alone = STARTING.lock().await;
    phone.tell_ui("helper", "rehearsing", json!({}));
    let reached = async { through_link(&session, open(&session).await?, None).await }.await;
    match reached {
        Ok(()) => phone.tell_ui("helper", "rehearsed", json!({})),
        // The helper may well run now: this is only about the way back after a restart.
        Err(err) => phone.tell_ui("helper", "unrehearsed", json!({ "error": format!("{err:#}") })),
    }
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

    /// `rehearse` asks the phone about its network again, as when Android's question went unseen.
    async fn command(&self, method: &str, _body: &Value) -> Option<Result<Value>> {
        (method == "rehearse").then(|| {
            async_runtime::spawn(rehearse(self.phone.clone()));
            Ok(Value::Null)
        })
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

    fn disconnected(&self, peer: &PeerId) {
        if let Some(gone) = self.supervisors.lock().unwrap().remove(peer) {
            gone.task.abort();
        }
    }

    fn notice(&self, peer: &PeerId, method: &str, body: &Value) -> bool {
        match method {
            "ready" => {
                async_runtime::spawn(rehearse(self.phone.clone()));
            }
            "lost" => {
                let Ok(stopped) = serde_json::from_value::<Stopped>(body.clone()) else { return true };
                tracing::info!("the phone's helper stopped: {}", stopped.why);
                self.phone.tell_ui("helper", "lost", json!({ "why": guessed(&stopped.why) }));
                self.tell(peer, Heard::Lost(stopped));
            }
            "retry" => self.tell(peer, Heard::Retry),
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
    fn an_older_phone_still_reads_as_a_status() {
        let old = json!({ "running": true, "launch": "x", "model": "POCO F7", "recovers": true });
        let status: Status = serde_json::from_value(old).unwrap();
        assert!(!status.watches && status.stopped.is_none());
        let new = json!({ "running": false, "launch": "x", "model": "m", "recovers": true, "watches": true,
            "stopped": { "why": "tcpip", "at": 5, "timeout": "", "keys": ["ab"] } });
        let status: Status = serde_json::from_value(new).unwrap();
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
