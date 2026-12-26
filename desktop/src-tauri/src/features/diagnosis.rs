//! What "Check the connection" finds. The link knows the reason (`orither-link`, `Reason`), and
//! this gives it words.
//!
//! - `link/diagnose {peer?}` answers `{"reason", "ok", "title", "advice"}` within 3 seconds, about
//!   the phone in use unless it is told another. `ok` is whether the two are connected, and
//!   `advice` can be null.

use std::sync::Arc;

use anyhow::{Context, Result};
use async_trait::async_trait;
use orither_link::{Diagnosis as Found, Reason, Side};
use serde_json::{Value, json};

use super::{Feature, Phone, setup};

pub struct Diagnosis(Phone);

impl Diagnosis {
    pub fn new(phone: Phone) -> Arc<dyn Feature> {
        Arc::new(Self(phone))
    }

    async fn diagnose(&self, body: &Value) -> Result<Value> {
        let peer = match body["peer"].as_str() {
            Some(peer) => peer.parse().context("invalid device id")?,
            None => self.0.selected().context("no phone is linked")?,
        };
        // Asked over the cable, which knows better than what the network can tell.
        let (found, gone) = tokio::join!(self.0.node.diagnose(&peer), setup::is_gone(&self.0, &peer));
        Ok(if gone { without_orither() } else { answer(found) })
    }
}

#[async_trait]
impl Feature for Diagnosis {
    fn id(&self) -> &'static str {
        "link"
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        match method {
            "diagnose" => Some(self.diagnose(body).await),
            _ => None,
        }
    }
}

fn answer(found: Found) -> Value {
    let (title, advice) = words(found);
    json!({ "reason": found.reason, "ok": found.ok, "title": title, "advice": advice })
}

/// The phone is on the cable, and the person removed Orither from it. It is theirs to put back.
fn without_orither() -> Value {
    json!({
        "reason": "removed",
        "ok": false,
        "title": "Orither is not on this phone any more.",
        "advice": "Set the phone up again to put it back. What you chose for this phone here stays.",
    })
}

fn words(found: Found) -> (&'static str, Option<&'static str>) {
    match found.reason {
        Reason::Fine => ("Nothing is in the way", None),
        Reason::KeptApart => (
            "This network keeps the two devices apart.",
            Some("Orither goes over the internet instead, which is slower. The router or a firewall does that, and most guest Wi-Fis do."),
        ),
        Reason::Indirect => ("The connection takes a longer way.", Some("The network lets no direct one through. It works, only slower.")),
        Reason::NoNetwork => ("This computer is on no network.", Some("Connect it to a network, or plug the phone in with a USB cable.")),
        Reason::NoInternet => (
            "This network has no internet.",
            Some("The phone still connects if it is on the same Wi-Fi, or plugged in with a USB cable."),
        ),
        Reason::NoServers => (
            "Orither’s servers do not answer.",
            Some("This network may block them. The phone still connects if it is on the same Wi-Fi, or plugged in with a USB cable."),
        ),
        Reason::Versions => (
            "The two versions of Orither cannot talk to each other.",
            Some(match found.older {
                Some(Side::This) => "Update Orither on this computer.",
                Some(Side::Other) => "Update Orither on the phone.",
                None => "Update Orither on both devices.",
            }),
        ),
        Reason::NoAnswer => (
            "The phone does not answer.",
            Some("It may be off, asleep or offline. Unlock it, and see that it has Wi-Fi or mobile data. If you removed Orither from it, plug it in with a USB cable and set it up again."),
        ),
        Reason::NotKnown => (
            "Orither cannot tell what is in the way.",
            Some("Unlock the phone, and check the network on both devices, or plug the phone in with a USB cable."),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_made_up_computer_of_the_ui_says_the_same() {
        let reasons = [
            Reason::Fine,
            Reason::KeptApart,
            Reason::Indirect,
            Reason::NoNetwork,
            Reason::NoInternet,
            Reason::NoServers,
            Reason::Versions,
            Reason::NoAnswer,
            Reason::NotKnown,
        ];
        let made_up: Value = serde_json::from_str(include_str!("../../../src/dev/diagnoses.json")).unwrap();
        let all = reasons.map(|reason| answer(reason.into())).into_iter().chain([without_orither()]);
        assert_eq!(made_up, all.collect::<Value>());
    }

    #[test]
    fn the_older_side_is_the_one_to_update() {
        for (side, device) in [(Side::This, "this computer"), (Side::Other, "the phone")] {
            let found = Found { older: Some(side), ..Reason::Versions.into() };
            assert_eq!(answer(found)["advice"], format!("Update Orither on {device}."));
        }
    }
}
