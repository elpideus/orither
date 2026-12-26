//! Lets the devices of `tools/testbed/link-lab.sh` trust the lab's own relays and lookup,
//! which stand in for the internet's under the same names. Built with the `lab` feature only.

use iroh::{endpoint::Builder, tls::CaTlsConfig};
use netdev::{Interface, prelude::InterfaceType};
use rustls::pki_types::CertificateDer;

/// Where the lab keeps the certificate its servers are signed with.
const ROOT: &str = "ORITHER_LAB_ROOT";

pub(crate) fn trust(builder: Builder) -> Builder {
    match std::env::var_os(ROOT).and_then(|path| std::fs::read(path).ok()) {
        Some(root) => builder.ca_tls_config(CaTlsConfig::custom_roots([CertificateDer::from(root)])),
        None => builder,
    }
}

/// The lab's cards are made by software, and its `/sys` is the real computer's.
pub(crate) fn is_card(interface: &Interface) -> bool {
    ["eth0", "wlan0"].contains(&interface.name.as_str())
}

pub(crate) fn kind(interface: &Interface) -> InterfaceType {
    if interface.name == "wlan0" { InterfaceType::Wireless80211 } else { InterfaceType::Ethernet }
}
