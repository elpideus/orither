//! KDE's own view of the monitor, through `kscreen-doctor`, which Plasma installs.
//!
//! KWin makes a virtual output with one resolution, the size its consumer asked for, and
//! never tells the consumer when the person changes it: it keeps the stream at the size
//! negotiated and draws the output into it, so a monitor turned upright, or set to another
//! resolution, fills only part of the picture. Orither notices the change through libei
//! (KWin replaces its device), asks `kscreen-doctor` for the output's mode and rotation,
//! and captures again at that size ([`pixel_size`]).
//!
//! KWin's virtual outputs take custom modes, so the monitor also gets a few resolutions of
//! the phone's shape, smaller than its own, to pick from in the display settings ([`offer`]).

use std::{
    env,
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

const DOCTOR: &str = "kscreen-doctor";
/// What `kscreen-doctor` keeps of Orither's environment: who and where it runs. An AppImage's
/// library and plugin paths would load the wrong Qt into it.
const KEPT: [&str; 13] = [
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "XDG_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_CURRENT_DESKTOP",
    "DBUS_SESSION_BUS_ADDRESS",
    "WAYLAND_DISPLAY",
    "DISPLAY",
];
const WITHIN: Duration = Duration::from_secs(5);
/// The virtual output's own refresh rate, in millihertz, which its custom modes share.
const REFRESH: u32 = 60_000;
/// The resolutions offered, as parts of the phone's own.
const SMALLER: [f64; 3] = [0.8, 2.0 / 3.0, 0.5];
/// KWin streams nothing smaller.
const SMALLEST: u32 = 200;
/// Sizes in pixels, width by height.
type Sizes = Vec<(u32, u32)>;
/// How long KWin may take to resize the output to the first pictures.
const SETTLES_WITHIN: Duration = Duration::from_secs(3);

/// Runs `kscreen-doctor` and returns what it printed, or nothing if it is not there, failed
/// or took too long.
fn doctor(args: &[String]) -> Option<String> {
    let mut command = Command::new(DOCTOR);
    command.env_clear();
    for name in KEPT {
        if let Some(value) = env::var_os(name) {
            command.env(name, value);
        }
    }
    command.env("PATH", "/usr/local/bin:/usr/bin:/bin").args(args);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = command.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reading = thread::spawn(move || {
        let mut text = String::new();
        let _ = out.read_to_string(&mut text);
        text
    });
    let until = Instant::now() + WITHIN;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < until => thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                tracing::debug!("{DOCTOR} {args:?} did not answer");
                return None;
            }
        }
    };
    let text = reading.join().ok()?;
    status.success().then_some(text)
}

/// The output named `name` in `kscreen-doctor -j`'s answer.
fn output<'a>(config: &'a Value, name: &str) -> Option<&'a Value> {
    config["outputs"].as_array()?.iter().find(|output| output["name"].as_str() == Some(name))
}

/// The output's current mode, as it stands, unturned.
fn mode_size(output: &Value) -> Option<(u32, u32)> {
    let current = &output["currentModeId"];
    let mode = output["modes"].as_array()?.iter().find(|mode| mode["id"] == *current)?;
    let side = |name: &str| mode["size"][name].as_u64().and_then(|side| u32::try_from(side).ok());
    Some((side("width")?, side("height")?))
}

/// The pictures' size for the output in `config`: its mode, turned as the output is
/// (kscreen's rotations: 1 none, 2 left, 4 upside down, 8 right).
fn pixel_size_in(config: &Value, name: &str) -> Option<(u32, u32)> {
    let output = output(config, name)?;
    let (width, height) = mode_size(output)?;
    let turned = matches!(output["rotation"].as_u64(), Some(2 | 8));
    Some(if turned { (height, width) } else { (width, height) })
}

/// The size of pictures of the output named `name`, as the person set it up: its resolution,
/// upright when they turned it. None away from KDE.
pub fn pixel_size(name: &str) -> Option<(u32, u32)> {
    pixel_size_in(&config()?, name)
}

