//! The phones plugged into this computer, as USB itself shows them. A phone is there long before USB
//! debugging is on: who made it, often what it is called, and whether it offers debugging. That is
//! what lets setup say the next step instead of a list of them all.
//!
//! Only what the system has already read from each device is looked at; no device is ever opened. The
//! system says when something is plugged in or out, so nothing here runs while nothing changes.

use std::{sync::OnceLock, thread, time::Duration};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(windows, test))]
mod nodes;
#[cfg(any(target_os = "linux", feature = "test-usb"))]
mod tree;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(windows)]
use windows as system;

/// A phone changes what it offers in several steps, each told of on its own: they are looked at together.
const SETTLES_IN: Duration = Duration::from_millis(200);
/// How often to look where the system does not say when something changes.
const LOOK_EVERY: Duration = Duration::from_secs(3);

/// A phone's maker, as far as its settings' words go.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Brand {
    Xiaomi,
    Samsung,
    Google,
    OnePlus,
    Oppo,
    Realme,
    Vivo,
    Honor,
    Huawei,
    Motorola,
    Other,
}

impl Brand {
    /// The brand that a maker's or brand's name is, however a phone writes it.
    pub fn named(name: &str) -> Option<Self> {
        let name = name.to_lowercase();
        let brands = [
            (&["xiaomi", "redmi", "poco"][..], Self::Xiaomi),
            (&["samsung"], Self::Samsung),
            (&["oneplus"], Self::OnePlus),
            (&["realme"], Self::Realme),
            (&["oppo"], Self::Oppo),
            (&["vivo", "iqoo"], Self::Vivo),
            (&["honor"], Self::Honor),
            (&["huawei"], Self::Huawei),
            (&["motorola"], Self::Motorola),
            (&["google"], Self::Google),
        ];
        brands.into_iter().find(|(names, _)| names.iter().any(|known| name.contains(known))).map(|(_, brand)| brand)
    }

    /// The brand whose own number `vendor` is. Google's is left out: other makers' phones use it too.
    fn numbered(vendor: u16) -> Option<Self> {
        Some(match vendor {
            0x2717 => Self::Xiaomi,
            0x04e8 => Self::Samsung,
            0x2a70 => Self::OnePlus,
            0x22d9 => Self::Oppo,
            0x2d95 => Self::Vivo,
            0x339b => Self::Honor,
            0x12d1 => Self::Huawei,
            0x22b8 => Self::Motorola,
            _ => return None,
        })
    }

    /// The name a person knows it by, where there is one.
    pub fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::Xiaomi => "Xiaomi",
            Self::Samsung => "Samsung",
            Self::Google => "Google",
            Self::OnePlus => "OnePlus",
            Self::Oppo => "OPPO",
            Self::Realme => "realme",
            Self::Vivo => "vivo",
            Self::Honor => "HONOR",
            Self::Huawei => "HUAWEI",
            Self::Motorola => "Motorola",
            Self::Other => return None,
        })
    }
}

/// Makers of phones that are not among the brands above, by their USB numbers (usb.ids).
const PHONE_MAKERS: [u16; 9] = [0x18d1, 0x0fce, 0x1004, 0x0bb4, 0x2ae5, 0x2e04, 0x1bbb, 0x19d2, 0x2a45];

/// Makers of other things that hand their files over the way phones do: iPhones, cameras, sports
/// watches, readers and players (usb.ids).
const NOT_ANDROID: [u16; 14] = [
    0x05ac, 0x04a9, 0x04b0, 0x04cb, 0x04da, 0x054c, 0x07b4, 0x040a, 0x2672, 0x2ca3, 0x091e, 0x1949, 0x2237, 0x041e,
];

/// One thing a USB device offers.
#[derive(Clone, Debug, Default, PartialEq)]
struct Interface {
    /// Its class, subclass and protocol.
    kind: (u8, u8, u8),
    /// What it calls itself, where the system says.
    name: String,
    /// Whether the system can use it. Windows needs a driver first.
    usable: bool,
}

/// Android's debugging, as adb itself knows it.
const DEBUGGING: (u8, u8, u8) = (0xff, 0x42, 0x01);
/// A phone's files, and a camera's pictures.
const PICTURES: (u8, u8, u8) = (0x06, 0x01, 0x01);

/// A USB device, as the system describes it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Device {
    port: String,
    serial: Option<String>,
    vendor: u16,
    maker: String,
    product: String,
    interfaces: Vec<Interface>,
}

