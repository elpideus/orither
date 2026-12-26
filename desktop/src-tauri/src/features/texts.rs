//! Answering a text. The phone's SMS app sends it, and what is sent cannot be taken back, so the UI
//! hears exactly what came of it: sent, refused in the phone's own words, or not known, where the
//! link went before the phone's answer came. Everything else about texts goes straight to the phone.

use std::sync::Arc;

use anyhow::{Context, Result};
use async_trait::async_trait;
use orither_link::{PeerId, RemoteError};
use serde::Serialize;
use serde_json::{Value, json};

use super::{Feature, Phone};

const ID: &str = "sms";

pub struct Texts {
    phone: Phone,
}

impl Texts {
    pub fn new(phone: Phone) -> Arc<Self> {
        Arc::new(Self { phone })
    }

    /// Sends `thread` and `address` on just as the phone gave them, by which it knows whose the conversation is.
    async fn answer(&self, body: &Value) -> Result<Outcome> {
        let peer: PeerId = body["peer"].as_str().and_then(|id| id.parse().ok()).context("no phone to answer on")?;
        let Ok(session) = self.phone.session_of(&peer) else {
            return Ok(Outcome::Refused { why: "Your phone is not connected.".into() });
        };
        let answer = json!({ "thread": body["thread"], "address": body["address"], "text": body["text"] });
        Ok(Outcome::of(session.call(ID, "reply", answer).await))
    }
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase", tag = "is")]
enum Outcome {
    Sent,
    /// The phone said why, so nothing went out.
    Refused { why: String },
    /// The phone may have sent it all the same.
    Unknown,
}

impl Outcome {
    fn of(said: Result<Value>) -> Self {
        match said {
            Ok(_) => Self::Sent,
            Err(err) => match err.downcast::<RemoteError>() {
                Ok(refused) => Self::Refused { why: refused.to_string() },
                Err(_) => Self::Unknown,
            },
        }
    }
}

#[async_trait]
impl Feature for Texts {
    fn id(&self) -> &'static str {
        ID
    }

    async fn command(&self, method: &str, body: &Value) -> Option<Result<Value>> {
        match method {
            "reply" => Some(self.answer(body).await.and_then(|outcome| Ok(serde_json::to_value(outcome)?))),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use super::*;

    #[test]
    fn only_the_phones_own_no_says_that_nothing_went_out() {
        assert_eq!(Outcome::of(Ok(json!(true))), Outcome::Sent);
        let refused = Outcome::of(Err(RemoteError("Two conversations have this name.".into()).into()));
        assert_eq!(serde_json::to_value(refused).unwrap(), json!({ "is": "refused", "why": "Two conversations have this name." }));
        assert_eq!(Outcome::of(Err(anyhow!("connection lost"))), Outcome::Unknown);
        assert_eq!(Outcome::of(Err(anyhow!("the other device did not answer"))), Outcome::Unknown);
    }
}
