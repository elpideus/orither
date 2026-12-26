//! Orither's own WhatsApp client is one of the devices linked to the person's WhatsApp. Before its keys go
//! it signs out, so that the phone no longer lists it. That needs WhatsApp, and nobody waits long for it.

use std::{path::Path, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::{
    sync::{mpsc, oneshot},
    time::timeout,
};

use crate::features::whatsapp::native::helper::{Order, Way};

/// The file with its keys, in its folder.
const KEYS: &str = "whatsapp.db";
/// How long connecting may take, and then signing out.
const CONNECTS_WITHIN: Duration = Duration::from_secs(6);
const LEAVES_WITHIN: Duration = Duration::from_secs(9);

/// What became of the account.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Account {
    /// None was linked.
    None,
    SignedOut,
    /// WhatsApp may still list Orither among the linked devices, where the person can take it out.
    Listed,
}

/// Signs the client out whose files are in `folder`.
pub async fn sign_out(folder: &Path, way: Way) -> Account {
    if !folder.join(KEYS).exists() {
        return Account::None;
    }
    let (heard, mut events) = mpsc::channel(256);
    let (orders, inbox) = mpsc::channel(1);
    let runs = tokio::spawn(way.run(folder.to_owned(), None, heard, inbox));
    let account = match timeout(CONNECTS_WITHIN, connected(&mut events)).await {
        Ok(Some(true)) => {
            let (done, _) = oneshot::channel();
            let _ = orders.send(Order::SignOut { done }).await;
            let left = timeout(LEAVES_WITHIN, left(&mut events)).await.unwrap_or(false);
            if left { Account::SignedOut } else { Account::Listed }
        }
        Ok(Some(false)) => Account::None,
        Ok(None) | Err(_) => Account::Listed,
    };
    // With nobody to give it orders the helper ends, and lets go of the files.
    drop((orders, events));
    let _ = timeout(Duration::from_secs(4), runs).await;
    account
}

/// Whether WhatsApp knows the account, or `None` if the helper ended without a word on that.
async fn connected(events: &mut mpsc::Receiver<Value>) -> Option<bool> {
    while let Some(event) = events.recv().await {
        match event["event"].as_str() {
            Some("linked") => return Some(true),
            // It would link anew, or the phone has taken it out already.
            Some("qr" | "gone") => return Some(false),
            _ => {}
        }
    }
    None
}

/// Whether it signed out, and WhatsApp said so.
async fn left(events: &mut mpsc::Receiver<Value>) -> bool {
    let (mut gone, mut told) = (false, None);
    while let Some(event) = events.recv().await {
        if event["event"] == "gone" {
            gone = true;
            told = event["told"].as_bool().or(told);
        }
    }
    told.unwrap_or(gone)
}
