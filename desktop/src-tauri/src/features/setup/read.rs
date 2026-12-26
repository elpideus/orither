//! What a phone says of itself in adb's shell, and through the way in that Orither's app has for
//! setup (android-core's CableProvider), which only adb can use.

use std::{
    collections::HashMap,
    fmt,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use tokio::{io::AsyncWriteExt, time::timeout};

use super::{
    grants::{Access, App, Before, Part},
    install,
    steps::Language,
};
use crate::{
    adb,
    usb::{self, Brand},
};

const PROVIDER: &str = "content://dev.orither.cable";
/// How long the phone may take over one command. Most take a moment; the longest is `link`: the phone
/// gives up on that after 45 seconds, and may take 20 to start its app before that.
const ANSWERS_WITHIN: Duration = Duration::from_secs(70);

/// The phone is plugged in, and says nothing more: a worn cable, or a hub that hangs.
#[derive(Debug)]
pub struct Silent;

impl fmt::Display for Silent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the phone stopped answering over the cable")
    }
}

impl std::error::Error for Silent {}

/// What setup needs to know of a phone that lets this computer in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    /// Android's version, as its API level.
    pub sdk: u32,
    pub brand: Option<Brand>,
    /// What its maker sells it as.
    pub name: Option<String>,
    /// The language of its menus, if words are known in it.
    pub language: Option<Language>,
    /// Xiaomi's "Install via USB", where the phone tells of it.
    pub may_install: Option<bool>,
    pub app: App,
    pub version: Option<String>,
    pub access: Option<Access>,
}

impl About {
    pub fn before<'a>(&'a self, linked: bool, skip: &'a [Part]) -> Before<'a> {
        Before { sdk: self.sdk, app: self.app, linked, access: self.access.as_ref(), skip }
    }

    /// Asks the phone. `ours` is this computer's version of the app. Nothing is changed on the phone.
    pub async fn read(serial: &str, ours: &str) -> Result<Self> {
        // The name in the phone's settings, which starts as what it is sold as, is no property.
        let properties = shell(serial, "getprop; echo \"[device_name]: [$(settings get global device_name)]\"").await?;
        let package = shell(serial, "dumpsys package dev.orither").await?;
        let mut about = Self::from(&properties, &package, ours)?;
        if about.version.is_some() {
            about.access = access(serial).await?;
        }
        Ok(about)
    }

    fn from(properties: &str, package: &str, ours: &str) -> Result<Self> {
        let said: HashMap<&str, &str> = properties.lines().filter_map(property).collect();
        let property = |names: &[&str]| names.iter().find_map(|name| said.get(name).copied()).filter(|value| !value.is_empty());
        // Each maker keeps the name it sells a phone under in a place of its own.
        let names = ["ro.product.marketname", "ro.vendor.oplus.market.name", "ro.config.marketing_name", "device_name", "ro.product.model"];
        let sold_as = names.iter().filter_map(|name| property(&[name])).find(|name| usb::is_a_name(name));
        let brand = [property(&["ro.product.brand"]), property(&["ro.product.manufacturer"])].into_iter().flatten().find_map(Brand::named);
        let version = package.lines().find_map(|line| line.trim().strip_prefix("versionName=")).map(str::to_owned);
        Ok(Self {
            sdk: property(&["ro.build.version.sdk"]).and_then(|sdk| sdk.parse().ok()).context("the phone does not say which Android it has")?,
            brand,
            name: sold_as.map(str::to_owned),
            language: property(&["persist.sys.locale", "ro.product.locale"]).and_then(Language::of),
            may_install: match property(&["persist.security.adbinstall"]) {
                Some("1") => Some(true),
                Some("0") => Some(false),
                _ => None,
            },
            app: app(version.as_deref(), package, ours),
            version,
            access: None,
        })
    }
}

/// Which app is on the phone, from what Android knows of the package. Both editions have the same
/// version, so it is the notification listener that tells them apart: only the smaller app lacks it.
fn app(version: Option<&str>, package: &str, ours: &str) -> App {
    match version {
        None => App::Missing,
        Some(_) if !package.contains("WhatsAppListener") => App::Basic,
        // One without setup's way in is from before it, whatever it calls itself.
        Some(version) if install::outdated(Some(version), ours) || !package.contains("dev.orither.cable") => App::Older,
        Some(_) => App::Ready,
    }
}

/// A line of `getprop`: `[ro.product.brand]: [POCO]`.
fn property(line: &str) -> Option<(&str, &str)> {
    line.trim().strip_prefix('[')?.strip_suffix(']')?.split_once("]: [")
}

