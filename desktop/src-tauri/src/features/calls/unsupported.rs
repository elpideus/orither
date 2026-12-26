//! Taking calls through the computer has only been written for Linux so far.

use anyhow::{Result, bail};
use tokio::sync::mpsc::UnboundedSender;

use super::{Facts, Problem, Why};

const UNSUPPORTED: &str = "Orither can't play a call's sound on this kind of computer yet";

pub fn facts(_address: Option<&str>) -> Facts {
    Facts { unsupported: Some(UNSUPPORTED.into()), ..Facts::default() }
}

pub fn missing() -> Option<Problem> {
    Some(Problem::new(Why::Computer, UNSUPPORTED))
}

pub async fn pair(_address: &str) -> Result<()> {
    bail!(UNSUPPORTED)
}

pub fn connect(_address: &str) -> Result<()> {
    bail!(UNSUPPORTED)
}

pub fn disconnect(_address: &str) -> Result<()> {
    Ok(())
}

pub fn pull(_address: &str) {}

pub fn watch(_changes: UnboundedSender<()>) {}

pub fn tidy() {}

pub struct Bridge;

pub async fn bridge(_address: &str) -> Result<Bridge> {
    Ok(Bridge)
}

pub async fn carry(_session: orither_link::Session, _id: &str) -> Result<()> {
    bail!(UNSUPPORTED)
}