/// A phone plugged into this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Plugged {
    /// Where it is plugged in. On Linux adb says the same, as `usb:<port>`.
    pub port: String,
    /// The number adb lists it by too.
    pub serial: Option<String>,
    pub brand: Brand,
    /// What to call it: its own name where it says one, else its maker's.
    pub name: String,
    /// Whether it offers debugging.
    pub debugging: bool,
    /// Whether the system can use that. False on Windows while it lacks the driver.
    pub driver: bool,
}

impl Device {
    /// The phone this is, if it is one.
    fn phone(self) -> Option<Plugged> {
        let debugging = self.interfaces.iter().find(|interface| interface.kind == DEBUGGING);
        let numbered = Brand::numbered(self.vendor);
        let from_phone_maker = numbered.is_some() || PHONE_MAKERS.contains(&self.vendor);
        let files = self.interfaces.iter().any(|interface| {
            let named = interface.name.eq_ignore_ascii_case("mtp") && !NOT_ANDROID.contains(&self.vendor);
            named || interface.kind == PICTURES && from_phone_maker
        });
        if debugging.is_none() && !files {
            return None;
        }
        let brand = Brand::named(&self.maker).or_else(|| Brand::named(&self.product)).or(numbered).unwrap_or(Brand::Other);
        Some(Plugged {
            name: name(&self.maker, &self.product, brand),
            debugging: debugging.is_some(),
            driver: debugging.is_none_or(|interface| interface.usable),
            port: self.port,
            serial: self.serial,
            brand,
        })
    }
}

/// Whether people know a phone by `name`, as "Galaxy A54 5G" or "POCO F7", and it is no number or code
/// name, as "SM-A546B", "alioth" or "sdk_gphone64_x86_64": those have no two words with one that is plain.
pub fn is_a_name(name: &str) -> bool {
    const OF_NO_PHONE: [&str; 6] = ["sdk", "mtp", "adb", "ptp", "usb", "android"];
    let plain = |word: &String| word != "phone" && word.chars().count() > 2 && word.chars().all(|c| c.is_alphabetic() || "'’".contains(c));
    let words: Vec<String> = name.split([' ', '_']).filter(|word| !word.is_empty()).map(str::to_lowercase).collect();
    words.len() > 1 && words.iter().any(plain) && !words.iter().any(|word| OF_NO_PHONE.contains(&word.as_str()))
}

/// What to call a phone that says it is `product` by `maker`. Many say their chip's name, or nothing
/// of use, and are called by their maker's.
fn name(maker: &str, product: &str, brand: Brand) -> String {
    let product = product.replace('_', " ");
    let product = product.split(" SN:").next().unwrap_or_default().trim();
    if is_a_name(product) {
        return product.to_owned();
    }
    match brand.name().or(Some(maker.trim()).filter(|maker| !maker.is_empty())) {
        Some(maker) => format!("{maker} phone"),
        None => "phone".to_owned(),
    }
}

/// The phones plugged in now, and each change of them. Looking starts with the first who asks.
pub fn phones() -> watch::Receiver<Vec<Plugged>> {
    static PHONES: OnceLock<watch::Receiver<Vec<Plugged>>> = OnceLock::new();
    PHONES
        .get_or_init(|| {
            let (tell, phones) = watch::channel(now());
            let looking = thread::Builder::new().name("usb".into()).spawn(move || look(&tell));
            if let Err(err) = looking {
                tracing::warn!("nothing watches USB: {err}");
            }
            phones
        })
        .clone()
}

fn now() -> Vec<Plugged> {
    let mut phones: Vec<Plugged> = system::devices().into_iter().filter_map(Device::phone).collect();
    phones.sort_by(|one, two| one.port.cmp(&two.port));
    phones
}

