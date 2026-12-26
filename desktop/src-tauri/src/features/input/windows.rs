//! Input goes in with `SendInput`, as if from a mouse and keyboard plugged into this
//! computer. Windows asks nobody about that, so `open` only puts the phone in
//! control, and control ends after 10 minutes without input, as on Linux, to start
//! again with the next input.
//!
//! Windows keeps injected input away from programs that run with more rights than
//! Orither (User Interface Privilege Isolation): a window run as administrator, and
//! the UAC prompt or the sign-in screen, ignore it. `SendInput` cannot tell when that
//! happens, so Orither looks at the window in front and tells the phone, once each time
//! control starts, if it belongs to such a program.
//!
//! Orders reach a thread of their own, which keeps them in order, ends control when
//! it has been idle, and lets go of whatever a phone held down.

use std::{
    mem::size_of,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use orither_link::PeerId;
use serde_json::{Value, json};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        GetKeyboardLayout, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
        MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, MapVirtualKeyW, SendInput, VkKeyScanExW,
    },
    WindowsAndMessaging::{
        CURSORINFO, GetClassNameW, GetCursorInfo, GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN, SM_SWAPBUTTON, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    },
};

use super::{
    Button, Held, Input,
    windows_keys::{self as keys, Carry, Typed},
    windows_pinch::Point,
    windows_touch::{self, Fingers},
};
use crate::features::Phone;

/// How long the computer stays controlled without any input.
const IDLE_FOR: Duration = Duration::from_secs(10 * 60);
/// How often the thread looks for idleness while a phone is in control.
const WHILE_ACTIVE: Duration = Duration::from_secs(1);
/// Stopping happens as Orither quits, which should not wait long.
const STOP_WITHIN: Duration = Duration::from_secs(1);
/// How often at most the window in front is looked at, until the phone is told of it.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// The window class of Windows 11's Notepad, which looks up what a key typed only a while after it
/// took the key, and by then finds a later character: a sentence sent at once comes out scrambled.
const NOTEPAD: &str = "Notepad";
/// How long Notepad gets for each character: at 15 ms it still mixed up some on a busy computer.
const NOTEPAD_TAKES: Duration = Duration::from_millis(25);
const NO_THREAD: &str = "Your computer could not start remote control. Tap to try again.";

#[derive(Default)]
struct Shared {
    active: AtomicBool,
}

impl Shared {
    /// `asks` tells the UI that nobody is asked here, unlike on Linux.
    fn state(&self) -> Value {
        json!({ "supported": true, "active": self.active.load(Relaxed), "asks": false })
    }
}

enum Order {
    Open { ask: bool },
    Input(PeerId, Input),
    Release(PeerId),
    Stop(Sender<()>),
}

/// The thread that sends input to Windows.
pub struct Remote {
    orders: Sender<Order>,
    shared: Arc<Shared>,
}

impl Remote {
    pub fn start(phone: Phone) -> Self {
        let (orders, taken) = mpsc::channel();
        let shared = Arc::<Shared>::default();
        let theirs = shared.clone();
        let thread = std::thread::Builder::new().name("remote input".into());
        if let Err(err) = thread.spawn(move || Desktop::new(phone, theirs).run(&taken)) {
            tracing::warn!("no remote input: {err}");
        }
        Self { orders, shared }
    }

    pub fn state(&self) -> Value {
        self.shared.state()
    }

    /// A phone that asks gets control at once. One that only checks hears that it
    /// can have it, and gets it with its first input.
    pub async fn open(&self, ask: bool) -> Result<(), String> {
        self.orders.send(Order::Open { ask }).map_err(|_| NO_THREAD.to_owned())
    }

    pub fn send(&self, peer: PeerId, input: Input) {
        let _ = self.orders.send(Order::Input(peer, input));
    }

    pub fn release(&self, peer: &PeerId) {
        let _ = self.orders.send(Order::Release(*peer));
    }

