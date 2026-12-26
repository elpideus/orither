//! The phones whose input goes nowhere, because the person at this computer is being asked about
//! them. A linked phone can be the computer's trackpad and keyboard, and would otherwise answer the
//! question about itself with a tap, or with Tab and Enter.
//!
//! It goes by the phone and not by its connection, so another connection is no way round it. Where
//! input arrives it is dropped, and so it is where it goes out, as some may have waited there since
//! before the question.

use std::{collections::HashMap, time::Duration};

use orither_link::PeerId;
use tokio::{sync::watch, time::timeout};

/// Each phone with how many questions about it are open: one that asks again has two for a moment.
#[derive(Clone)]
pub struct Ignored(watch::Sender<HashMap<PeerId, usize>>);

impl Default for Ignored {
    fn default() -> Self {
        Self(watch::Sender::new(HashMap::new()))
    }
}

impl Ignored {
    pub fn has(&self, peer: &PeerId) -> bool {
        self.0.borrow().contains_key(peer)
    }

    pub fn add(&self, peer: PeerId) -> Ignoring {
        self.0.send_modify(|phones| *phones.entry(peer).or_default() += 1);
        Ignoring { ignored: self.clone(), peer }
    }

    /// Whether `peer` is ignored all through `patience`. It returns at once when it is not.
    pub async fn keeps(&self, peer: &PeerId, patience: Duration) -> bool {
        let mut phones = self.0.subscribe();
        timeout(patience, phones.wait_for(|phones| !phones.contains_key(peer))).await.is_err()
    }
}

/// A phone is ignored for as long as this lives.
pub struct Ignoring {
    ignored: Ignored,
    peer: PeerId,
}

impl Drop for Ignoring {
    fn drop(&mut self) {
        self.ignored.0.send_modify(|phones| {
            let left = phones.remove(&self.peer).unwrap_or_default().saturating_sub(1);
            if left > 0 {
                phones.insert(self.peer, left);
            }
        });
    }
}
