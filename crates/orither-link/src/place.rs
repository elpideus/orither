//! Where a device can be reached, as it says itself to the devices it is linked with.
//!
//! They tell each other whenever they meet and whenever that changes, and keep the last
//! answer, so that they find each other again without the lookup service and without
//! multicast. An address is only a hint: whoever answers there still has to prove that it is
//! that device, so a wrong one costs a dial that fails.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};

use anyhow::Result;
use iroh::{
    Endpoint, RelayMode, RelayUrl, TransportAddr,
    endpoint::{BindOpts, Builder},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::adapters::{adapters, reaches_beyond_itself, shared_addresses};

/// How many ways to a device are kept, and how long one may be.
const MAX_WAYS: usize = 8;
const MAX_LENGTH: usize = 128;

/// The device's relay and its own addresses, the likeliest first, each as text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Value")]
pub(crate) struct Place(Vec<String>);

/// What a later version may write differently is passed over, and never fails what it came with.
impl From<Value> for Place {
    fn from(value: Value) -> Self {
        let ways = value.as_array().into_iter().flatten().filter_map(Value::as_str);
        Self(ways.filter(|way| read(way).is_some()).take(MAX_WAYS).map(str::to_owned).collect())
    }
}

impl Place {
    /// Where `endpoint` is now.
    pub(crate) fn of(endpoint: &Endpoint) -> Self {
        let bound = endpoint.bound_sockets();
        let shared = shared_addresses(&adapters());
        let listening = shared.iter().filter_map(|ip| {
            let port = bound.iter().find(|socket| socket.is_ipv4() == ip.is_ipv4())?.port();
            Some(SocketAddr::from((*ip, port)))
        });
        let address = endpoint.addr();
        let mut ways: Vec<TransportAddr> = address.relay_urls().cloned().map(TransportAddr::Relay).collect();
        for way in listening.chain(address.ip_addrs().copied()).map(TransportAddr::Ip) {
            if !ways.contains(&way) {
                ways.push(way);
            }
        }
        let text = |way: &TransportAddr| match way {
            TransportAddr::Relay(relay) => Some(relay.to_string()),
            TransportAddr::Ip(address) => Some(address.to_string()),
            _ => None,
        };
        Self(ways.iter().filter_map(text).filter(|way| read(way).is_some()).take(MAX_WAYS).collect())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn ways(&self) -> impl Iterator<Item = TransportAddr> {
        self.0.iter().filter_map(|way| read(way))
    }

    /// Whether this device and one at `other` are certainly on the same network. Many homes use
    /// the same private addresses, and a mobile network has thousands of phones behind one
    /// address, so with IPv4 it takes both: the same address outside, and neighbours inside.
    pub(crate) fn is_on_one_network_with(&self, other: &Self) -> bool {
        let addresses = |place: &Self| -> Vec<IpAddr> {
            let ip = |way| if let TransportAddr::Ip(address) = way { Some(address.ip()) } else { None };
            place.ways().filter_map(ip).collect()
        };
        let (here, there) = (addresses(self), addresses(other));
        let neighbours = |private: bool, v4: bool| {
            let of = |addresses: &[IpAddr]| -> Vec<IpAddr> {
                addresses.iter().copied().filter(|ip| is_private(ip) == private && ip.is_ipv4() == v4).collect()
            };
            let there = of(&there);
            of(&here).iter().any(|ip| there.iter().any(|other| network(ip) == network(other)))
        };
        let same_outside = here.iter().any(|ip| ip.is_ipv4() && !is_private(ip) && there.contains(ip));
        neighbours(false, false) || (same_outside && neighbours(true, true))
    }
}

/// The part of an address that everybody on one network shares, as good as always.
fn network(address: &IpAddr) -> Vec<u8> {
    match address {
        IpAddr::V4(address) => address.octets()[..3].to_vec(),
        IpAddr::V6(address) => address.octets()[..8].to_vec(),
    }
}

/// An address that only its own network knows, and many networks have.
fn is_private(address: &IpAddr) -> bool {
    match address {
        // Also what mobile networks give their phones (RFC 6598).
        IpAddr::V4(address) => address.is_private() || (address.octets()[0] == 100 && address.octets()[1] & 0xc0 == 64),
        IpAddr::V6(address) => address.is_unique_local(),
    }
}

fn read(way: &str) -> Option<TransportAddr> {
    if way.len() > MAX_LENGTH {
        return None;
    }
    if let Ok(address) = way.parse::<SocketAddr>() {
        let one_device = !address.ip().is_multicast() && address.ip() != IpAddr::V4(Ipv4Addr::BROADCAST);
        return (address.port() != 0 && one_device && reaches_beyond_itself(&address.ip())).then_some(TransportAddr::Ip(address));
    }
    // Only a relay this device would use by itself: another device does not choose which
    // servers it talks to.
    let relay: RelayUrl = way.parse().ok()?;
    RelayMode::Default.relay_map().contains(&relay).then_some(TransportAddr::Relay(relay))
}

/// Every relay there is, one of which a device that is online is connected to.
pub(crate) fn every_relay() -> impl Iterator<Item = TransportAddr> {
    RelayMode::Default.relay_map().urls::<Vec<_>>().into_iter().map(TransportAddr::Relay)
}

/// Has an endpoint listen on `port`, for IPv6 as well where there is any.
pub(crate) fn listen_on(builder: Builder, port: u16) -> Result<Builder> {
    let optional = BindOpts::default().set_is_required(false);
    Ok(builder.bind_addr((Ipv4Addr::UNSPECIFIED, port))?.bind_addr_with_opts((Ipv6Addr::UNSPECIFIED, port), optional)?)
}

/// `wanted`, or any other port where something else has it.
pub(crate) fn free_port(wanted: Option<u16>) -> u16 {
    let bind = |port| UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).and_then(|socket| socket.local_addr());
    let port = bind(wanted.unwrap_or(0)).or_else(|_| bind(0));
    port.map_or(0, |address| address.port())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn kept(place: Value) -> Vec<String> {
        Place::from(place).ways().map(|way| match way {
            TransportAddr::Relay(relay) => relay.to_string(),
            TransportAddr::Ip(address) => address.to_string(),
            other => panic!("{other:?}"),
        }).collect()
    }

    #[test]
    fn a_place_survives_the_wire() {
        let relay = every_relay().find_map(|way| if let TransportAddr::Relay(relay) = way { Some(relay.to_string()) } else { None }).unwrap();
        let ways = json!([relay, "192.168.1.20:47111", "[2001:db8:1::10]:47111"]);
        let place = Place::from(ways.clone());
        assert_eq!(serde_json::to_value(&place).unwrap(), ways);
        assert_eq!(serde_json::from_value::<Place>(ways.clone()).unwrap(), place);
        assert_eq!(json!(kept(ways.clone())), ways);
    }

    #[test]
    fn what_leads_nowhere_is_not_kept() {
        let odd = json!([
            "127.0.0.1:80", "0.0.0.0:80", "192.168.1.20:0", "224.0.0.251:5353", "255.255.255.255:9", "[ff02::fb]:5353", "[::1]:80",
            "192.168.1.20", "printer.local:9100", "", 7, null, ["10.0.0.1:1"], "x".repeat(10_000),
            // No relay of ours, so not one this device is sent to.
            "https://relay.example.org/", "http://192.168.1.1/admin",
        ]);
        assert!(Place::from(odd).is_empty());
        for other in [json!(null), json!("192.168.1.20:47111"), json!({ "v4": ["192.168.1.20:47111"] })] {
            assert!(Place::from(other).is_empty());
        }
    }

    #[test]
    fn one_network_is_told_from_two_that_look_alike() {
        let place = |ways: &[&str]| Place::from(json!(ways));
        let computer = place(&["https://use1-1.relay.n0.iroh.link./", "192.168.1.10:4000", "93.184.216.34:4000"]);
        for beside in [&["192.168.1.20:5000", "93.184.216.34:61000"][..], &["93.184.216.34:5000", "10.8.0.2:5000", "192.168.1.77:5000"]] {
            assert!(computer.is_on_one_network_with(&place(beside)), "{beside:?}");
            assert!(place(beside).is_on_one_network_with(&computer), "{beside:?}");
        }
        let elsewhere = [
            // Another home with the same private addresses.
            &["192.168.1.20:5000", "93.184.216.99:5000"][..],
            // A guest network behind the same router, which is meant to be apart.
            &["192.168.7.20:5000", "93.184.216.34:5000"],
            &["https://use1-1.relay.n0.iroh.link./"],
            // A version that does not say where it is.
            &[],
        ];
        for ways in elsewhere {
            assert!(!computer.is_on_one_network_with(&place(ways)), "{ways:?}");
        }
        // Two phones of one mobile network.
        let phone = |inside: &str| place(&[inside, "93.184.216.34:7000"]);
        assert!(!phone("100.72.3.4:5000").is_on_one_network_with(&phone("100.99.3.4:5000")));

        let v6 = |ip: &str| place(&[&format!("[{ip}]:4000")]);
        assert!(v6("2a00:1450:4001:81b::10").is_on_one_network_with(&v6("2a00:1450:4001:81b::20")));
        assert!(!v6("2a00:1450:4001:81b::10").is_on_one_network_with(&v6("2a00:1450:4001:81c::10")));
        assert!(!v6("fd00:1:2:3::10").is_on_one_network_with(&v6("fd00:1:2:3::20")));
    }

    #[test]
    fn only_so_many_ways_are_kept() {
        let many: Vec<String> = (1..200).map(|host| format!("10.0.0.{host}:4000")).collect();
        assert_eq!(kept(json!(many)), many[..MAX_WAYS]);
    }

    #[test]
    fn a_port_that_is_taken_is_left_alone() {
        let port = free_port(None);
        assert_ne!(port, 0);
        assert_eq!(free_port(Some(port)), port);
        let _taken = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).unwrap();
        let other = free_port(Some(port));
        assert!(other != 0 && other != port);
    }
}