    pub fn stop(&self) {
        let (done, stopped) = mpsc::channel();
        if self.orders.send(Order::Stop(done)).is_ok() {
            let _ = stopped.recv_timeout(STOP_WITHIN);
        }
    }
}

struct Desktop {
    phone: Phone,
    shared: Arc<Shared>,
    /// The phone that sent input last.
    controller: Option<PeerId>,
    last_input: Instant,
    /// Virtual keys held down, to let go of once nobody is there to.
    keys: Held<u16>,
    /// The flags that let go of each button held down.
    buttons: Held<u32>,
    motion: (Carry, Carry),
    wheel: (Carry, Carry),
    fingers: Fingers,
    /// Whether Windows refused the last input, so that a locked screen is logged
    /// once rather than for every motion.
    refused: bool,
    /// When the window in front was last looked at, and whether the phone has been told
    /// that it keeps the phone's input out.
    looked: Option<Instant>,
    told: bool,
}

impl Desktop {
    fn new(phone: Phone, shared: Arc<Shared>) -> Self {
        Self {
            phone,
            shared,
            controller: None,
            last_input: Instant::now(),
            keys: Held::default(),
            buttons: Held::default(),
            motion: Default::default(),
            wheel: Default::default(),
            fingers: Fingers::default(),
            refused: false,
            looked: None,
            told: false,
        }
    }

    fn active(&self) -> bool {
        self.shared.active.load(Relaxed)
    }

