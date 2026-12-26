//! USB devices read from a folder laid out as Linux's /sys/bus/usb/devices: the kernel's own on
//! Linux, and a stand-in phone's for tests (tools/testbed/usb_phone.py).

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use super::{Device, Interface};

/// A folder like the kernel's to look at instead. Windows reads it only in a build for tests, with
/// the `test-usb` feature, which no release has.
const TEST_TREE: &str = "ORITHER_TEST_USB";

pub(super) fn test_tree() -> Option<OsString> {
    std::env::var_os(TEST_TREE).filter(|tree| !tree.is_empty())
}

pub(super) fn read(tree: &Path) -> Vec<Device> {
    let text = |path: PathBuf| fs::read_to_string(path).map(|text| text.trim().to_owned()).unwrap_or_default();
    let names: Vec<String> = fs::read_dir(tree).into_iter().flatten().flatten().filter_map(|entry| entry.file_name().into_string().ok()).collect();
    // A device is named for its port, `1-9`, and what it offers for it too, `1-9:1.0`. A stand-in
    // on Windows, where no name holds a colon, writes a semicolon.
    const PARTS: [char; 2] = [':', ';'];
    names
        .iter()
        .filter(|name| !name.contains(PARTS))
        .filter_map(|port| {
            let about = |file: &str| text(tree.join(port).join(file));
            let interfaces = names
                .iter()
                .filter(|name| name.split_once(PARTS).is_some_and(|(device, _)| device == port))
                .map(|name| {
                    let about = |file: &str| text(tree.join(name).join(file));
                    let number = |file: &str| u8::from_str_radix(&about(file), 16).unwrap_or_default();
                    Interface {
                        kind: (number("bInterfaceClass"), number("bInterfaceSubClass"), number("bInterfaceProtocol")),
                        name: about("interface"),
                        usable: true,
                    }
                })
                .collect();
            Some(Device {
                vendor: u16::from_str_radix(&about("idVendor"), 16).ok()?,
                serial: Some(about("serial")).filter(|serial| !serial.is_empty()),
                maker: about("manufacturer"),
                product: about("product"),
                port: port.clone(),
                interfaces,
            })
        })
        .collect()
}
