//! Smooth zoom on KDE: a touchpad that is not there, pinched with three fingers.
//!
//! KWin's zoom effect zooms continuously only for a three-finger pinch on a touchpad: it
//! multiplies the zoom by e^(2.5·Δscale) as the fingers spread, with no steps and no
//! animation. The remote desktop portal and libei send no gestures, so Orither makes a touchpad
//! of its own through `/dev/uinput`, which a desktop with Steam's udev rules (and many others)
//! lets the person's programs write, and pinches it as the phone's two fingers pinch
//! ([`Squeeze`]). libinput sees a touchpad like any other, and KWin its pinch. Without
//! `/dev/uinput` the phone zooms in steps, as before.
//!
//! How libinput and KWin 6 read a pinch shapes the fingers' moves:
//! - libinput starts a pinch only once the fingers moved 2 mm, and measures its scale from
//!   there. The fingers make that move at once, a nudge, so none of the phone's pinch is lost
//!   and the scale's 1 is where Orither put it.
//! - KWin settles a pinch's direction at its first step and catches up a step late, so the
//!   first step would count twice: two tiny steps go first.
//! - A pinch that turns back past where it started jumps. The fingers lift there and land
//!   again for a pinch the other way.
//! - A pinch's end unzooms to 1 when the zoom is under 1.15. So the fingers stay down between
//!   the phone's pinches, and lift by themselves only well past that.

use std::{
    f64::consts::PI,
    fs::{File, OpenOptions},
    io::{self, Write},
    mem::size_of,
    os::fd::AsRawFd,
    path::Path,
    time::{Duration, Instant},
};

use dbus::blocking::{Connection, stdintf::org_freedesktop_dbus::Properties};

const UINPUT: &str = "/dev/uinput";
const NAME: &[u8] = b"Orither touchpad";

// From the kernel's input-event-codes.h and uinput.h.
const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const BTN_LEFT: u16 = 0x110;
const BTN_TOOL_FINGER: u16 = 0x145;
const BTN_TOUCH: u16 = 0x14a;
const BTN_TOOL_DOUBLETAP: u16 = 0x14d;
const BTN_TOOL_TRIPLETAP: u16 = 0x14e;
const BTN_TOOL_QUADTAP: u16 = 0x14f;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const INPUT_PROP_POINTER: u16 = 0x00;
const INPUT_PROP_BUTTONPAD: u16 = 0x02;
const BUS_VIRTUAL: u16 = 0x06;

/// A 120 by 80 mm touchpad, 20 units a millimetre.
const WIDTH: i32 = 2400;
const HEIGHT: i32 = 1600;
const RESOLUTION: i32 = 20;
/// The fingers land 15 mm from the middle, and stay within 3 and 38 mm of it.
const RADIUS: f64 = 300.0;
const SMALLEST: f64 = 0.2;
const LARGEST: f64 = 2.5;
const FINGERS: usize = 3;
/// libinput tells a three-finger pinch once two of the fingers moved 2 mm, and takes one that
/// moved 6 mm for a resting thumb: the nudge moves them 3 mm, a fifth of the way to the middle.
const NUDGE: f64 = 0.2;
/// The tiny steps of scale, a unit or two of the touchpad's, that start KWin's pinch.
const SETTLING: [f64; 2] = [0.005, 0.01];

/// KWin zooms by e^(2.5·Δscale): this much scale is one unit of the zoom's natural log.
const SCALE_PER_LN_ZOOM: f64 = 1.0 / 2.5;
/// How much more the screen zooms than the phone's fingers spread, as a power: doubling the
/// gap between them zooms 2.8 times. A phone's trackpad is small, and a pinch on it short.
const GAIN: f64 = 1.5;
/// Fingers that zoomed in lift by themselves only once they zoomed 1.28 times, which leaves
/// a zoom from 1 past KWin's 1.15.
const COUNTED: f64 = 0.1;
/// How long the fingers rest before they lift by themselves.
const REST: Duration = Duration::from_secs(3);
/// KWin takes a new input device up in about 0.6 s, and lists it on D-Bus once it did. Fingers
/// that move before then go nowhere; past this, they move anyway.
const TAKEN_UP_WITHIN: Duration = Duration::from_secs(2);
const LOOK_EVERY: Duration = Duration::from_millis(25);
const KWIN: &str = "org.kde.KWin";
const KWIN_DEVICES: &str = "/org/kde/KWin/InputDevice";
const DEVICE_MANAGER: &str = "org.kde.KWin.InputDeviceManager";