/// What `command` prints in the phone's shell. Most of Android's commands say what went wrong
/// where they say everything else, so this is for reading, not for finding out whether it worked.
pub async fn shell(serial: &str, command: &str) -> Result<String> {
    let done = timeout(ANSWERS_WITHIN, adb::run(&["-s", serial, "shell", command])).await.map_err(|_| Silent)??;
    // adb itself failed, rather than the command: the phone is not there.
    let failed = String::from_utf8_lossy(&done.stderr);
    ensure!(!failed.starts_with("error:") && !failed.starts_with("adb: "), "{}", failed.trim());
    Ok(format!("{}{failed}", String::from_utf8_lossy(&done.stdout)))
}

/// Whether the person has unlocked the phone since it started. Before that no app of theirs runs.
pub async fn opened(serial: &str) -> Result<bool> {
    // Set by Android's storage service once the person's files can be read (vold, "ce_available").
    Ok(shell(serial, "getprop sys.user.0.ce_available").await?.trim() != "false")
}

/// Whether the phone is locked now, with a PIN or the like.
pub async fn locked(serial: &str) -> Result<bool> {
    Ok(shell(serial, "dumpsys trust").await?.lines().find_map(|line| line.split_once("deviceLocked=")).is_some_and(|(_, rest)| rest.starts_with('1')))
}

/// What it takes before the cable can go, if only the cable joins the phone and this computer now. While
/// it is in, the link has no other way to show for itself, so each side is asked for a network.
pub async fn offline(serial: &str) -> Result<Option<&'static str>> {
    let said = shell(serial, "dumpsys connectivity | grep 'Active default network'").await?;
    Ok(match (has_network(&said), this_has_network()) {
        (true, true) => None,
        (false, true) => Some("Turn on Wi\u{2011}Fi or mobile data on the phone, then you can unplug it."),
        (true, false) => Some("Connect this computer to a network, then you can unplug the phone."),
        (false, false) => Some("Connect the phone and this computer to a network, then you can unplug the phone."),
    })
}

/// `Active default network: 100`, or `none`. Nothing is promised of a phone that says neither.
fn has_network(said: &str) -> bool {
    let network = said.lines().find_map(|line| line.trim().strip_prefix("Active default network: "));
    network.is_some_and(|network| network.starts_with(|c: char| c.is_ascii_digit()))
}

/// Whether this computer knows a way out of itself. Nothing is sent: the addresses are set aside for
/// examples (RFC 5737 and RFC 3849), and the system only looks up how it would get there.
fn this_has_network() -> bool {
    let ways = [
        (SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)), SocketAddr::from(([192, 0, 2, 1], 9))),
        (SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)), SocketAddr::from(([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1], 9))),
    ];
    ways.into_iter().any(|(from, to)| UdpSocket::bind(from).and_then(|socket| socket.connect(to)).is_ok())
}

/// The app whose window the phone shows in front, by its package.
pub async fn in_front(serial: &str) -> Result<Option<String>> {
    Ok(front(&shell(serial, "dumpsys window displays").await?).map(str::to_owned))
}

/// `mCurrentFocus=Window{1a2b3c u0 com.android.vending/com.google.android.finsky…}`.
fn front(windows: &str) -> Option<&str> {
    let (_, focus) = windows.lines().find_map(|line| line.trim().split_once("mCurrentFocus=Window{"))?;
    focus.split_whitespace().find_map(|word| word.split_once('/')).map(|(package, _)| package)
}

/// The app's answer to setup.
#[derive(Debug, PartialEq)]
pub enum Reply {
    Answer(String),
    Error(String),
    /// Nobody answered: the app is older than setup's way in, or its phone was not unlocked since it started.
    Nobody,
}

