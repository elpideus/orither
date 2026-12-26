//! USB as Windows lists it: a node for each device, and for one that offers several things, a node
//! below it for each. Kept apart from the asking, so that lists of real phones can be tested anywhere.

use super::{Device, Interface};

/// Android's own mark for its files, from the descriptors it made for Windows.
const FILES: &str = "USB\\MS_COMP_MTP";
/// Windows found no driver for it (cfg.h, CM_PROB_FAILED_INSTALL).
#[cfg(test)]
const NO_DRIVER: u32 = 28;

/// What Windows says of one node.
#[derive(Clone, Debug, Default)]
pub(super) struct Node {
    /// `USB\VID_2717&PID_FF48\8f1c2d3e` for a device, `USB\VID_2717&PID_FF48&MI_01\7&2b…` for a part of one.
    pub id: String,
    /// The id of the node above it.
    pub parent: String,
    /// What it calls itself: a device's product, a part's own name.
    pub name: String,
    /// What it could be driven as, `USB\Class_ff&SubClass_42&Prot_01` among it.
    pub kinds: Vec<String>,
    /// What keeps it from working, 0 for nothing.
    pub problem: u32,
}

impl Node {
    fn part(&self) -> bool {
        self.id.to_ascii_uppercase().contains("&MI_")
    }

    fn interface(&self) -> Option<Interface> {
        let files = self.kinds.iter().any(|kind| kind.to_ascii_uppercase().starts_with(FILES));
        let kind = self.kinds.iter().find_map(|kind| class_of(kind));
        (files || kind.is_some()).then(|| Interface {
            kind: kind.unwrap_or_default(),
            name: if files { "MTP".into() } else { self.name.clone() },
            usable: self.problem == 0,
        })
    }
}

/// Class, subclass and protocol of `USB\Class_ff&SubClass_42&Prot_01`.
fn class_of(kind: &str) -> Option<(u8, u8, u8)> {
    let kind = kind.to_ascii_lowercase();
    let mut numbers = kind.strip_prefix("usb\\class_")?.split('&').map(|part| part.rsplit('_').next().unwrap_or(part));
    let mut number = || u8::from_str_radix(numbers.next()?, 16).ok();
    Some((number()?, number()?, number()?))
}

/// The USB devices among `nodes`, each with what it offers.
pub(super) fn devices(nodes: &[Node]) -> Vec<Device> {
    nodes
        .iter()
        .filter(|node| !node.part())
        .filter_map(|node| {
            let (_, about) = node.id.split_once('\\')?;
            let (kind, serial) = about.split_once('\\')?;
            let vendor = u16::from_str_radix(kind.to_ascii_uppercase().strip_prefix("VID_")?.get(..4)?, 16).ok()?;
            let parts = nodes.iter().filter(|part| part.part() && part.parent.eq_ignore_ascii_case(&node.id));
            let mut interfaces: Vec<Interface> = parts.filter_map(Node::interface).collect();
            // A device with one thing to offer is that thing itself.
            if interfaces.is_empty() {
                interfaces.extend(node.interface());
            }
            Some(Device {
                port: node.id.clone(),
                // Windows makes a name up, with an `&` in it, for a device that has no serial.
                serial: (!serial.contains('&')).then(|| serial.to_owned()),
                vendor,
                maker: String::new(),
                product: node.name.clone(),
                interfaces,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::{Brand, DEBUGGING};

    /// The shape of the ids is Microsoft's (Standard USB Identifiers); the phones are made up.
    fn node(id: &str, parent: &str, name: &str, kinds: &[&str], problem: u32) -> Node {
        Node { id: id.into(), parent: parent.into(), name: name.into(), kinds: kinds.iter().map(|kind| (*kind).to_owned()).collect(), problem }
    }

    const HUB: &str = "USB\\ROOT_HUB30\\4&1a2b3c&0&0";
    const MTP: [&str; 4] = ["USB\\MS_COMP_MTP", "USB\\Class_FF&SubClass_FF&Prot_00", "USB\\Class_FF&SubClass_FF", "USB\\Class_FF"];
    const ADB: [&str; 3] = ["USB\\Class_FF&SubClass_42&Prot_01", "USB\\Class_FF&SubClass_42", "USB\\Class_FF"];

    #[test]
    fn a_phone_without_debugging_is_one_node() {
        let phone = "USB\\VID_2717&PID_FF40\\8F1C2D3E";
        let found = devices(&[node(HUB, "", "USB Root Hub", &[], 0), node(phone, HUB, "POCO F7", &MTP, 0)]);
        assert_eq!(found.len(), 1);
        let phone = found.into_iter().next().unwrap().phone().unwrap();
        assert_eq!((phone.brand, phone.name.as_str(), phone.debugging), (Brand::Xiaomi, "POCO F7", false));
        assert_eq!(phone.serial.as_deref(), Some("8F1C2D3E"));
    }

    #[test]
    fn debugging_without_a_driver_is_told_apart() {
        let phone = "USB\\VID_12D1&PID_107E\\ABC123";
        let list = |problem| {
            vec![
                node(phone, HUB, "ELE-L29", &["USB\\DevClass_00&SubClass_00&Prot_00", "USB\\COMPOSITE"], 0),
                node("USB\\VID_12D1&PID_107E&MI_00\\7&2B&0&0000", phone, "MTP", &MTP, 0),
                node("USB\\VID_12D1&PID_107E&MI_01\\7&2B&0&0001", &phone.to_lowercase(), "ADB Interface", &ADB, problem),
            ]
        };
        let without = devices(&list(NO_DRIVER)).remove(0).phone().unwrap();
        assert!(without.debugging && !without.driver);
        let with = devices(&list(0)).remove(0).phone().unwrap();
        assert!(with.debugging && with.driver);
        assert_eq!(with.brand, Brand::Huawei);
    }

    #[test]
    fn a_phone_that_only_debugs_is_one_node_too() {
        let found = devices(&[node("USB\\VID_18D1&PID_4EE7\\7&1C&0&2", HUB, "Pixel 8", &ADB, 0)]);
        assert_eq!(found[0].interfaces[0].kind, DEBUGGING);
        // Windows' own name for it is not a serial.
        assert_eq!(found[0].serial, None);
    }

    #[test]
    fn other_things_have_no_place_among_phones() {
        let list = [
            node("USB\\VID_046D&PID_C52B\\5&3A&0&1", HUB, "USB Receiver", &["USB\\COMPOSITE"], 0),
            node("USB\\VID_046D&PID_C52B&MI_00\\6&1&0&0000", "USB\\VID_046D&PID_C52B\\5&3A&0&1", "", &["USB\\Class_03&SubClass_01&Prot_01"], 0),
            node("USB\\VID_05AC&PID_12A8\\00008110", HUB, "iPhone", &["USB\\MS_COMP_MTP", "USB\\Class_06&SubClass_01&Prot_01"], 0),
        ];
        assert!(devices(&list).into_iter().all(|device| device.phone().is_none()));
    }
}