fn config() -> Option<Value> {
    serde_json::from_str(&doctor(&["-j".into()])?).ok()
}

/// The resolutions of the phone's shape offered next to its own: smaller, both sides
/// multiples of 8.
fn smaller((width, height): (u32, u32)) -> Vec<(u32, u32)> {
    let mut sizes: Vec<(u32, u32)> = Vec::new();
    for part in SMALLER {
        let side = |pixels: u32| (f64::from(pixels) * part) as u32 / 8 * 8;
        let size = (side(width), side(height));
        if size.0.min(size.1) >= SMALLEST && size != (width, height) && !sizes.contains(&size) {
            sizes.push(size);
        }
    }
    sizes
}

/// A custom mode as `kscreen-doctor -o` lists it: size, refresh in millihertz, and whether
/// it has reduced blanking.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Custom {
    width: u32,
    height: u32,
    refresh: u32,
    reduced: bool,
}

/// The custom modes `kscreen-doctor -o` lists for output `id`, such as `0: 1920x864@60.00`
/// under `Custom modes:`.
fn customs(listing: &str, id: u64) -> Vec<Custom> {
    let mut modes = Vec::new();
    let mut ours = false;
    let mut listed = false;
    for line in listing.lines() {
        // Colours, when it thinks it writes to a terminal.
        let line: String = strip_colours(line);
        if let Some(rest) = line.strip_prefix("Output: ") {
            ours = rest.split_whitespace().next() == Some(&id.to_string());
            listed = false;
            continue;
        }
        if !ours {
            continue;
        }
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Custom modes:") {
            listed = rest.trim().is_empty();
            continue;
        }
        if !listed {
            continue;
        }
        let Some((_, mode)) = trimmed.split_once(": ") else {
            listed = false;
            continue;
        };
        let parsed = (|| {
            let (size, rest) = mode.split_once('@')?;
            let (width, height) = size.split_once('x')?;
            let refresh: f64 = rest.split_whitespace().next()?.parse().ok()?;
            Some(Custom {
                width: width.parse().ok()?,
                height: height.parse().ok()?,
                refresh: (refresh * 1000.0).round() as u32,
                reduced: rest.contains("reduced"),
            })
        })();
        match parsed {
            Some(custom) => modes.push(custom),
            None => listed = false,
        }
    }
    modes
}