/// What the virtual fingers do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Fingers {
    /// Go down, spread at scale 1.
    Down,
    /// Spread to this scale of where they went down.
    Spread(f64),
    Up,
}

/// Where the virtual fingers are in KWin's pinch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Up,
    /// Down where they landed, to be nudged out (1) or in (-1) unless the pinch says otherwise.
    Landed(f64),
    /// Nudged out or in, which is libinput's scale 1, and this many steps of [`SETTLING`] on.
    Pinching { way: f64, settled: usize },
}

/// The phone's pinches as the virtual fingers' moves.
#[derive(Debug, Default)]
pub(super) struct Squeeze {
    stage: Stage,
    /// The scale for libinput to tell KWin: where the phone's pinches took KWin's.
    level: f64,
    /// The natural log of the phone's ratio as last heard, within its pinch.
    heard: f64,
    /// Whether the phone's fingers are pinching now.
    pinching: bool,
    rested_from: Option<Instant>,
}

impl Squeeze {
    /// The phone's fingers are `ratio` times as far apart as when its pinch started.
    pub(super) fn pinch(&mut self, ratio: f64) -> Vec<Fingers> {
        let heard = ratio.max(f64::MIN_POSITIVE).ln();
        if !self.pinching {
            self.pinching = true;
            self.rested_from = None;
            self.heard = 0.0;
        }
        let change = (heard - self.heard) * GAIN * SCALE_PER_LN_ZOOM;
        self.heard = heard;
        match self.stage {
            Stage::Up if change == 0.0 => Vec::new(),
            Stage::Up => {
                self.stage = Stage::Landed(change.signum());
                self.level = 1.0 + change;
                vec![Fingers::Down]
            }
            Stage::Landed(way) => {
                self.level += change;
                let way = if self.level == 1.0 { way } else { (self.level - 1.0).signum() };
                self.stage = Stage::Pinching { way, settled: 0 };
                vec![Fingers::Spread(1.0 + way * NUDGE)]
            }
            Stage::Pinching { way, settled } => {
                self.level += change;
                if (self.level - 1.0) * way < 0.0 {
                    // Back past where KWin's pinch started: lift, and land for one the other
                    // way, which goes on from here.
                    self.stage = Stage::Landed(-way);
                    return vec![Fingers::Up, Fingers::Down];
                }
                let start = 1.0 + way * NUDGE;
                if let Some(step) = SETTLING.get(settled) {
                    self.stage = Stage::Pinching { way, settled: settled + 1 };
                    return vec![Fingers::Spread(start * (1.0 + way * step))];
                }
                if change == 0.0 {
                    return Vec::new();
                }
                let spread = start * self.level;
                if !(SMALLEST..=LARGEST).contains(&spread) {
                    // No room left: lift, and land for another pinch the same way.
                    self.stage = Stage::Landed(way);
                    self.level = 1.0;
                    return vec![Fingers::Up, Fingers::Down];
                }
                vec![Fingers::Spread(spread)]
            }
        }
    }

    /// The phone's fingers lifted. Its next pinch goes on from here.
    pub(super) fn released(&mut self, now: Instant) {
        self.pinching = false;
        self.rested_from = Some(now);
    }