/// Calls the app. The command is typed into the phone's shell, since what stands on adb's own
/// command line, the key that links the phone among it, can be read by everybody on this computer.
pub async fn call(serial: &str, method: &str, argument: Option<&str>) -> Result<Reply> {
    let argument = argument.map(|argument| format!(" --arg '{}'", argument.replace('\'', ""))).unwrap_or_default();
    let line = format!("content call --uri {PROVIDER} --method {method}{argument} 2>&1\n");
    let mut adb = adb::command().args(["-s", serial, "shell"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let mut typing = adb.stdin.take().context("no way to type into the phone's shell")?;
    typing.write_all(line.as_bytes()).await?;
    drop(typing);
    let done = timeout(ANSWERS_WITHIN, adb.wait_with_output()).await.map_err(|_| Silent)??;
    let failed = String::from_utf8_lossy(&done.stderr);
    ensure!(!failed.starts_with("error:") && !failed.starts_with("adb: "), "{}", failed.trim());
    Ok(reply(&String::from_utf8_lossy(&done.stdout)))
}

/// `Result: Bundle[{answer=…}]` or `{error=…}`, as `content` prints what the app returned.
fn reply(said: &str) -> Reply {
    let bundle = said.split_once("Bundle[{").and_then(|(_, rest)| rest.rsplit_once("}]")).map(|(bundle, _)| bundle);
    match bundle.and_then(|bundle| bundle.split_once('=')) {
        Some(("answer", answer)) => Reply::Answer(answer.to_owned()),
        Some(("error", error)) => Reply::Error(error.to_owned()),
        _ => Reply::Nobody,
    }
}

/// What works on the phone and what it was granted, as its app says.
pub async fn access(serial: &str) -> Result<Option<Access>> {
    Ok(match call(serial, "access", None).await? {
        Reply::Answer(answer) => serde_json::from_str(&answer).inspect_err(|err| tracing::warn!("what the phone says of its access: {err}")).ok(),
        Reply::Error(error) => {
            tracing::warn!("the phone did not say what works: {error}");
            None
        }
        Reply::Nobody => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const POCO: &str = "[ro.build.version.sdk]: [36]\r\n[ro.product.brand]: [POCO]\n[ro.product.manufacturer]: [Xiaomi]\n[ro.product.marketname]: [POCO F7]\n[persist.sys.locale]: [it-IT]\n[persist.security.adbinstall]: [0]\n[odd line\n";
    const FULL: &str = "    versionName=0.6.6\n  dev.orither/.feature.whatsapp.WhatsAppListener filter 1a\n  dev.orither/.feature.control.ControlService filter 2b\n  [dev.orither.cable]:\n";

    #[test]
    fn a_phone_is_only_called_online_when_it_says_so() {
        assert!(!has_network("Active default network: none\n"));
        // Seen on Android 16.
        assert!(has_network("Active default network: 100\n"));
        assert!(!has_network(""));
    }

    #[test]
    fn a_phone_says_what_it_is() {
        let about = About::from(POCO, "Unable to find package: dev.orither\n", "0.6.6").unwrap();
        assert_eq!((about.sdk, about.brand, about.name.as_deref()), (36, Some(Brand::Xiaomi), Some("POCO F7")));
        assert_eq!((about.language, about.may_install, about.app), (Some(Language::It), Some(false), App::Missing));
        assert!(About::from("", "", "0.6.6").is_err());
    }

    #[test]
    fn the_app_on_it_is_told_apart() {
        let app = |package: &str, ours| About::from(POCO, package, ours).unwrap().app;
        assert_eq!(app(FULL, "0.6.6"), App::Ready);
        assert_eq!(app(FULL, "0.7.0"), App::Older);
        // From before there were two editions.
        assert_eq!(app("versionName=0.6.5\n dev.orither/.feature.whatsapp.WhatsAppListener", "0.6.6"), App::Older);
        // Also when it is older: replacing it with the full one is what the person must know.
        assert_eq!(app("versionName=0.6.6\n", "0.6.6"), App::Basic);
        assert_eq!(app("versionName=0.6.6\n", "0.7.0"), App::Basic);
    }

    #[test]
    fn the_window_in_front_is_named_by_its_app() {
        let windows = "  Display: mDisplayId=0 (organized)\n  mCurrentFocus=Window{5c0f1d2 u0 com.android.vending/com.google.android.finsky.protect.Dialog}\n";
        assert_eq!(front(windows), Some("com.android.vending"));
        assert_eq!(front("  mCurrentFocus=null\n"), None);
        assert_eq!(front("  mCurrentFocus=Window{5c0f1d2 u0 NotificationShade}\n"), None);
    }

    #[test]
    fn the_apps_answers_are_read_whole() {
        let access = r#"{"items":[{"id":"touch","state":"off","by":null,"missing":["accessibility"],"limits":[]}],"engine":false,"granted":["battery"]}"#;
        let Reply::Answer(answer) = reply(&format!("Result: Bundle[{{answer={access}}}]\n")) else { panic!() };
        assert_eq!(answer, access);
        assert!(serde_json::from_str::<Access>(&answer).unwrap().has("battery"));
        assert_eq!(reply("Result: Bundle[{error=locked}]\n"), Reply::Error("locked".into()));
        assert_eq!(reply("Error while accessing provider:dev.orither.cable\njava.lang.IllegalStateException"), Reply::Nobody);
        assert_eq!(reply("Result: null\n"), Reply::Nobody);
    }
}