    fn run(mut self, orders: &Receiver<Order>) {
        loop {
            let order = if self.active() {
                orders.recv_timeout(if self.fingers.down() { windows_touch::AGAIN_AFTER } else { WHILE_ACTIVE })
            } else {
                orders.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match order {
                Ok(Order::Stop(done)) => {
                    self.close();
                    let _ = done.send(());
                    return;
                }
                Ok(order) => self.follow(order),
                Err(RecvTimeoutError::Timeout) => self.fingers.rest(),
                Err(RecvTimeoutError::Disconnected) => {
                    self.close();
                    return;
                }
            }
            if self.active() && self.last_input.elapsed() > IDLE_FOR {
                self.close();
            }
        }
    }

    fn follow(&mut self, order: Order) {
        match order {
            Order::Open { ask: true } => {
                self.last_input = Instant::now();
                self.set_active(true);
            }
            // It waited here since before the person was asked about the phone.
            Order::Input(peer, _) if self.phone.ignored.has(&peer) => {}
            Order::Input(peer, input) => {
                self.controller = Some(peer);
                self.last_input = Instant::now();
                self.set_active(true);
                self.hint(&peer);
                self.inject(peer, input);
            }
            Order::Release(peer) => self.release(Some(&peer)),
            Order::Open { ask: false } | Order::Stop(_) => {}
        }
    }

    /// Ends control, as Linux closes its session.
    fn close(&mut self) {
        self.release(None);
        self.motion = Default::default();
        self.wheel = Default::default();
        (self.looked, self.told) = (None, false);
        self.set_active(false);
    }

    /// Tells the phone, once each time control starts, that the window in front ignores it.
    fn hint(&mut self, peer: &PeerId) {
        if self.told || self.looked.is_some_and(|at| at.elapsed() < LOOK_EVERY) {
            return;
        }
        self.looked = Some(Instant::now());
        if crate::elevation::window_in_front_is_above()
            && let Ok(session) = self.phone.session_of(peer)
        {
            self.told = session.notify("input", "blocked", json!({ "why": "administrator" })).is_ok();
        }
    }

    fn set_active(&self, active: bool) {
        if self.shared.active.swap(active, Relaxed) != active {
            self.phone.tell_ui("input", "state", self.shared.state());
        }
    }

    fn inject(&mut self, peer: PeerId, input: Input) {
        match input {
            Input::Move { dx, dy } => self.motion(dx, dy),
            Input::Button { button, down } => self.button(button, down.then_some(peer)),
            Input::Click(button) => {
                self.button(button, Some(peer));
                self.button(button, None);
            }
            Input::Scroll { dx, dy, end } => {
                let horizontal = self.wheel.0.take(keys::wheel_units(dx));
                let vertical = self.wheel.1.take(keys::wheel_units(dy));
                let mut events = Vec::new();
                // The wheel's numbers are signed, in an unsigned field. Windows
                // scrolls up for a positive wheel, where the phone scrolls down.
                if vertical != 0 {
                    events.push(mouse(0, 0, vertical.saturating_neg() as u32, MOUSEEVENTF_WHEEL));
                }
                if horizontal != 0 {
                    events.push(mouse(0, 0, horizontal as u32, MOUSEEVENTF_HWHEEL));
                }
                self.send(&events);
                // What is left of a notch would only nudge the next scroll.
                if end {
                    self.wheel = Default::default();
                }
            }
            Input::Text(text) if notepad_in_front() => {
                for character in text.chars() {
                    // The question about the phone may come up in the middle of a long text.
                    if self.phone.ignored.has(&peer) {
                        break;
                    }
                    let events = self.text(character.encode_utf8(&mut [0; 4]));
                    self.send(&events);
                    std::thread::sleep(NOTEPAD_TAKES);
                }
            }
            Input::Text(text) => {
                let events = self.text(&text);
                self.send(&events);
            }
            Input::Key { key, down } => {
                let vk = keys::virtual_key(key);
                if down != Some(false) {
                    self.key(vk, Some(peer));
                }
                if down != Some(true) {
                    self.key(vk, None);
                }
            }
            // Magnifier's own shortcut, with the Windows key held only if the phone does not
            // hold it already.
            Input::Zoom { steps } => {
                let held = self.keys.has(keys::VK_LWIN);
                let key = keys::zoom_key(steps);
                let mut events = Vec::new();
                if !held {
                    events.push(keyboard(keys::VK_LWIN, false));
                }
                for _ in 0..steps.unsigned_abs() {
                    events.extend([keyboard(key, false), keyboard(key, true)]);
                }
                if !held {
                    events.push(keyboard(keys::VK_LWIN, true));
                }
                self.send(&events);
            }
            Input::Pinch { scale } => {
                if let Some(pointer) = pointer() {
                    self.fingers.pinch(scale, pointer.at);
                }
            }
            Input::PinchEnd { .. } => self.fingers.lift(),
            // Touch needs nothing beforehand.
            Input::PinchReady => {}
        }
    }

    /// The phone has accelerated the motion already, so the pointer goes to the very pixel:
    /// Windows would apply its own speed and "Enhance pointer precision" to a mouse's motion.
    /// Where a program hides the pointer, as games do, it reads the mouse's motion itself, and
    /// gets that.
    fn motion(&mut self, dx: f64, dy: f64) {
        let pointer = pointer();
        let scale = pointer.as_ref().map_or(1.0, |pointer| windows_touch::screen_at(pointer.at).scale);
        let (dx, dy) = (self.motion.0.take(dx * scale), self.motion.1.take(dy * scale));
        if dx == 0 && dy == 0 {
            return;
        }
        let event = match pointer.filter(|pointer| pointer.shown) {
            Some(Pointer { at: (x, y), .. }) => {
                // SAFETY: GetSystemMetrics only reads the desktop's size.
                let of = |metric| unsafe { GetSystemMetrics(metric) };
                let x = keys::absolute(x + dx, of(SM_XVIRTUALSCREEN), of(SM_CXVIRTUALSCREEN));
                let y = keys::absolute(y + dy, of(SM_YVIRTUALSCREEN), of(SM_CYVIRTUALSCREEN));
                mouse(x, y, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK)
            }
            None => mouse(dx, dy, 0, MOUSEEVENTF_MOVE),
        };
        self.send(&[event]);
    }

    /// Text goes as Unicode, which types any character on any layout and past any
    /// input method. While Control, Alt or Windows is held it is a shortcut, which
    /// applications look for as a key, so then each character is the key that types
    /// it on the layout of the window in front, wherever that layout has one.
    fn text(&self, text: &str) -> Vec<INPUT> {
        let shortcut = self.keys.0.keys().any(|vk| keys::makes_a_shortcut(*vk));
        let layout = shortcut.then(foreground_layout);
        let shift_held = self.keys.has(keys::VK_SHIFT);
        let mut events = Vec::new();
        for character in text.chars() {
            match keys::typed(character) {
                Some(Typed::Key(vk)) => events.extend([keyboard(vk, false), keyboard(vk, true)]),
                Some(Typed::Char(character)) => match layout.and_then(|layout| on_layout(character, layout)) {
                    Some((vk, shift)) => {
                        let shift = shift && !shift_held;
                        if shift {
                            events.push(keyboard(keys::VK_SHIFT, false));
                        }
                        events.extend([keyboard(vk, false), keyboard(vk, true)]);
                        if shift {
                            events.push(keyboard(keys::VK_SHIFT, true));
                        }
                    }
                    None => events.extend(keys::unicode_events(character).into_iter().map(|(unit, up)| unicode(unit, up))),
                },
                None => {}
            }
        }
        events
    }

    /// Pressed by a phone, or let go of.
    fn button(&mut self, button: Button, by: Option<PeerId>) {
        // SAFETY: GetSystemMetrics only reads a setting.
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        let (press, release) = match keys::physical(button, swapped) {
            Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        };
        self.buttons.note(release, by);
        self.send(&[mouse(0, 0, 0, if by.is_some() { press } else { release })]);
    }

    fn key(&mut self, vk: u16, by: Option<PeerId>) {
        self.keys.note(vk, by);
        self.send(&[keyboard(vk, by.is_none())]);
    }

    /// Lets go of what `whose` phone holds down, or every phone.
    fn release(&mut self, whose: Option<&PeerId>) {
        if whose.is_none_or(|peer| self.controller.as_ref() == Some(peer)) {
            self.fingers.lift();
        }
        let keys = self.keys.take(whose).into_iter().map(|vk| keyboard(vk, true));
        let buttons = self.buttons.take(whose).into_iter().map(|release| mouse(0, 0, 0, release));
        let events: Vec<INPUT> = keys.chain(buttons).collect();
        self.send(&events);
    }

    /// Sends events in one go, so nothing from a real mouse or keyboard lands among them.
    fn send(&mut self, events: &[INPUT]) {
        let Ok(count) = u32::try_from(events.len()) else { return };
        if count == 0 {
            return;
        }
        // SAFETY: the events are initialized, and `count` and the size describe them.
        let sent = unsafe { SendInput(count, events.as_ptr(), size_of::<INPUT>() as i32) };
        if sent == count {
            self.refused = false;
        } else if !std::mem::replace(&mut self.refused, true) {
            // Usually the sign-in screen or a UAC prompt, which no program may type into.
            tracing::warn!("Windows took {sent} of {count} input events: {}", std::io::Error::last_os_error());
        }
    }
}

/// Where the pointer is, and whether it shows.
struct Pointer {
    at: Point,
    shown: bool,
}

fn pointer() -> Option<Pointer> {
    // SAFETY: a structure of plain numbers, which GetCursorInfo fills.
    let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..unsafe { std::mem::zeroed() } };
    let known = unsafe { GetCursorInfo(&mut info) } != 0;
    // Not zero either while it only waits for the mouse, after touch.
    known.then_some(Pointer { at: (info.ptScreenPos.x, info.ptScreenPos.y), shown: info.flags != 0 })
}

