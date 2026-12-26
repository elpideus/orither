//! Which of this device's networks a phone beside it is on too.
//!
//! A computer has many adapters, and most lead nowhere a phone can go: containers, virtual
//! machines, VPNs. What tells them apart is what kind of adapter the system says it is and
//! whether there is hardware behind it, never its name.

use std::net::IpAddr;

use netdev::prelude::InterfaceType;

/// An adapter that is up, by what counts here.
#[derive(Clone, Debug)]
pub(crate) struct Adapter {
    kind: InterfaceType,
    /// There is a network card behind it, if only at the other side of a bridge.
    hardware: bool,
    /// A router was found through it.
    gateway: bool,
    addresses: Vec<IpAddr>,
}

/// The adapters of this device as they are now.
pub(crate) fn adapters() -> Vec<Adapter> {
    let interfaces = netdev::get_interfaces().into_iter().filter(|interface| interface.is_up());
    interfaces
        .map(|interface| Adapter {
            #[cfg(feature = "lab")]
            kind: crate::lab::kind(&interface),
            #[cfg(not(feature = "lab"))]
            kind: interface.if_type,
            hardware: has_hardware(&interface),
            gateway: interface.gateway.is_some(),
            addresses: interface.ip_addrs(),
        })
        .collect()
}

/// The addresses at which a phone on the same network can reach this device, the likeliest
/// first: IPv4, or IPv6 where there is none.
pub(crate) fn shared_addresses(adapters: &[Adapter]) -> Vec<IpAddr> {
    let mut shared: Vec<_> = adapters.iter().filter_map(|adapter| Some((adapter.rank()?, adapter))).collect();
    shared.sort_by_key(|(rank, _)| *rank);
    let usable = |wanted: fn(&IpAddr) -> bool| -> Vec<IpAddr> {
        let addresses = shared.iter().flat_map(|(_, adapter)| &adapter.addresses);
        addresses.copied().filter(|address| wanted(address) && reaches_beyond_itself(address)).collect()
    };
    let v4 = usable(IpAddr::is_ipv4);
    if v4.is_empty() { usable(IpAddr::is_ipv6) } else { v4 }
}

impl Adapter {
    /// How likely a phone shares its network, the lowest first, or nothing where it cannot.
    fn rank(&self) -> Option<u8> {
        let wifi = self.kind == InterfaceType::Wireless80211;
        let wired = matches!(
            self.kind,
            InterfaceType::Ethernet | InterfaceType::GigabitEthernet | InterfaceType::FastEthernetT | InterfaceType::FastEthernetFx
        );
        // A VPN can take the default route away from the network it runs over, so a router
        // makes a network likelier and is not needed. An Ethernet made by software is: with
        // one it is a bridge to the real network, as Hyper-V's external switch is, and
        // without one it leads to virtual machines or containers. This computer's own hotspot
        // is a Wi-Fi made by software.
        match (wifi, wired, self.hardware, self.gateway) {
            (true, _, _, true) => Some(0),
            (_, true, true, true) => Some(1),
            (_, true, false, true) => Some(2),
            (true, _, _, false) => Some(3),
            (_, true, true, false) => Some(4),
            _ => None,
        }
    }
}

/// Not an address of last resort, which every adapter gives itself, nor the device's own.
pub(crate) fn reaches_beyond_itself(address: &IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => !address.is_link_local() && !address.is_loopback() && !address.is_unspecified(),
        IpAddr::V6(address) => !address.is_unicast_link_local() && !address.is_loopback() && !address.is_unspecified(),
    }
}

/// The kernel links an adapter to the card it stands for, and a bridge, a bond or a VLAN to the
/// adapters below it.
#[cfg(not(windows))]
fn has_hardware(interface: &netdev::Interface) -> bool {
    fn below(adapter: &std::path::Path, depth: u8) -> bool {
        adapter.join("device").exists()
            || depth > 0
                && std::fs::read_dir(adapter).is_ok_and(|entries| {
                    let lower = entries.flatten().filter(|entry| entry.file_name().to_string_lossy().starts_with("lower_"));
                    lower.into_iter().any(|entry| below(&entry.path(), depth - 1))
                })
    }
    #[cfg(feature = "lab")]
    if crate::lab::is_card(interface) {
        return true;
    }
    below(&std::path::Path::new("/sys/class/net").join(&interface.name), 2)
}

