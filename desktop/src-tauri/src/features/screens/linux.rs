//! The desktop's ScreenCast portal shares the monitors, and asks the person itself.

use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use orither_link::PeerId;
use orither_monitor::{
    portal::{Failure, Portal},
    screens::{Options, Screens},
};
use serde_json::Value;

use crate::{
    features::{Phone, is_kde_on_x11},
    preferences,
};

/// The app id the portal knows Orither by, as for the monitor.
const APP_ID: &str = "dev.orither.desktop";
/// Skips the desktop's dialog after the first time.
const TOKEN: &str = "screens-restore-token";
/// How long the desktop's dialog may wait for the person.
const ANSWER_WITHIN: Duration = Duration::from_secs(120);
const NO_PORTAL: &str = "This computer's desktop cannot share its screens. It needs a desktop portal with screen sharing, as KDE Plasma and GNOME have.";
const KDE_ON_X11: &str = "On X11, KDE does not share this computer's screens. Choose the Wayland session when you log in to it.";
const UNANSWERED: &str = "Nobody answered on your computer. Try again, and allow it there.";
const FAILED: &str = "Your computer could not start sharing its screens.";
const REFUSED: &str = "Your computer did not allow sharing its screens. Try again, and allow it there.";

pub struct Platform {
    phone: Phone,
}

impl Platform {
    pub fn new(phone: Phone) -> Self {
        Self { phone }
    }

    /// Why this computer cannot share its screens, when it cannot.
    pub async fn blocked(&self) -> Option<&'static str> {
        if is_kde_on_x11() {
            return Some(KDE_ON_X11);
        }
        let supported = tokio::task::spawn_blocking(|| Portal::connect(None).map(|portal| portal.offer().screens()))
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false);
        (!supported).then_some(NO_PORTAL)
    }

    pub async fn open(&self, peer: &PeerId) -> Result<Screens> {
        if is_kde_on_x11() {
            bail!(KDE_ON_X11);
        }
        // The desktop does not say whether its dialog shows, only what came of it, so this is all the
        // time that it can. Where it remembers the answer it takes a moment, before there is a picture.
        let _ignoring = self.phone.ignore(*peer);
        let restore_token = preferences::read::<String>(&self.phone.app, TOKEN);
        let options = Options { app_id: Some(APP_ID.into()), restore_token, answer_within: ANSWER_WITHIN };
        let screens = tokio::task::spawn_blocking(move || Screens::open(options)).await?.map_err(explain)?;
        // A token is good for one start, so each start leaves the next one.
        if let Some(token) = &screens.restore_token {
            preferences::write(&self.phone.app, TOKEN, token);
        }
        Ok(screens)
    }

    /// The desktop shows by itself that its screens are shared.
    pub fn shared_with(&self, _phones: &[PeerId]) {}

    pub fn no_longer_asks(&self, _peer: &PeerId) {}

    pub fn command(&self, _method: &str, _body: &Value) -> Option<Result<Value>> {
        None
    }
}

/// Words for the person, where the portal's would mean nothing to them.
fn explain(err: anyhow::Error) -> anyhow::Error {
    match err.downcast_ref::<Failure>() {
        Some(Failure::Refused) => anyhow!(REFUSED),
        Some(Failure::Unanswered) => anyhow!(UNANSWERED),
        Some(Failure::Unsupported | Failure::NoScreens) => anyhow!(NO_PORTAL),
        None => {
            tracing::warn!("sharing the screens: {err:#}");
            anyhow!(FAILED)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_of_what_the_portal_says_reaches_the_phone() {
        assert_eq!(explain(anyhow!("CreateSession answered 2")).to_string(), FAILED);
        assert_eq!(explain(anyhow!(Failure::Unanswered).context("Start within 120s")).to_string(), UNANSWERED);
        assert_eq!(explain(Failure::Refused.into()).to_string(), REFUSED);
    }
}