/// Pinches go to the program under the pointer, as from a touch screen: Magnifier, which zooms
/// the whole screen, takes only steps.
pub const PINCH_ZOOMS: &str = "program";

pub fn smooth_zoom() -> bool {
    windows_touch::available()
}

/// How much Magnifier's first step zooms: its default increment is 100%, from 100% to 200%.
pub fn zoom_step() -> f64 {
    2.0
}

fn mouse(dx: i32, dy: i32, data: u32, flags: u32) -> INPUT {
    let mi = MOUSEINPUT { dx, dy, mouseData: data, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
}

/// A key by its virtual-key code, with the scan code an application may read as well,
/// as the browser does for a key's `code`.
fn keyboard(vk: u16, up: bool) -> INPUT {
    // SAFETY: MapVirtualKeyW only reads the keyboard layout.
    let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) };
    let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
    if keys::extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let ki = KEYBDINPUT { wVk: vk, wScan: scan as u16, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

/// One UTF-16 unit of text, which reaches the window as a character of its own.
fn unicode(unit: u16, up: bool) -> INPUT {
    let flags = KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 };
    let ki = KEYBDINPUT { wVk: 0, wScan: unit, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

fn notepad_in_front() -> bool {
    let mut class = [0; 16];
    // SAFETY: `class` is as long as said, and a missing window has no class.
    let length = unsafe { GetClassNameW(GetForegroundWindow(), class.as_mut_ptr(), class.len() as i32) };
    String::from_utf16_lossy(&class[..length.max(0) as usize]) == NOTEPAD
}

/// The keyboard layout of the window that gets the keys, which may not be this thread's.
fn foreground_layout() -> HKL {
    // SAFETY: these only read; a missing window gives thread 0, which is this thread's layout.
    unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut())) }
}