/// Windows says itself which adapters stand for hardware: a virtual switch has the type
/// Ethernet as well.
#[cfg(windows)]
fn has_hardware(interface: &netdev::Interface) -> bool {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetIfEntry2, MIB_IF_ROW2};
    /// The first bit of `InterfaceAndOperStatusFlags`, `HardwareInterface`.
    const HARDWARE: u8 = 1;
    // SAFETY: the row is plain data for which zeros are valid, and only the index is read.
    let mut row: MIB_IF_ROW2 = unsafe { std::mem::zeroed() };
    row.InterfaceIndex = interface.index;
    // SAFETY: `row` is a valid row that outlives the call.
    let found = unsafe { GetIfEntry2(&mut row) } == 0;
    found && row.InterfaceAndOperStatusFlags._bitfield & HARDWARE != 0
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const ETHERNET: InterfaceType = InterfaceType::Ethernet;
    const WIFI: InterfaceType = InterfaceType::Wireless80211;
    /// What tailscale0 is on Linux.
    const NONE: InterfaceType = InterfaceType::UnknownWithValue(65534);
    /// What Wintun, which WireGuard and Tailscale use on Windows, says it is.
    const VIRTUAL: InterfaceType = InterfaceType::ProprietaryVirtual;

    fn adapter(kind: InterfaceType, hardware: bool, gateway: bool, addresses: &[&str]) -> Adapter {
        Adapter { kind, hardware, gateway, addresses: addresses.iter().map(|address| address.parse().unwrap()).collect() }
    }

    fn shared(adapters: &[Adapter]) -> Vec<String> {
        shared_addresses(adapters).iter().map(ToString::to_string).collect()
    }

    /// What a real computer has, in the order the system lists it, with other addresses.
    fn linux_with_docker_and_tailscale() -> Vec<Adapter> {
        let mut adapters = vec![
            adapter(NONE, false, false, &["100.64.0.7", "fd7a:115c:a1e0::7", "fe80::1:1"]),
            adapter(ETHERNET, false, false, &["172.24.0.1"]),
            adapter(ETHERNET, false, false, &["172.23.0.1", "fe80::1:2"]),
            adapter(InterfaceType::Loopback, false, false, &["127.0.0.1", "::1"]),
            adapter(ETHERNET, false, false, &["172.21.0.1"]),
            adapter(ETHERNET, false, false, &["172.25.0.1"]),
            adapter(WIFI, true, true, &["192.168.1.20", "fe80::1:3"]),
            adapter(ETHERNET, false, false, &["172.22.0.1", "fe80::1:4"]),
            adapter(ETHERNET, false, false, &["172.17.0.1", "fe80::1:5"]),
            // The card with no cable in it.
            adapter(ETHERNET, true, false, &[]),
            adapter(ETHERNET, false, false, &["172.19.0.1"]),
        ];
        // The containers' ends, which have an address of last resort only.
        adapters.extend((0..18).map(|_| adapter(ETHERNET, false, false, &["fe80::1:6"])));
        adapters
    }

    /// Put together from Microsoft's documentation of the adapters, not recorded: Wi-Fi, Hyper-V's
    /// Default Switch, WSL's switch, and Windows' own placeholders.
    fn windows_with_hyper_v_and_wsl() -> Vec<Adapter> {
        vec![
            adapter(ETHERNET, false, false, &["172.29.144.1", "fe80::5d2c:9b1e:44aa:1"]),
            adapter(ETHERNET, false, false, &["172.20.80.1", "fe80::8a1:2c3d:4e5f:2"]),
            adapter(ETHERNET, true, false, &["169.254.17.4"]),
            adapter(WIFI, true, true, &["192.168.0.23", "fe80::71ab:2c3d:4e5f:3"]),
            adapter(WIFI, false, false, &["169.254.98.1"]),
            adapter(InterfaceType::Loopback, false, false, &["127.0.0.1", "::1"]),
        ]
    }

    #[test]
    fn containers_and_tailscale_are_left_out() {
        assert_eq!(shared(&linux_with_docker_and_tailscale()), ["192.168.1.20"]);
    }

    #[test]
    fn hyper_v_and_wsl_are_left_out() {
        assert_eq!(shared(&windows_with_hyper_v_and_wsl()), ["192.168.0.23"]);
    }

    /// With an external switch, the card has no address and the switch's adapter has all.
    #[test]
    fn a_switch_that_holds_the_real_network_counts() {
        let mut adapters = windows_with_hyper_v_and_wsl();
        adapters[3] = adapter(WIFI, true, false, &[]);
        adapters.push(adapter(ETHERNET, false, true, &["192.168.0.23"]));
        assert_eq!(shared(&adapters), ["192.168.0.23"]);
    }

    #[test]
    fn a_vpn_that_took_the_default_route_hides_nothing() {
        let adapters = [
            adapter(VIRTUAL, false, true, &["10.2.0.2", "fd00:7::2"]),
            adapter(InterfaceType::Ppp, false, true, &["10.9.0.2"]),
            adapter(WIFI, true, false, &["192.168.178.31"]),
        ];
        assert_eq!(shared(&adapters), ["192.168.178.31"]);
    }

    #[test]
    fn wifi_and_ethernet_together_are_both_there_and_the_one_with_a_router_first() {
        let ethernet = adapter(ETHERNET, true, true, &["10.0.0.5"]);
        assert_eq!(shared(&[ethernet.clone(), adapter(WIFI, true, true, &["10.0.0.6"])]), ["10.0.0.6", "10.0.0.5"]);
        assert_eq!(shared(&[adapter(WIFI, true, false, &["192.168.137.1"]), ethernet]), ["10.0.0.5", "192.168.137.1"]);
    }

    #[test]
    fn ipv6_counts_only_without_ipv4() {
        let v6 = ["fe80::1", "2001:db8:1::10"];
        assert_eq!(shared(&[adapter(WIFI, true, true, &v6)]), ["2001:db8:1::10"]);
        let both = [adapter(WIFI, true, true, &v6), adapter(ETHERNET, true, true, &["10.0.0.5"])];
        assert_eq!(shared(&both), ["10.0.0.5"]);
    }

    #[test]
    fn no_network_gives_nothing() {
        assert!(shared(&[]).is_empty());
        assert!(shared(&[adapter(InterfaceType::Loopback, false, false, &["127.0.0.1", "::1"])]).is_empty());
    }

    #[test]
    fn this_device_can_be_read() {
        assert!(adapters().iter().any(|adapter| adapter.kind == InterfaceType::Loopback));
    }
}
