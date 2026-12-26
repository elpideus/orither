//! What this computer is, for the phones linked with it: its maker, its model, its form and its
//! system. It comes from what the firmware says to every program; its serial numbers are not read.

#[cfg(target_os = "linux")]
use std::{fs, path::Path};

use anyhow::Result;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Form {
    Desktop,
    Laptop,
    Mini,
    AllInOne,
    Tablet,
    Virtual,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct About {
    /// "Dell", or empty where the computer does not say, as one that was built at home.
    maker: String,
    /// "XPS 13 9310", without its maker's name in front.
    model: String,
    form: Form,
    /// "Ubuntu 26.04".
    system: String,
    /// Which system that is, in one word: "ubuntu", "windows".
    distribution: String,
}

pub fn about() -> Result<About> {
    #[cfg(target_os = "linux")]
    return Ok(linux(Path::new("/")));
    #[cfg(windows)]
    return windows();
}

/// What the firmware says, as DMI calls it. Whatever it leaves out is empty.
#[derive(Debug, Default, PartialEq)]
struct Firmware {
    maker: String,
    product: String,
    version: String,
    family: String,
    board: String,
    /// The number of its chassis' type, in the order of SMBIOS.
    chassis: u8,
}

/// What people who built a computer left where its name belongs.
const NOTHING: [&str; 20] = [
    "to be filled by o.e.m.", "to be filled by oem", "default string", "system manufacturer", "system product name", "system version", "system name", "not specified",
    "not applicable", "not available", "unknown", "undefined", "none", "null", "n/a", "na", "o.e.m.", "oem", "invalid", "type1productconfigid",
];

/// A value that says something, or empty.
fn said(value: &str) -> String {
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let empty = !value.chars().any(char::is_alphanumeric) || value.chars().all(|c| "0xX. -".contains(c)) || NOTHING.contains(&value.to_lowercase().as_str());
    if empty { String::new() } else { value }
}

/// Makers by what their firmware calls them, and as people write them.
const MAKERS: [(&str, &str); 38] = [
    ("dell", "Dell"),
    ("alienware", "Alienware"),
    ("hewlett", "HP"),
    ("hp", "HP"),
    ("lenovo", "Lenovo"),
    ("asus", "ASUS"),
    ("acer", "Acer"),
    ("gateway", "Gateway"),
    ("micro-star", "MSI"),
    ("msi", "MSI"),
    ("apple", "Apple"),
    ("framework", "Framework"),
    ("razer", "Razer"),
    ("system76", "System76"),
    ("tuxedo", "TUXEDO"),
    ("toshiba", "Toshiba"),
    ("dynabook", "Dynabook"),
    ("fujitsu", "Fujitsu"),
    ("panasonic", "Panasonic"),
    ("raspberry", "Raspberry Pi"),
    ("intel", "Intel"),
    ("samsung", "Samsung"),
    ("huawei", "Huawei"),
    ("honor", "Honor"),
    ("xiaomi", "Xiaomi"),
    ("timi", "Xiaomi"),
    ("google", "Google"),
    ("lg", "LG"),
    ("sony", "Sony"),
    ("valve", "Valve"),
    ("microsoft", "Microsoft"),
    ("gigabyte", "Gigabyte"),
    ("asrock", "ASRock"),
    ("azw", "Beelink"),
    ("beelink", "Beelink"),
    ("micro computer", "Minisforum"),
    ("schenker", "Schenker"),
    ("medion", "Medion"),
];

/// Words that belong to a company and not to its name.
const COMPANY: [&str; 17] = ["inc", "inc.", "incorporated", "corp", "corp.", "corporation", "co.", "co.,", "ltd", "ltd.", "limited", "gmbh", "llc", "s.a.", "ag", "computer", "electronics"];

/// "Dell Inc." is Dell, and "ASUSTeK COMPUTER INC." is ASUS.
fn maker(raw: &str) -> String {
    let raw = said(raw);
    let lower = raw.to_lowercase();
    // The word has to end there: HP is not in "Hphone", and LG is not in "Lgames".
    let begins = |known: &str| lower.strip_prefix(known).is_some_and(|rest| known.len() > 3 || !rest.starts_with(char::is_alphanumeric));
    if let Some((_, name)) = MAKERS.iter().find(|(known, _)| begins(known)) {
        return (*name).to_owned();
    }
    let mut words: Vec<&str> = raw.split([' ', ',']).filter(|word| !word.is_empty()).collect();
    while words.len() > 1 && words.last().is_some_and(|word| COMPANY.contains(&word.to_lowercase().as_str())) {
        words.pop();
    }
    words.join(" ")
}

/// Whom a virtual machine names, in any of what its firmware says.
const VIRTUAL: [&str; 12] = ["qemu", "kvm", "virtualbox", "innotek", "vmware", "virtual machine", "parallels", "xen", "bochs", "bhyve", "amazon ec2", "google compute engine"];
/// Those who sell boards to people who build their own.
const BOARDS: [&str; 6] = ["ASUS", "Gigabyte", "MSI", "ASRock", "Biostar", "NZXT"];

impl Firmware {
    fn form(&self, battery: bool) -> Form {
        let all = format!("{} {} {} {}", self.maker, self.product, self.version, self.family).to_lowercase();
        if VIRTUAL.iter().any(|known| all.contains(known)) {
            return Form::Virtual;
        }
        // Apple's say 9 on every kind.
        if all.contains("macmini") || all.contains("mac mini") || all.contains("raspberry pi") {
            return Form::Mini;
        }
        if all.contains("imac") {
            return Form::AllInOne;
        }
        match self.chassis {
            8..=10 | 12 | 14 | 31 => Form::Laptop,
            11 | 30 | 32 => Form::Tablet,
            13 => Form::AllInOne,
            35 | 36 => Form::Mini,
            _ if battery => Form::Laptop,
            _ => Form::Desktop,
        }
    }

    /// Its maker and what they sell it as.
    fn name(&self, form: Form) -> (String, String) {
        let maker = maker(&self.maker);
        if form == Form::Virtual {
            let all = format!("{} {}", self.maker, self.product).to_lowercase();
            let host = [("virtualbox", "VirtualBox"), ("innotek", "VirtualBox"), ("vmware", "VMware"), ("parallels", "Parallels"), ("microsoft", "Hyper-V"), ("qemu", "QEMU"), ("kvm", "QEMU")];
            let host = host.iter().find(|(known, _)| all.contains(known)).map_or(maker, |(_, name)| (*name).to_owned());
            return (host, String::new());
        }
        let [product, version, family, board] = [&self.product, &self.version, &self.family, &self.board].map(|value| said(value));
        // A computer built at home says what its board is, which is not what it is.
        let built = form == Form::Desktop && BOARDS.contains(&maker.as_str()) && (product.is_empty() || product.starts_with("MS-") || product.eq_ignore_ascii_case(&board));
        if built {
            return Default::default();
        }
        let model = match maker.as_str() {
            // There the product is a number, and the version is the name.
            "Lenovo" => [version, family, product].into_iter().find(|name| name.contains(' ')).unwrap_or_default(),
            "Apple" => apple(&product),
            _ => product,
        };
        let model = without(&maker, &model);
        (maker, model)
    }
}

/// "MacBookPro16,1" is a MacBook Pro.
fn apple(product: &str) -> String {
    let name = product.split(|c: char| c.is_ascii_digit()).next().unwrap_or_default();
    match name {
        "MacBookPro" => "MacBook Pro".into(),
        "MacBookAir" => "MacBook Air".into(),
        "Macmini" => "Mac mini".into(),
        "MacPro" => "Mac Pro".into(),
        "iMacPro" => "iMac Pro".into(),
        "MacBook" | "iMac" => name.into(),
        _ => product.into(),
    }
}

/// "HP EliteBook 840 G8 Notebook PC" without what its maker's name and its form say already.
fn without(maker: &str, model: &str) -> String {
    let begins = model.get(..maker.len()).is_some_and(|start| start.eq_ignore_ascii_case(maker)) && model[maker.len()..].starts_with(' ');
    let rest = if begins && !maker.is_empty() { model[maker.len()..].trim() } else { model };
    let rest = ["Notebook PC", "Desktop PC", "Laptop PC"].iter().find_map(|end| rest.strip_suffix(end)).unwrap_or(rest).trim();
    rest.chars().take(super::LONGEST).collect()
}

/// What a Linux system is called, with its number where it has one, and in one word. `release` is
/// `/etc/os-release`: a `KEY="value"` on each line.
#[cfg(any(target_os = "linux", test))]
fn system(release: &str) -> (String, String) {
    let of = |key: &str| {
        let value = release.lines().find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='));
        value.unwrap_or_default().trim_matches(['"', '\'']).trim()
    };
    let name = [of("NAME"), "Linux"].into_iter().find(|name| !name.is_empty()).unwrap_or_default();
    // Some that have no numbers give the day they were built.
    let number = Some(of("VERSION_ID")).filter(|number| !number.is_empty() && number.len() <= 6 && !number.starts_with("20"));
    let id = [of("ID"), "linux"].into_iter().find(|id| !id.is_empty()).unwrap_or_default();
    (number.map_or_else(|| name.to_owned(), |number| format!("{name} {number}")), id.to_lowercase())
}

/// What the system at `root` says.
#[cfg(target_os = "linux")]
fn linux(root: &Path) -> About {
    let read = |path: &str| fs::read(root.join(path)).map(|bytes| String::from_utf8_lossy(&bytes).trim_matches(['\0', '\n', ' ']).to_owned()).unwrap_or_default();
    let dmi = |name: &str| read(&format!("sys/class/dmi/id/{name}"));
    // A Chromebook's Linux is a machine inside it, which knows nothing of the one it runs on.
    if root.join("dev/.cros_milestone").exists() {
        return About { maker: String::new(), model: String::new(), form: Form::Laptop, system: "ChromeOS".into(), distribution: "chromeos".into() };
    }
    let mut firmware = Firmware {
        maker: dmi("sys_vendor"),
        product: dmi("product_name"),
        version: dmi("product_version"),
        family: dmi("product_family"),
        board: dmi("board_name"),
        chassis: dmi("chassis_type").parse().unwrap_or_default(),
    };
    if firmware.maker.is_empty() && firmware.product.is_empty() {
        // Boards without DMI, as the Raspberry Pi and Apple's own, say both in one line.
        let model = read("sys/firmware/devicetree/base/model");
        let model = model.split(" Rev ").next().unwrap_or_default();
        firmware.product = model.to_owned();
        firmware.maker = model.to_owned();
        let known = maker(model);
        if known == model {
            firmware.maker.clear();
        }
    }
    let battery = fs::read_dir(root.join("sys/class/power_supply")).into_iter().flatten().flatten().any(|entry| entry.file_name().to_string_lossy().starts_with("BAT"));
    let release = Some(read("etc/os-release")).filter(|text| !text.is_empty()).unwrap_or_else(|| read("usr/lib/os-release"));
    let form = firmware.form(battery);
    let (maker, model) = firmware.name(form);
    let (system, distribution) = system(&release);
    About { maker, model, form, system, distribution }
}

/// The tables of SMBIOS, as Windows gives them to every program: `DSP0134`, chapters 6 and 7.
#[cfg(any(windows, test))]
fn smbios(tables: &[u8]) -> Firmware {
    let mut firmware = Firmware::default();
    let mut rest = tables;
    // Each one: what it is, how long its fixed part is, a handle of two bytes, that part, and then its
    // words, each ended by a zero, with one more after the last.
    while let [kind, length, ..] = *rest {
        let Some((fixed, words)) = rest.split_at_checked(usize::from(length).max(4)) else { break };
        let end = words.windows(2).position(|two| two == [0, 0]).unwrap_or(words.len());
        let word = |at: usize| -> String {
            let number = fixed.get(at).copied().map_or(0, usize::from);
            let word = number.checked_sub(1).and_then(|before| words[..end].split(|byte| *byte == 0).nth(before));
            word.map(|word| String::from_utf8_lossy(word).trim().to_owned()).unwrap_or_default()
        };
        match kind {
            // The word at 7 is the serial number, and stays there.
            1 if firmware.product.is_empty() => {
                (firmware.maker, firmware.product, firmware.version) = (word(4), word(5), word(6));
                firmware.family = word(0x1a);
            }
            2 if firmware.board.is_empty() => firmware.board = word(5),
            // The highest bit says whether it has a lock.
            3 if firmware.chassis == 0 => firmware.chassis = fixed.get(5).copied().unwrap_or_default() & 0x7f,
            127 => break,
            _ => {}
        }
        rest = words.get(end + 2..).unwrap_or_default();
    }
    firmware
}

#[cfg(windows)]
fn windows() -> Result<About> {
    use anyhow::ensure;
    use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, RSMB};

    // SAFETY: with no buffer it only says how large one has to be, and with one it writes no more than that.
    let table = unsafe {
        let mut table = vec![0; GetSystemFirmwareTable(RSMB, 0, None) as usize];
        let written = GetSystemFirmwareTable(RSMB, 0, Some(&mut table)) as usize;
        ensure!(written <= table.len(), "the firmware's table grew");
        table.truncate(written);
        table
    };
    // Eight bytes of its own come first.
    let firmware = smbios(table.get(8..).unwrap_or_default());
    let form = firmware.form(false);
    let (maker, model) = firmware.name(form);
    let build = winreg::HKLM.open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").and_then(|key| key.get_value::<String, _>("CurrentBuildNumber"));
    // Windows 11 still calls itself 10 there.
    let eleven = build.ok().and_then(|build| build.parse::<u32>().ok()).is_none_or(|build| build >= 22_000);
    Ok(About { maker, model, form, system: if eleven { "Windows 11" } else { "Windows 10" }.into(), distribution: "windows".into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn firmware(maker: &str, product: &str, version: &str, board: &str, chassis: u8) -> Firmware {
        Firmware { maker: maker.into(), product: product.into(), version: version.into(), board: board.into(), chassis, ..Firmware::default() }
    }

    /// Its maker, its model and its form, as a phone gets them.
    fn read(firmware: &Firmware) -> (String, String, Form) {
        let form = firmware.form(false);
        let (maker, model) = firmware.name(form);
        (maker, model, form)
    }

    fn is(firmware: Firmware, maker: &str, model: &str, form: Form) {
        assert_eq!(read(&firmware), (maker.to_owned(), model.to_owned(), form), "{firmware:?}");
    }

    #[test]
    fn computers_are_called_what_people_call_them() {
        is(firmware("Dell Inc.", "XPS 13 9310", "", "0MRT12", 10), "Dell", "XPS 13 9310", Form::Laptop);
        is(firmware("LENOVO", "20XW00ABUS", "ThinkPad X1 Carbon Gen 9", "20XW00ABUS", 10), "Lenovo", "ThinkPad X1 Carbon Gen 9", Form::Laptop);
        is(firmware("HP", "HP EliteBook 840 G8 Notebook PC", "", "880D", 10), "HP", "EliteBook 840 G8", Form::Laptop);
        is(firmware("Hewlett-Packard", "HP EliteDesk 800 G1 SFF", "", "1998", 4), "HP", "EliteDesk 800 G1 SFF", Form::Desktop);
        is(firmware("ASUSTeK COMPUTER INC.", "ASUS TUF Gaming A15 FA507NV", "1.0", "FA507NV", 10), "ASUS", "TUF Gaming A15 FA507NV", Form::Laptop);
        is(firmware("Apple Inc.", "MacBookPro16,1", "1.0", "Mac-E1008331FDC96864", 9), "Apple", "MacBook Pro", Form::Laptop);
        is(firmware("Apple Inc.", "Macmini8,1", "1.0", "Mac-7BA5B2DFE22DDD8C", 9), "Apple", "Mac mini", Form::Mini);
        is(firmware("Apple Inc.", "iMac19,1", "1.0", "", 9), "Apple", "iMac", Form::AllInOne);
        is(firmware("Framework", "Laptop 13 (AMD Ryzen 7040Series)", "A5", "FRANMDCP05", 10), "Framework", "Laptop 13 (AMD Ryzen 7040Series)", Form::Laptop);
        is(firmware("Microsoft Corporation", "Surface Pro 9", "", "Surface Pro 9", 32), "Microsoft", "Surface Pro 9", Form::Tablet);
        is(firmware("AZW", "SER5", "", "SER5", 35), "Beelink", "SER5", Form::Mini);
        // A maker nobody here has heard of keeps its name, without its company's form.
        is(firmware("Slimbook Computer Co., Ltd.", "PROX14", "", "", 10), "Slimbook", "PROX14", Form::Laptop);
    }

    #[test]
    fn a_computer_built_at_home_has_no_maker() {
        let nameless = [
            firmware("To Be Filled By O.E.M.", "To Be Filled By O.E.M.", "To Be Filled By O.E.M.", "B450M Pro4", 3),
            firmware("ASUS", "System Product Name", "System Version", "ROG STRIX B550-F GAMING", 3),
            firmware("System manufacturer", "System Product Name", "System Version", "PRIME Z390-A", 3),
            firmware("Gigabyte Technology Co., Ltd.", "B550 AORUS ELITE", "Default string", "B550 AORUS ELITE", 3),
            firmware("Micro-Star International Co., Ltd.", "MS-7C91", "2.0", "MAG B550 TOMAHAWK (MS-7C91)", 3),
            firmware("Default string", "Default string", "Default string", "Default string", 3),
            firmware("", "", "", "", 0),
            firmware("UNKNOWN", "0000000000", " . ", "", 2),
        ];
        for one in nameless {
            is(one, "", "", Form::Desktop);
        }
        // One of the same makers', ready built, keeps its name.
        is(firmware("ASUSTeK COMPUTER INC.", "ROG Strix G15DK_G15DK", "", "G15DK", 3), "ASUS", "ROG Strix G15DK_G15DK", Form::Desktop);
    }

    #[test]
    fn a_virtual_machine_says_what_runs_it() {
        is(firmware("QEMU", "Standard PC (Q35 + ICH9, 2009)", "pc-q35-9.2", "", 1), "QEMU", "", Form::Virtual);
        is(firmware("innotek GmbH", "VirtualBox", "1.2", "VirtualBox", 1), "VirtualBox", "", Form::Virtual);
        is(firmware("VMware, Inc.", "VMware20,1", "None", "440BX Desktop Reference Platform", 1), "VMware", "", Form::Virtual);
        is(firmware("Microsoft Corporation", "Virtual Machine", "Hyper-V UEFI Release v4.1", "Virtual Machine", 3), "Hyper-V", "", Form::Virtual);
        is(firmware("Red Hat", "KVM", "RHEL-9.4.0 PC", "RHEL", 1), "QEMU", "", Form::Virtual);
    }

    #[test]
    fn a_form_the_firmware_does_not_say_comes_from_a_battery() {
        assert_eq!(firmware("Notebook", "NH5xAx", "", "", 0).form(true), Form::Laptop);
        assert_eq!(firmware("Notebook", "NH5xAx", "", "", 0).form(false), Form::Desktop);
        // A tower that keeps its mouse's battery apart is no laptop.
        assert_eq!(firmware("", "", "", "", 13).form(true), Form::AllInOne);
    }

    #[test]
    fn a_system_goes_by_its_name_and_number() {
        let read = |text: &str| system(text);
        assert_eq!(read("NAME=\"Ubuntu\"\nVERSION_ID=\"26.04\"\nID=ubuntu\nID_LIKE=debian\n"), ("Ubuntu 26.04".into(), "ubuntu".into()));
        assert_eq!(read("NAME=\"CachyOS Linux\"\nID=cachyos\nID_LIKE=arch\nBUILD_ID=rolling"), ("CachyOS Linux".into(), "cachyos".into()));
        assert_eq!(read("NAME='openSUSE Tumbleweed'\nID=\"opensuse-tumbleweed\"\nVERSION_ID=\"20261220\""), ("openSUSE Tumbleweed".into(), "opensuse-tumbleweed".into()));
        assert_eq!(read(""), ("Linux".into(), "linux".into()));
        assert_eq!(read("no line of it\n=\nNAME="), ("Linux".into(), "linux".into()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_computer_without_dmi_is_read_too() {
        let root = std::env::temp_dir().join(format!("orither-computer-{}", std::process::id()));
        let file = |path: &str, text: &str| {
            fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            fs::write(root.join(path), text).unwrap();
        };
        file("etc/os-release", "NAME=\"Debian GNU/Linux\"\nVERSION_ID=\"13\"\nID=debian\n");
        let nothing = linux(&root);
        assert_eq!((nothing.maker.as_str(), nothing.model.as_str(), nothing.form, nothing.system.as_str()), ("", "", Form::Desktop, "Debian GNU/Linux 13"));
        file("sys/firmware/devicetree/base/model", "Raspberry Pi 5 Model B Rev 1.0\0");
        let pi = linux(&root);
        assert_eq!((pi.maker.as_str(), pi.model.as_str(), pi.form), ("Raspberry Pi", "5 Model B", Form::Mini));
        file("sys/firmware/devicetree/base/model", "Apple MacBook Air (13-inch, M2, 2022)\0");
        file("sys/class/power_supply/BAT0/type", "Battery");
        let air = linux(&root);
        assert_eq!((air.maker.as_str(), air.model.as_str(), air.form), ("Apple", "MacBook Air (13-inch, M2, 2022)", Form::Laptop));
        file("dev/.cros_milestone", "143");
        assert_eq!((linux(&root).form, linux(&root).distribution.as_str()), (Form::Laptop, "chromeos"));
        fs::remove_dir_all(&root).unwrap();
    }

    /// One table as the firmware lays it out.
    fn table(kind: u8, fixed: &[u8], words: &[&str]) -> Vec<u8> {
        let mut bytes = vec![kind, fixed.len() as u8 + 4, 0, 0];
        bytes.extend(fixed);
        for word in words {
            bytes.extend(word.as_bytes());
            bytes.push(0);
        }
        bytes.push(0);
        if words.is_empty() {
            bytes.push(0);
        }
        bytes
    }

    #[test]
    fn the_firmwares_tables_are_read_without_the_serial_number() {
        let mut system = vec![1, 2, 3, 4];
        // The identifier, how it was woken, its number for the shop and its family.
        system.extend([0; 17]);
        system.extend([0, 5]);
        let tables = [
            table(0, &[1, 2, 0, 0xe0, 3], &["LENOVO", "N32ET75W", "03/08/2026"]),
            table(1, &system, &["LENOVO", "20XW00ABUS", "ThinkPad X1 Carbon Gen 9", "PF2ABCDE", "ThinkPad X1"]),
            table(2, &[1, 2, 3, 4], &["LENOVO", "20XW00ABUS", "SDK0J40697", "L1HF11111"]),
            table(3, &[1, 0x80 | 10, 2, 3], &["LENOVO", "None", "PF2ABCDE"]),
            table(17, &[0; 20], &[]),
            table(127, &[], &[]),
        ]
        .concat();
        let read = smbios(&tables);
        assert_eq!(read, Firmware { maker: "LENOVO".into(), product: "20XW00ABUS".into(), version: "ThinkPad X1 Carbon Gen 9".into(), family: "ThinkPad X1".into(), board: "20XW00ABUS".into(), chassis: 10 });
        assert!(!format!("{read:?}").contains("PF2ABCDE"));
        // Cut anywhere, it is read as far as it goes.
        for end in 0..tables.len() {
            smbios(&tables[..end]);
        }
        assert_eq!(smbios(&[]), Firmware::default());
    }
}