/// The key that types `character` on `layout`, and whether it takes Shift.
fn on_layout(character: char, layout: HKL) -> Option<(u16, bool)> {
    let unit = u16::try_from(u32::from(character)).ok()?;
    // SAFETY: VkKeyScanExW only reads the layout.
    keys::layout_key(unsafe { VkKeyScanExW(unit, layout) })
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse as windows, WindowsAndMessaging::WHEEL_DELTA};

    use super::keys;

    /// The codes in `windows_keys` are written out so that they are tested on Linux too.
    #[test]
    fn the_codes_written_out_are_windows_own() {
        let pairs = [
            (keys::VK_BACK, windows::VK_BACK),
            (keys::VK_TAB, windows::VK_TAB),
            (keys::VK_RETURN, windows::VK_RETURN),
            (keys::VK_SHIFT, windows::VK_SHIFT),
            (keys::VK_CONTROL, windows::VK_CONTROL),
            (keys::VK_MENU, windows::VK_MENU),
            (keys::VK_ESCAPE, windows::VK_ESCAPE),
            (keys::VK_SPACE, windows::VK_SPACE),
            (keys::VK_PRIOR, windows::VK_PRIOR),
            (keys::VK_NEXT, windows::VK_NEXT),
            (keys::VK_END, windows::VK_END),
            (keys::VK_HOME, windows::VK_HOME),
            (keys::VK_LEFT, windows::VK_LEFT),
            (keys::VK_UP, windows::VK_UP),
            (keys::VK_RIGHT, windows::VK_RIGHT),
            (keys::VK_DOWN, windows::VK_DOWN),
            (keys::VK_SNAPSHOT, windows::VK_SNAPSHOT),
            (keys::VK_INSERT, windows::VK_INSERT),
            (keys::VK_DELETE, windows::VK_DELETE),
            (keys::VK_LWIN, windows::VK_LWIN),
            (keys::VK_RWIN, windows::VK_RWIN),
            (keys::VK_APPS, windows::VK_APPS),
            (keys::VK_DIVIDE, windows::VK_DIVIDE),
            (keys::VK_F1, windows::VK_F1),
            (keys::VK_NUMLOCK, windows::VK_NUMLOCK),
            (keys::VK_RCONTROL, windows::VK_RCONTROL),
            (keys::VK_RMENU, windows::VK_RMENU),
            (keys::VK_OEM_PLUS, windows::VK_OEM_PLUS),
            (keys::VK_OEM_MINUS, windows::VK_OEM_MINUS),
        ];
        assert!(pairs.iter().all(|(ours, theirs)| ours == theirs));
        assert_eq!(keys::WHEEL_DELTA, f64::from(WHEEL_DELTA));
    }
}
