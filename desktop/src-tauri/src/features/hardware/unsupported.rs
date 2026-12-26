//! Other systems need a signed virtual device driver, which Orither has not got.

use anyhow::{Result, bail};
use orither_link::Session;
use serde_json::Value;

use crate::features::Phone;

pub const AT_FIRST: [&str; 0] = [];

pub fn blocked(_id: &str) -> Option<String> {
    Some("Not available on this system yet. It needs a device driver that Orither does not have so far.".into())
}

pub fn how(_id: &str) -> Value {
    Value::Null
}

pub fn remove_devices() {}

/// Nothing to do until the phone lends the device, and nothing for programs to see.
pub fn want(_id: &str, _wanted: bool, _app: &tauri::AppHandle) -> Result<bool> {
    Ok(false)
}

pub fn can_set_up(_id: &str) -> bool {
    false
}

pub async fn set_up(_id: &str) -> Result<()> {
    bail!("not available on this system")
}

pub async fn run(_id: &str, _phone: &Phone, _session: Session) -> Result<()> {
    bail!("not available on this system")
}