    /// Lifts fingers that rested long enough, unless KWin would take the zoom back to 1.
    pub(super) fn due(&mut self, now: Instant) -> Option<Fingers> {
        let rested = self.rested_from.is_some_and(|from| now.duration_since(from) >= REST);
        let far = match self.stage {
            Stage::Up => false,
            // No pinch of KWin's yet, or one out, which may unzoom.
            Stage::Landed(_) => true,
            Stage::Pinching { way, .. } => way < 0.0 || self.level - 1.0 >= COUNTED,
        };
        if !(rested && far) {
            return None;
        }
        self.stage = Stage::Up;
        Some(Fingers::Up)
    }

    /// Zooming is over: lift, however far.
    pub(super) fn done(&mut self) -> Option<Fingers> {
        let lift = self.active().then_some(Fingers::Up);
        *self = Self::default();
        lift
    }

    /// Whether the fingers are down, which wants a look now and then.
    pub(super) fn active(&self) -> bool {
        self.stage != Stage::Up
    }
}

/// Whether this desktop lets Orither make a touchpad.
pub(super) fn possible() -> bool {
    OpenOptions::new().write(true).open(UINPUT).is_ok()
}

#[repr(C)]
struct InputId {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

#[repr(C)]
struct UinputSetup {
    id: InputId,
    name: [u8; 80],
    ff_effects_max: u32,
}

#[repr(C)]
struct InputAbsinfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[repr(C)]
struct UinputAbsSetup {
    code: u16,
    absinfo: InputAbsinfo,
}

#[repr(C)]
struct InputEvent {
    time: libc::timeval,
    kind: u16,
    code: u16,
    value: i32,
}

/// `_IOW('U', nr, size)` and `_IO('U', nr)`, as uinput.h defines its requests.
const fn iow(nr: u64, size: usize) -> u64 {
    (1 << 30) | ((size as u64) << 16) | (0x55 << 8) | nr
}
const UI_SET_EVBIT: u64 = iow(100, size_of::<libc::c_int>());
const UI_SET_KEYBIT: u64 = iow(101, size_of::<libc::c_int>());
const UI_SET_ABSBIT: u64 = iow(103, size_of::<libc::c_int>());
const UI_SET_PROPBIT: u64 = iow(110, size_of::<libc::c_int>());
const UI_DEV_SETUP: u64 = iow(3, size_of::<UinputSetup>());
const UI_ABS_SETUP: u64 = iow(4, size_of::<UinputAbsSetup>());
const UI_DEV_CREATE: u64 = (0x55 << 8) | 1;
const UI_DEV_DESTROY: u64 = (0x55 << 8) | 2;
/// `_IOC(_IOC_READ, 'U', 44, len)`: the device's name in sysfs, such as `input31`.
const fn ui_get_sysname(len: usize) -> u64 {
    (2 << 30) | ((len as u64) << 16) | (0x55 << 8) | 44
}

/// The touchpad, there until dropped.
pub(super) struct Touchpad {
    device: File,
    /// Its event device, such as `event31`, which the desktop knows it by.
    node: Option<String>,
    made: Instant,
    taken_up: bool,
    /// Each pinch's fingers get new tracking ids, as a real touchpad's do.
    next_id: i32,
}

impl Touchpad {
    pub(super) fn create() -> io::Result<Self> {
        let device = OpenOptions::new().write(true).open(UINPUT)?;
        let fd = device.as_raw_fd();
        // SAFETY: each request gets the argument uinput.h gives it, on a descriptor of /dev/uinput.
        let request = |request: u64, argument: libc::c_ulong| -> io::Result<()> {
            if unsafe { libc::ioctl(fd, request as _, argument) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
        };
        request(UI_SET_EVBIT, EV_KEY.into())?;
        request(UI_SET_EVBIT, EV_ABS.into())?;
        for key in [BTN_LEFT, BTN_TOOL_FINGER, BTN_TOUCH, BTN_TOOL_DOUBLETAP, BTN_TOOL_TRIPLETAP, BTN_TOOL_QUADTAP] {
            request(UI_SET_KEYBIT, key.into())?;
        }
        request(UI_SET_PROPBIT, INPUT_PROP_POINTER.into())?;
        request(UI_SET_PROPBIT, INPUT_PROP_BUTTONPAD.into())?;
        let axes = [
            (ABS_X, WIDTH),
            (ABS_Y, HEIGHT),
            (ABS_MT_POSITION_X, WIDTH),
            (ABS_MT_POSITION_Y, HEIGHT),
            (ABS_MT_SLOT, FINGERS as i32 + 1),
            (ABS_MT_TRACKING_ID, 0xffff),
        ];
        for (code, maximum) in axes {
            request(UI_SET_ABSBIT, code.into())?;
            let positional = !matches!(code, ABS_MT_SLOT | ABS_MT_TRACKING_ID);
            let resolution = if positional { RESOLUTION } else { 0 };
            let setup = UinputAbsSetup { code, absinfo: InputAbsinfo { value: 0, minimum: 0, maximum, fuzz: 0, flat: 0, resolution } };
            request(UI_ABS_SETUP, std::ptr::from_ref(&setup) as libc::c_ulong)?;
        }
        let mut name = [0; 80];
        name[..NAME.len()].copy_from_slice(NAME);
        let setup = UinputSetup { id: InputId { bustype: BUS_VIRTUAL, vendor: 0x1d6b, product: 0x0517, version: 1 }, name, ff_effects_max: 0 };
        request(UI_DEV_SETUP, std::ptr::from_ref(&setup) as libc::c_ulong)?;
        request(UI_DEV_CREATE, 0)?;
        let node = event_node(&device);
        Ok(Self { device, node, made: Instant::now(), taken_up: false, next_id: 1 })
    }

    /// Waits until KWin reads the touchpad, or [`TAKEN_UP_WITHIN`] after it was made.
    pub(super) fn wait_taken_up(&mut self, bus: &Connection) {
        while !self.taken_up && self.made.elapsed() < TAKEN_UP_WITHIN {
            self.taken_up = self.listed(bus);
            if !self.taken_up {
                std::thread::sleep(LOOK_EVERY);
            }
        }
        self.taken_up = true;
    }

    /// Whether KWin lists the touchpad's event device among the input devices it reads.
    fn listed(&self, bus: &Connection) -> bool {
        let Some(node) = &self.node else { return false };
        let kwin = bus.with_proxy(KWIN, KWIN_DEVICES, TAKEN_UP_WITHIN);
        let nodes: Result<Vec<String>, _> = kwin.get(DEVICE_MANAGER, "devicesSysNames");
        nodes.is_ok_and(|nodes| nodes.contains(node))
    }

    pub(super) fn apply(&mut self, fingers: Fingers) -> io::Result<()> {
        let mut events = Vec::new();
        let mut push = |kind: u16, code: u16, value: i32| {
            events.push(InputEvent { time: libc::timeval { tv_sec: 0, tv_usec: 0 }, kind, code, value });
        };
        match fingers {
            Fingers::Down | Fingers::Spread(_) => {
                let scale = if let Fingers::Spread(scale) = fingers { scale } else { 1.0 };
                let placed = positions(scale);
                for (slot, (x, y)) in placed.iter().enumerate() {
                    push(EV_ABS, ABS_MT_SLOT, slot as i32);
                    if fingers == Fingers::Down {
                        push(EV_ABS, ABS_MT_TRACKING_ID, self.next_id);
                        self.next_id = self.next_id % 0xfff0 + 1;
                    }
                    push(EV_ABS, ABS_MT_POSITION_X, *x);
                    push(EV_ABS, ABS_MT_POSITION_Y, *y);
                }
                if fingers == Fingers::Down {
                    push(EV_KEY, BTN_TOUCH, 1);
                    push(EV_KEY, BTN_TOOL_TRIPLETAP, 1);
                }
                push(EV_ABS, ABS_X, placed[0].0);
                push(EV_ABS, ABS_Y, placed[0].1);
            }
            Fingers::Up => {
                for slot in 0..FINGERS {
                    push(EV_ABS, ABS_MT_SLOT, slot as i32);
                    push(EV_ABS, ABS_MT_TRACKING_ID, -1);
                }
                push(EV_KEY, BTN_TOUCH, 0);
                push(EV_KEY, BTN_TOOL_TRIPLETAP, 0);
            }
        }
        push(EV_SYN, SYN_REPORT, 0);
        // SAFETY: the events are plain data of the layout the kernel reads.
        let bytes = unsafe { std::slice::from_raw_parts(events.as_ptr().cast::<u8>(), events.len() * size_of::<InputEvent>()) };
        self.device.write_all(bytes)
    }
}

impl Drop for Touchpad {
    fn drop(&mut self) {
        // SAFETY: a request without an argument, on the device this created.
        unsafe { libc::ioctl(self.device.as_raw_fd(), UI_DEV_DESTROY as _) };
    }
}

/// The event device uinput made of `device`: the one of its sysfs directory's entries named so.
fn event_node(device: &File) -> Option<String> {
    let mut name = [0u8; 64];
    // SAFETY: the kernel writes at most the buffer's length, which the request carries.
    if unsafe { libc::ioctl(device.as_raw_fd(), ui_get_sysname(name.len()) as _, name.as_mut_ptr()) } < 0 {
        return None;
    }
    let length = name.iter().position(|&byte| byte == 0)?;
    let input = std::str::from_utf8(&name[..length]).ok()?;
    std::fs::read_dir(Path::new("/sys/devices/virtual/input").join(input))
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .find(|entry| entry.starts_with("event"))
}

/// Where the three fingers are at `scale`: on a circle round the middle, a third of a turn apart.
fn positions(scale: f64) -> [(i32, i32); FINGERS] {
    let radius = RADIUS * scale.clamp(SMALLEST, LARGEST);
    let (middle_x, middle_y) = (f64::from(WIDTH) / 2.0, f64::from(HEIGHT) / 2.0);
    std::array::from_fn(|finger| {
        let angle = PI / 2.0 + finger as f64 * 2.0 * PI / FINGERS as f64;
        ((middle_x + radius * angle.cos()).round() as i32, (middle_y - radius * angle.sin()).round() as i32)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The zoom KWin makes of libinput's scale, from 1.
    fn zoom(level: f64) -> f64 {
        ((level - 1.0) / SCALE_PER_LN_ZOOM).exp()
    }

    /// libinput's scale for fingers spread to `spread`, nudged `way`.
    fn level(spread: f64, way: f64) -> f64 {
        spread / (1.0 + way * NUDGE)
    }

    fn spread(moves: &[Fingers]) -> f64 {
        let [Fingers::Spread(spread)] = moves[..] else { panic!("{moves:?}") };
        spread
    }

    /// Lands, nudges and settles a pinch the way `ratios` start, returning the moves after.
    fn started(squeeze: &mut Squeeze, ratios: [f64; 4]) {
        assert_eq!(squeeze.pinch(ratios[0]), [Fingers::Down]);
        assert!(matches!(squeeze.pinch(ratios[1])[..], [Fingers::Spread(_)]));
        squeeze.pinch(ratios[2]);
        squeeze.pinch(ratios[3]);
    }

    #[test]
    fn the_fingers_land_then_nudge_and_settle_then_follow_the_phone() {
        let mut squeeze = Squeeze::default();
        // No way to go yet.
        assert_eq!(squeeze.pinch(1.0), []);
        assert_eq!(squeeze.pinch(1.02), [Fingers::Down]);
        // Out by 3 mm at once, which starts libinput's pinch with nothing of the phone's lost.
        assert_eq!(squeeze.pinch(1.04), [Fingers::Spread(1.0 + NUDGE)]);
        assert_eq!(squeeze.pinch(1.06), [Fingers::Spread((1.0 + NUDGE) * (1.0 + SETTLING[0]))]);
        assert_eq!(squeeze.pinch(1.08), [Fingers::Spread((1.0 + NUDGE) * (1.0 + SETTLING[1]))]);
        // Then the screen zooms as the phone's fingers spread, to the gain.
        let level = level(spread(&squeeze.pinch(2.0)), 1.0);
        assert!((zoom(level) - 2f64.powf(GAIN)).abs() < 1e-9);
    }

    #[test]
    fn pinching_in_nudges_in() {
        let mut squeeze = Squeeze::default();
        started(&mut squeeze, [0.98, 0.96, 0.94, 0.92]);
        let level = level(spread(&squeeze.pinch(0.5)), -1.0);
        assert!((zoom(level) - 0.5f64.powf(GAIN)).abs() < 1e-9);
    }

    #[test]
    fn turning_back_past_the_start_lands_again_for_the_other_way() {
        let mut squeeze = Squeeze::default();
        started(&mut squeeze, [1.02, 1.04, 1.06, 1.08]);
        squeeze.pinch(1.5);
        // Back to where the phone's pinch started: KWin's pinch is still on its own side.
        assert!(matches!(squeeze.pinch(1.0)[..], [Fingers::Spread(_)]));
        assert_eq!(squeeze.pinch(0.9), [Fingers::Up, Fingers::Down]);
        // In, from the turn: what went past it counts.
        assert_eq!(squeeze.pinch(0.85), [Fingers::Spread(1.0 - NUDGE)]);
        squeeze.pinch(0.85);
        squeeze.pinch(0.85);
        let level = level(spread(&squeeze.pinch(0.5)), -1.0);
        assert!((zoom(level) - 0.5f64.powf(GAIN)).abs() < 1e-9);
    }

    #[test]
    fn the_next_pinch_goes_on_from_where_the_last_left_off() {
        let now = Instant::now();
        let mut squeeze = Squeeze::default();
        started(&mut squeeze, [1.02, 1.04, 1.06, 1.08]);
        let before = spread(&squeeze.pinch(1.5));
        squeeze.released(now);
        // The fingers stay down: a new pinch is no new gesture of KWin's, and has no jump.
        assert_eq!(squeeze.pinch(1.0), []);
        let after = spread(&squeeze.pinch(1.5));
        assert!((zoom(level(after, 1.0)) - 1.5f64.powf(2.0 * GAIN)).abs() < 1e-9, "{before} {after}");
    }

    #[test]
    fn fingers_lift_by_themselves_only_once_far_enough_and_rested() {
        let now = Instant::now();
        let mut squeeze = Squeeze::default();
        started(&mut squeeze, [1.02, 1.04, 1.06, 1.08]);
        squeeze.pinch(1.1);
        squeeze.released(now);
        // KWin would take this little zoom back to 1: the fingers stay down, however long.
        assert_eq!(squeeze.due(now + REST * 10), None);
        squeeze.pinch(1.5);
        squeeze.released(now);
        assert_eq!(squeeze.due(now + REST / 2), None);
        assert_eq!(squeeze.due(now + REST), Some(Fingers::Up));
        assert!(!squeeze.active());
        // And the next pinch starts afresh.
        assert_eq!(squeeze.pinch(1.1), [Fingers::Down]);
    }

    #[test]
    fn zooming_out_lifts_after_a_rest_however_little() {
        let now = Instant::now();
        let mut squeeze = Squeeze::default();
        started(&mut squeeze, [0.99, 0.98, 0.97, 0.96]);
        squeeze.released(now);
        assert_eq!(squeeze.due(now + REST), Some(Fingers::Up));
    }

    #[test]
    fn out_of_room_the_fingers_start_over_without_a_jump() {
        let mut squeeze = Squeeze::default();
        started(&mut squeeze, [1.02, 1.04, 1.06, 1.08]);
        assert_eq!(squeeze.pinch(100.0), [Fingers::Up, Fingers::Down]);
        // Spreading on nudges, settles, and goes on from the fresh start.
        assert_eq!(squeeze.pinch(100.0), [Fingers::Spread(1.0 + NUDGE)]);
        squeeze.pinch(100.0);
        squeeze.pinch(100.0);
        let level = level(spread(&squeeze.pinch(150.0)), 1.0);
        assert!((zoom(level) - 1.5f64.powf(GAIN)).abs() < 1e-9);
    }

    #[test]
    fn done_lifts_whatever_happened() {
        let mut squeeze = Squeeze::default();
        assert_eq!(squeeze.done(), None);
        squeeze.pinch(1.05);
        assert_eq!(squeeze.done(), Some(Fingers::Up));
        assert_eq!(squeeze.done(), None);
    }

    #[test]
    fn fingers_stay_on_the_touchpad() {
        for scale in [0.01, SMALLEST, 1.0, LARGEST, 100.0] {
            for (x, y) in positions(scale) {
                assert!((0..=WIDTH).contains(&x) && (0..=HEIGHT).contains(&y), "{scale}: {x},{y}");
            }
        }
        // The first finger is straight above the middle.
        assert_eq!(positions(1.0)[0], (WIDTH / 2, HEIGHT / 2 - RADIUS as i32));
    }

    #[test]
    fn uinputs_requests_are_its_own_numbers() {
        assert_eq!(UI_SET_EVBIT, 0x4004_5564);
        assert_eq!(UI_SET_KEYBIT, 0x4004_5565);
        assert_eq!(UI_SET_ABSBIT, 0x4004_5567);
        assert_eq!(UI_SET_PROPBIT, 0x4004_556e);
        assert_eq!(UI_DEV_SETUP, 0x405c_5503);
        assert_eq!(UI_ABS_SETUP, 0x401c_5504);
        assert_eq!(ui_get_sysname(64), 0x8040_552c);
        assert_eq!(size_of::<InputEvent>(), 24);
    }

    /// Makes the touchpad and keeps it, untouched, for 5 s: for asking udev and the desktop about it.
    #[test]
    #[ignore = "adds a device to the real desktop"]
    fn touchpad_for_a_look() {
        let _touchpad = Touchpad::create().expect("a touchpad through /dev/uinput");
        std::thread::sleep(Duration::from_secs(5));
    }

    /// Pinches this computer's screen in and back out, for a person watching: run it with
    /// `--ignored` on a KDE desktop with the zoom effect on. ORITHER_PINCH_WAIT_MS holds the
    /// fingers off for that long first, for something like `libinput debug-events` to open
    /// the touchpad.
    #[test]
    #[ignore = "zooms the real screen"]
    fn pinch_on_this_desktop() {
        let mut touchpad = Touchpad::create().expect("a touchpad through /dev/uinput");
        let wait = std::env::var("ORITHER_PINCH_WAIT_MS").ok().and_then(|ms| ms.parse().ok());
        std::thread::sleep(Duration::from_millis(wait.unwrap_or(0)));
        touchpad.wait_taken_up(&Connection::new_session().expect("the session bus"));
        let mut squeeze = Squeeze::default();
        let frame = Duration::from_millis(16);
        let apply = |touchpad: &mut Touchpad, moves: Vec<Fingers>| moves.into_iter().for_each(|step| touchpad.apply(step).unwrap());
        for step in 0..=60 {
            apply(&mut touchpad, squeeze.pinch(1.0 + f64::from(step) / 30.0));
            std::thread::sleep(frame);
        }
        std::thread::sleep(Duration::from_secs(1));
        for step in 0..=60 {
            apply(&mut touchpad, squeeze.pinch(3.0 - f64::from(step) / 30.0));
            std::thread::sleep(frame);
        }
        if let Some(up) = squeeze.done() {
            touchpad.apply(up).unwrap();
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}
