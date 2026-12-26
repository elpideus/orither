//! The Android app, from this computer onto a phone: which file, how adb installs it, and what a
//! phone that says no means by it.

use std::{path::{Path, PathBuf}, time::Duration};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};
use tokio::time::timeout;

use super::steps::{self, Step};
use crate::{adb, usb::Brand};

const RELEASES: &str = "https://github.com/elpideus/orither/releases/download";
/// An APK to install instead of the release's, for builds that have no release yet.
const APK_OVERRIDE: &str = "ORITHER_PHONE_APK";
pub const INSTALL_WITHIN: Duration = Duration::from_secs(300);

/// The two editions of the app (docs/architecture.md): the one a browser may download has neither
/// notification access nor the accessibility service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Full,
    Basic,
}

impl Edition {
    /// The edition that a phone names in `system/about`. Apps from before the two had everything.
    pub fn of(named: Option<&str>) -> Self {
        if named == Some("basic") { Self::Basic } else { Self::Full }
    }

    fn file(self) -> &'static str {
        match self {
            Self::Full => "Orither-android-arm64.apk",
            Self::Basic => "Orither-android-arm64-basic.apk",
        }
    }
}

/// The Android app of this computer's version, downloaded once and checked against the release's checksums.
pub async fn apk(app: &AppHandle, edition: Edition) -> Result<PathBuf> {
    if let Some(path) = std::env::var_os(APK_OVERRIDE).filter(|path| !path.is_empty()) {
        return Ok(path.into());
    }
    let version = app.package_info().version.to_string();
    let folder = app.path().app_cache_dir()?.join("phone-app");
    let path = folder.join(format!("{version}-{}", edition.file()));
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
    let wanted = checksum(&sums, edition).context("The release lists no Android app.")?;
    let bytes = client.get(format!("{base}/{}", edition.file())).send().await.and_then(|reply| reply.error_for_status()).context("Could not download the Android app")?.bytes().await?;
    if hex(&Sha256::digest(&bytes)) != wanted.to_lowercase() {
        bail!("The downloaded Android app did not match the release's checksum, so it was not installed.");
    }
    tokio::fs::create_dir_all(&folder).await?;
    let partial = path.with_extension("part");
    tokio::fs::write(&partial, &bytes).await?;
    tokio::fs::rename(&partial, &path).await?;
    Ok(path)
}

fn checksum(sums: &str, edition: Edition) -> Option<&str> {
    sums.lines().find_map(|line| {
        let (sum, file) = line.split_once(char::is_whitespace)?;
        (file.trim_start().trim_start_matches('*') == edition.file()).then_some(sum)
    })
}

/// What adb said about installing `apk` on `serial`. Permissions are granted after it, each on its
/// own: a phone that lets a computer grant none of them refuses the whole install over `-g`.
pub async fn adb_install(serial: &str, apk: &Path, within: Duration) -> Result<String> {
    let apk = apk.to_string_lossy();
    let output = timeout(within, adb::run(&["-s", serial, "install", "-r", &apk])).await.context("The phone did not finish installing Orither.")??;
    Ok(format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)))
}

/// Whether the phone needs this computer's version of the app: it has none, or an older one.
pub fn outdated(installed: Option<&str>, ours: &str) -> bool {
    let Some(installed) = installed else { return true };
    match (semver::Version::parse(installed), semver::Version::parse(ours)) {
        (Ok(theirs), Ok(ours)) => theirs < ours,
        _ => false,
    }
}

/// Why setup stopped, and the one thing that gets it going again.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Stop {
    pub reason: &'static str,
    pub title: String,
    pub detail: String,
    /// The way to the switch that is truly needed, where there is one.
    pub steps: Vec<Step>,
    /// The button's words.
    pub again: Option<&'static str>,
}

impl Stop {
    pub fn new(reason: &'static str, title: &str, detail: impl Into<String>) -> Self {
        Self { reason, title: title.into(), detail: detail.into(), steps: Vec::new(), again: Some("Try again") }
    }
}