/// Keeps `tell` true, for as long as the program runs.
fn look(tell: &watch::Sender<Vec<Plugged>>) {
    let mut changes = system::Changes::listen().inspect_err(|err| tracing::warn!("USB changes are not told of, so Orither looks now and then: {err}")).ok();
    loop {
        // Looked at after listening began too, so that nothing plugged in meanwhile is missed.
        let phones = now();
        tell.send_if_modified(|known| {
            let changed = *known != phones;
            *known = phones;
            changed
        });
        match &mut changes {
            Some(changes) => changes.wait(SETTLES_IN),
            None => thread::sleep(LOOK_EVERY),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(vendor: u16, maker: &str, product: &str, interfaces: &[((u8, u8, u8), &str)]) -> Device {
        Device {
            port: "1-4".into(),
            serial: Some("8f1c2d3e".into()),
            vendor,
            maker: maker.into(),
            product: product.into(),
            interfaces: interfaces.iter().map(|(kind, name)| Interface { kind: *kind, name: (*name).into(), usable: true }).collect(),
        }
    }

    const MTP: ((u8, u8, u8), &str) = ((0xff, 0xff, 0x00), "MTP");
    const ADB: ((u8, u8, u8), &str) = (DEBUGGING, "ADB Interface");

    #[test]
    fn a_phone_is_known_before_debugging_is_on() {
        let phone = device(0x2717, "Xiaomi", "POCO F7", &[MTP]).phone().unwrap();
        assert_eq!((phone.brand, phone.name.as_str(), phone.debugging), (Brand::Xiaomi, "POCO F7", false));
        let phone = device(0x2717, "Xiaomi", "POCO F7", &[MTP, ADB]).phone().unwrap();
        assert!(phone.debugging && phone.driver);
        // One that only charges, with debugging on, offers nothing else.
        assert!(device(0x18d1, "Google", "Pixel 8", &[ADB]).phone().unwrap().debugging);
    }

    #[test]
    fn a_phone_that_says_its_chip_is_called_by_its_maker() {
        assert_eq!(name("Xiaomi", "SM8550-MTP _SN:8F1C2D3E", Brand::Xiaomi), "Xiaomi phone");
        assert_eq!(name("SAMSUNG", "SAMSUNG_Android", Brand::Samsung), "Samsung phone");
        assert_eq!(name("Fairphone", "", Brand::Other), "Fairphone phone");
        assert_eq!(name("", "", Brand::Other), "phone");
        assert_eq!(name("Google", "Pixel 8 Pro", Brand::Google), "Pixel 8 Pro");
    }

    #[test]
    fn code_names_are_not_shown_to_people() {
        for known in ["POCO F7", "Redmi Note 13 Pro+ 5G", "Galaxy A54 5G", "HUAWEI P30", "motorola edge 50", "moto g84 5G", "realme GT 6", "OnePlus 12", "Nokia 8.3 5G", "Anna’s A54"] {
            assert!(is_a_name(known), "{known}");
        }
        for code in ["SM-A546B", "25053PC47G", "CPH2581", "RMX3851", "ELE-L29", "XT2321-3", "XQ-DQ54", "V2318", "alioth", "sdk_gphone64_x86_64", "sdk gphone64 x86 64", "SAMSUNG_Android", "SM8550-MTP", "null", "vivo", "MTP", ""] {
            assert!(!is_a_name(code), "{code}");
        }
        assert_eq!(name("Google", "sdk_gphone64_x86_64", Brand::Google), "Google phone");
        assert_eq!(name("vivo", "vivo", Brand::Vivo), "vivo phone");
    }

    #[test]
    fn the_makers_own_name_counts_before_the_number_it_uses() {
        // Realme's phones carry OPPO's number, and many makers' carry Google's.
        assert_eq!(device(0x22d9, "realme", "realme GT 6", &[MTP]).phone().unwrap().brand, Brand::Realme);
        assert_eq!(device(0x18d1, "Xiaomi", "Redmi Note 13", &[MTP]).phone().unwrap().brand, Brand::Xiaomi);
        assert_eq!(device(0x18d1, "Nothing", "Phone (2)", &[MTP]).phone().unwrap().brand, Brand::Other);
        assert_eq!(device(0x12d1, "", "", &[MTP]).phone().unwrap().brand, Brand::Huawei);
    }

    #[test]
    fn other_things_are_not_taken_for_phones() {
        let pictures = (PICTURES, "");
        assert!(device(0x05ac, "Apple Inc.", "iPhone", &[pictures]).phone().is_none());
        assert!(device(0x04a9, "Canon Inc.", "Canon Digital Camera", &[pictures]).phone().is_none());
        assert!(device(0x2672, "GoPro", "HERO12", &[MTP]).phone().is_none());
        // Samsung's disks have its phones' number.
        assert!(device(0x04e8, "Samsung", "PSSD T7", &[((0x08, 0x06, 0x50), "")]).phone().is_none());
        assert!(device(0x04e8, "SAMSUNG", "SAMSUNG_Android", &[pictures]).phone().is_some());
    }
}