fn strip_colours(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // Up to the letter that ends the escape.
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// What to tell `kscreen-doctor` so that output `id` lists `wanted` and keeps the person's
/// own custom modes, but none of `ours` that is not wanted: all of them removed first, in a
/// run of its own, then added. KWin drops custom modes from the list when its consumer
/// resizes the output, and a list set again unchanged would not bring them back.
fn commands(id: u64, existing: &[Custom], wanted: &[(u32, u32)], ours: &[(u32, u32)]) -> (Vec<String>, Vec<String>) {
    let remove = (0..existing.len()).rev().map(|index| format!("output.{id}.removeCustomMode.{index}")).collect();
    let mut keep: Vec<Custom> = existing.iter().copied().filter(|custom| !ours.contains(&(custom.width, custom.height))).collect();
    keep.extend(wanted.iter().map(|&(width, height)| Custom { width, height, refresh: REFRESH, reduced: false }));
    (remove, add(id, &keep))
}

/// The resolutions to give the output, and all of Orither's, to replace: smaller ones of the
/// shape of the phone's own, which is the output's own mode once KWin resized it to the pictures.
fn resolutions(native: (u32, u32)) -> (Sizes, Sizes) {
    let wanted = smaller(native);
    let mut ours = vec![native];
    ours.extend(&wanted);
    (wanted, ours)
}

/// The sizes of the output's modes, and of those KWin prefers, which after a resize is the
/// size the consumer asked for.
fn listed(output: &Value) -> (Sizes, Sizes) {
    let modes = output["modes"].as_array().map(Vec::as_slice).unwrap_or_default();
    let size = |mode: &Value| {
        let side = |name: &str| mode["size"][name].as_u64().and_then(|side| u32::try_from(side).ok());
        Some((side("width")?, side("height")?))
    };
    let preferred = output["preferredModes"].as_array().map(Vec::as_slice).unwrap_or_default();
    let all = modes.iter().filter_map(size).collect();
    let favourite = modes.iter().filter(|mode| preferred.contains(&mode["id"])).filter_map(size).collect();
    (all, favourite)
}

/// What to tell `kscreen-doctor` so that output `id` lists `wanted`, given what it lists now and
/// its custom modes: nothing when all are there; the missing ones added when none of them is a
/// custom mode already, which leaves the mode in use alone; otherwise all custom modes removed,
/// in a run of their own, and added again. KWin drops custom modes from its list when its
/// consumer resizes the output (though it brings back those it remembers), and a list set again
/// unchanged would not bring them back.
fn changes(id: u64, listed: &[(u32, u32)], existing: &[Custom], wanted: &[(u32, u32)], ours: &[(u32, u32)]) -> (Vec<String>, Vec<String>) {
    let missing: Vec<(u32, u32)> = wanted.iter().copied().filter(|size| !listed.contains(size)).collect();
    if missing.is_empty() {
        return (Vec::new(), Vec::new());
    }
    if missing.iter().all(|size| !existing.iter().any(|custom| (custom.width, custom.height) == *size)) {
        let fresh: Vec<Custom> = missing.iter().map(|&(width, height)| Custom { width, height, refresh: REFRESH, reduced: false }).collect();
        return (Vec::new(), add(id, &fresh));
    }
    commands(id, existing, wanted, ours)
}

fn add(id: u64, modes: &[Custom]) -> Vec<String> {
    modes
        .iter()
        .map(|custom| {
            let blanking = if custom.reduced { "reduced" } else { "full" };
            format!("output.{id}.addCustomMode.{}.{}.{}.{blanking}", custom.width, custom.height, custom.refresh)
        })
        .collect()
}

/// Gives the monitor the smaller resolutions of the shape of the phone's `native` size, to pick
/// in the display settings, once its first pictures started at that size. Waits until KWin
/// resized the output to them, as `kscreen-doctor` may tell of the size before, then says so
/// with `ready`. KWin then puts back by itself the resolution the person chose last time, if
/// any, which the monitor follows like any change. Away from KDE it only says it is ready.
pub fn offer(name: &str, native: (u32, u32), ready: impl FnOnce()) {
    let until = Instant::now() + SETTLES_WITHIN;
    let found = loop {
        let Some(found) = config().and_then(|now| output(&now, name).cloned()) else { return ready() };
        if listed(&found).1.contains(&native) || Instant::now() >= until {
            break found;
        }
        thread::sleep(Duration::from_millis(50));
    };
    let Some(id) = found["id"].as_u64() else { return ready() };
    let existing = doctor(&["-o".into()]).map(|listing| customs(&listing, id)).unwrap_or_default();
    let (wanted, ours) = resolutions(native);
    let (remove, add) = changes(id, &listed(&found).0, &existing, &wanted, &ours);
    if !remove.is_empty() {
        doctor(&remove);
    }
    if !add.is_empty() && doctor(&add).is_none() {
        tracing::debug!("the monitor's other resolutions were not taken");
    }
    ready();
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_turned_output_is_captured_upright() {
        let config = json!({ "outputs": [
            { "id": 1, "name": "DP-2", "rotation": 1, "currentModeId": "2", "modes": [{ "id": "2", "size": { "width": 3440, "height": 1440 } }] },
            { "id": 3, "name": "Virtual-orither", "rotation": 2, "currentModeId": "7",
              "modes": [{ "id": "6", "size": { "width": 2400, "height": 1080 } }, { "id": "7", "size": { "width": 1920, "height": 864 } }] },
        ]});
        assert_eq!(pixel_size_in(&config, "Virtual-orither"), Some((864, 1920)));
        assert_eq!(pixel_size_in(&config, "DP-2"), Some((3440, 1440)));
        assert_eq!(pixel_size_in(&config, "HDMI-1"), None);
    }

    #[test]
    fn smaller_resolutions_keep_the_shape() {
        assert_eq!(smaller((2400, 1080)), [(1920, 864), (1600, 720), (1200, 536)]);
        assert_eq!(smaller((2560, 1600)), [(2048, 1280), (1704, 1064), (1280, 800)]);
        // None below what KWin streams.
        assert_eq!(smaller((480, 320)), [(384, 256), (320, 208)]);
    }

    #[test]
    fn reads_the_custom_modes_of_one_output() {
        let listing = "Output: 1 DP-2 edd9\n\tenabled\n\tCustom modes: None\n\tGeometry: 0,0 3440x1440\n\
                       Output: 4 Virtual-orither 5c1e\n\tenabled\n\t\u{1b}[01;32mCustom modes:\u{1b}[0m\n\t\t0: 1920x864@60.00\n\t\t1: 1366x768@59.95 (reduced blanking)\n\tGeometry: 3440,0 1200x540\n";
        assert_eq!(
            customs(listing, 4),
            [Custom { width: 1920, height: 864, refresh: 60_000, reduced: false }, Custom { width: 1366, height: 768, refresh: 59_950, reduced: true }]
        );
        assert_eq!(customs(listing, 1), []);
    }

    #[test]
    fn only_missing_resolutions_are_added() {
        let (wanted, ours) = resolutions((1080, 2400));
        let custom = |width, height| Custom { width, height, refresh: 59_940, reduced: false };
        // A new monitor: all of them, added, nothing removed.
        let (remove, add) = changes(4, &[(1080, 2400)], &[], &wanted, &ours);
        assert!(remove.is_empty());
        assert_eq!(add, ["output.4.addCustomMode.864.1920.60000.full", "output.4.addCustomMode.720.1600.60000.full", "output.4.addCustomMode.536.1200.60000.full"]);
        // KWin brought them back as it remembered them: nothing to do, the person's choice in use.
        let listed = [(1080, 2400), (864, 1920), (720, 1600), (536, 1200)];
        let existing = [custom(864, 1920), custom(720, 1600), custom(536, 1200)];
        assert_eq!(changes(4, &listed, &existing, &wanted, &ours), (Vec::new(), Vec::new()));
        // Custom modes KWin no longer lists: set again, after a run that removes them.
        let (remove, add) = changes(4, &[(1080, 2400)], &existing, &wanted, &ours);
        assert_eq!(remove.len(), 3);
        assert_eq!(add.len(), 3);
    }

    #[test]
    fn the_phones_own_size_is_its_own_mode_and_the_rest_are_added() {
        let (wanted, ours) = resolutions((2560, 1176));
        assert_eq!(wanted, smaller((2560, 1176)));
        // A custom mode of the phone's own size, left from before, goes: it would show twice.
        assert_eq!(ours[0], (2560, 1176));
        assert_eq!(&ours[1..], wanted);
    }

    #[test]
    fn the_persons_own_modes_stay() {
        let theirs = Custom { width: 1366, height: 768, refresh: 59_950, reduced: true };
        let ours = Custom { width: 1920, height: 864, refresh: 60_000, reduced: false };
        let (remove, add) = commands(4, &[ours, theirs], &[(1920, 864), (1600, 720)], &[(2400, 1080), (1920, 864), (1600, 720)]);
        assert_eq!(remove, ["output.4.removeCustomMode.1", "output.4.removeCustomMode.0"]);
        assert_eq!(
            add,
            [
                "output.4.addCustomMode.1366.768.59950.reduced",
                "output.4.addCustomMode.1920.864.60000.full",
                "output.4.addCustomMode.1600.720.60000.full",
            ]
        );
    }
}