/// What a phone's refusal to install means, by the code in it (Android's PackageManager), and by
/// Xiaomi's own switch `may_install` where the phone tells of it.
pub fn refused(said: &str, brand: Brand, may_install: Option<bool>) -> Stop {
    match code(said) {
        "INSTALL_FAILED_USER_RESTRICTED" if brand == Brand::Xiaomi && may_install != Some(true) => Stop {
            steps: steps::install_via_usb(),
            again: Some("I turned it on"),
            ..Stop::new(
                "install-via-usb",
                "The phone did not let Orither install",
                "Xiaomi phones have one more switch for that. If it is on already, the phone asked and got no answer in time: then just try again and tap Install.",
            )
        },
        "INSTALL_FAILED_USER_RESTRICTED" => {
            Stop::new("declined", "The phone did not get a yes", "It asked whether to install Orither, and the answer was no or came too late. Try again, and tap Install on the phone.")
        }
        "INSTALL_FAILED_VERIFICATION_FAILURE" => Stop::new(
            "play-protect",
            "Play Protect stopped the install",
            "It does not know Orither yet. Try again, and let it scan the app when the phone offers to.",
        ),
        "INSTALL_FAILED_UPDATE_INCOMPATIBLE" => Stop::new("other-build", "Another Orither is on the phone", "It came from somewhere else, so this one cannot take its place. Uninstall it on the phone, then try again."),
        "INSTALL_FAILED_OLDER_SDK" => too_old(),
        "INSTALL_FAILED_NO_MATCHING_ABIS" => Stop { again: None, ..Stop::new("processor", "Orither does not run on this phone", "It needs a phone with a 64-bit ARM processor.") },
        "INSTALL_FAILED_VERSION_DOWNGRADE" => Stop::new("other-build", "The phone has a newer Orither", "Update Orither on this computer first, then try again."),
        "INSTALL_FAILED_INSUFFICIENT_STORAGE" => Stop::new("storage", "The phone is full", "Free some space on it, then try again."),
        _ => Stop::new("failed", "Orither did not install", gist(said)),
    }
}

/// Orither does not run on this Android.
pub fn too_old() -> Stop {
    Stop { again: None, ..Stop::new("old-android", "This phone’s Android is too old", "Orither needs Android 10 or newer.") }
}

/// The same in one sentence, for an update.
pub fn refusal(said: &str) -> String {
    let stop = refused(said, Brand::Other, None);
    format!("{}. {}", stop.title, stop.detail)
}

/// Android's word for what went wrong.
fn code(said: &str) -> &str {
    said.split(|c: char| !(c.is_ascii_uppercase() || c == '_')).find(|word| word.starts_with("INSTALL_FAILED")).unwrap_or("")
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
    fn installs_when_missing_or_older() {
        assert!(outdated(None, "0.2.0"));
        assert!(outdated(Some("0.1.1"), "0.2.0"));
        assert!(!outdated(Some("0.2.0"), "0.2.0"));
        assert!(!outdated(Some("0.3.0"), "0.2.0"));
        assert!(outdated(Some("0.2.0-beta.1"), "0.2.0"));
    }

    #[test]
    fn a_phone_keeps_its_edition_in_an_update() {
        assert_eq!(Edition::of(Some("basic")), Edition::Basic);
        assert_eq!(Edition::of(Some("full")), Edition::Full);
        assert_eq!(Edition::of(None), Edition::Full);
        let sums = "aa11  Orither-android-arm64-basic.apk\nbb22 *Orither-android-arm64.apk\ncc33  Orither-linux.AppImage\n";
        assert_eq!(checksum(sums, Edition::Full), Some("bb22"));
        assert_eq!(checksum(sums, Edition::Basic), Some("aa11"));
        assert_eq!(checksum("cc33  Orither-linux.AppImage", Edition::Full), None);
    }

    /// https://github.com/Genymobile/gnirehtet/issues/514, a Redmi 9 Power with Android 12.
    const RESTRICTED: &str = "Performing Streamed Install\nadb: failed to install x.apk: Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]";

    #[test]
    fn a_xiaomi_is_asked_only_for_the_switch_it_lacks() {
        let off = refused(RESTRICTED, Brand::Xiaomi, Some(false));
        assert_eq!((off.reason, off.steps.len(), off.again), ("install-via-usb", 1, Some("I turned it on")));
        // With the switch on, or on another maker's phone, somebody said no.
        assert_eq!(refused(RESTRICTED, Brand::Xiaomi, Some(true)).reason, "declined");
        assert_eq!(refused(RESTRICTED, Brand::Oppo, None).reason, "declined");
        // A phone that does not tell is told of both.
        let unsure = refused(RESTRICTED, Brand::Xiaomi, None);
        assert!(unsure.reason == "install-via-usb" && unsure.detail.contains("got no answer"));
    }

    #[test]
    fn explains_install_failures() {
        let reason = |said: &str| refused(said, Brand::Google, None).reason;
        assert_eq!(reason("adb: failed to install x.apk: Failure [INSTALL_FAILED_VERIFICATION_FAILURE: Install not allowed]"), "play-protect");
        assert_eq!(reason("Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: Existing package signatures do not match]"), "other-build");
        let odd = refused("Performing Streamed Install\nadb: failed to install x.apk: Exception: something broke\n\tat a.b(C.java:1)", Brand::Google, None);
        assert_eq!((odd.reason, odd.detail.as_str()), ("failed", "adb: failed to install x.apk: Exception: something broke"));
        // Every stop but one that nothing on this phone can change has a button.
        assert!(odd.again.is_some());
        assert!(!refused("INSTALL_FAILED_VERIFICATION_FAILURE", Brand::Google, None).detail.to_lowercase().contains("turn off"));
    }
}
