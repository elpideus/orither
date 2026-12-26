//! Lets a phone be this computer's trackpad and keyboard. The phone sends what its
//! fingers and keyboard do as notices, and [`platform`] turns them into the
//! computer's own input. A Linux desktop asks the user before anything controls it,
//! so the phone first calls `open`, which says what the user still has to do.

#[cfg(target_os = "linux")]
#[path = "input/linux.rs"]
mod platform;

#[cfg(windows)]
#[path = "input/windows.rs"]
mod platform;

#[cfg(not(any(target_os = "linux", windows)))]
#[path = "input/unsupported.rs"]
mod platform;

/// KDE's smooth zoom, through a touchpad Orither makes.
#[cfg(target_os = "linux")]
#[path = "input/touchpad.rs"]
mod touchpad;

/// Windows' names for keys, apart from the Windows module so that they are tested everywhere.
#[cfg(any(windows, test))]
#[path = "input/windows_keys.rs"]
mod windows_keys;

/// Where the fingers of a pinch go, tested everywhere for the same reason.
#[cfg(any(windows, test))]
#[path = "input/windows_pinch.rs"]
mod windows_pinch;

#[cfg(windows)]
#[path = "input/windows_touch.rs"]
mod windows_touch;

#[cfg(any(target_os = "linux", windows, test))]
use std::{collections::HashMap, hash::Hash};
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use orither_link::PeerId;
use serde_json::{Value, json};
use tauri::async_runtime;
use tokio::{sync::Notify, time::sleep};

use super::{Feature, Phone, ignored::Ignored};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

impl Button {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "left" => Self::Left,
            "right" => Self::Right,
            "middle" => Self::Middle,
            _ => return None,
        })
    }
}

/// The keys a phone keyboard has no character for, named as the web names them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Enter,
    Backspace,
    Delete,
    Tab,
    Escape,
    Space,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    /// F1 to F12.
    Function(u8),
    Control,
    Alt,
    Shift,
    Meta,
}

impl Key {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "Enter" => Self::Enter,
            "Backspace" => Self::Backspace,
            "Delete" => Self::Delete,
            "Tab" => Self::Tab,
            "Escape" => Self::Escape,
            "Space" | " " => Self::Space,
            "ArrowLeft" => Self::Left,
            "ArrowRight" => Self::Right,
            "ArrowUp" => Self::Up,
            "ArrowDown" => Self::Down,
            "Home" => Self::Home,
            "End" => Self::End,
            "PageUp" => Self::PageUp,
            "PageDown" => Self::PageDown,
            "Control" => Self::Control,
            "Alt" => Self::Alt,
            "Shift" => Self::Shift,
            "Meta" => Self::Meta,
            _ => {
                let number = name.strip_prefix('F')?.parse().ok()?;
                return (1..=12).contains(&number).then_some(Self::Function(number));
            }
        })
    }
}

/// One thing a phone did, in the order it did it.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// Pointer motion in logical pixels, already accelerated by the phone.
    Move { dx: f64, dy: f64 },
    Button { button: Button, down: bool },
    Click(Button),
    /// Smooth scrolling in pixels, positive down and right. `end` comes as the fingers lift.
    Scroll { dx: f64, dy: f64, end: bool },
    Text(String),
    /// Pressed and released when `down` is `None`, held or let go otherwise.
    Key { key: Key, down: Option<bool> },
    /// Zooms the whole screen in by `steps`, or out when there are fewer than none, with
    /// the desktop's own magnifier.
    Zoom { steps: i32 },
    /// Zooms with the phone's fingers, continuously: they are `scale` times as far apart as
    /// when this pinch started. Only where `open` said `pinch`.
    Pinch { scale: f64 },
    /// The pinch's fingers lifted; `done` when zooming is over altogether.
    PinchEnd { done: bool },
    /// Zooming started, and pinches will come: the desktop gets ready for them.
    PinchReady,
}

/// The most zoom steps one notice takes, so that a phone cannot hold the keys down for long.
const MOST_ZOOM_STEPS: i32 = 10;

impl Input {
    /// Reads a notice, or `None` when it is not one of input's.
    fn read(method: &str, body: &Value) -> Option<Self> {
        let number = |name: &str| body[name].as_f64().filter(|value| value.is_finite()).unwrap_or(0.0);
        let button = || Button::named(body["button"].as_str()?);
        Some(match method {
            "move" => Self::Move { dx: number("dx"), dy: number("dy") },
            "button" => Self::Button { button: button()?, down: body["down"].as_bool()? },
            "click" => Self::Click(button()?),
            "scroll" => Self::Scroll { dx: number("dx"), dy: number("dy"), end: body["end"].as_bool().unwrap_or(false) },
            "text" => Self::Text(body["text"].as_str()?.to_owned()),
            "key" => Self::Key { key: Key::named(body["key"].as_str()?)?, down: body["down"].as_bool() },
            "pinch" if body["ready"].as_bool() == Some(true) => Self::PinchReady,
            "pinch" if body["end"].as_bool() == Some(true) => Self::PinchEnd { done: body["done"].as_bool().unwrap_or(false) },
            "pinch" => Self::Pinch { scale: body["scale"].as_f64().filter(|scale| scale.is_finite() && *scale > 0.0)? },
            "zoom" => {
                let steps = body["steps"].as_i64()?.clamp(-i64::from(MOST_ZOOM_STEPS), i64::from(MOST_ZOOM_STEPS)) as i32;
                (steps != 0).then_some(Self::Zoom { steps })?
            }
            _ => return None,
        })
    }
}

/// What a phone's notice does here: nothing when it is no notice of input's, and nothing while the
/// person is asked about that phone.
fn taken(ignored: &Ignored, peer: &PeerId, method: &str, body: &Value) -> Option<Input> {
    Input::read(method, body).filter(|_| !ignored.has(peer))
}

/// Keys or buttons that are down on the desktop, each with the phone that holds it.
#[cfg(any(target_os = "linux", windows, test))]
struct Held<T>(HashMap<T, PeerId>);

#[cfg(any(target_os = "linux", windows, test))]
impl<T> Default for Held<T> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

#[cfg(any(target_os = "linux", windows, test))]
impl<T: Copy + Eq + Hash> Held<T> {
    /// It is down for `by` now, or up for everybody.
    fn note(&mut self, what: T, by: Option<PeerId>) {
        match by {
            Some(peer) => self.0.insert(what, peer),
            None => self.0.remove(&what),
        };
    }

    fn has(&self, what: T) -> bool {
        self.0.contains_key(&what)
    }

    /// What `whose` phone holds, or every phone, which are to come up now.
    fn take(&mut self, whose: Option<&PeerId>) -> Vec<T> {
        let over = |by: &PeerId| whose.is_none_or(|peer| by == peer);
        self.0.extract_if(|_, by| over(by)).map(|(what, _)| what).collect()
    }
}

const METHODS: [&str; 8] = ["move", "button", "click", "scroll", "text", "key", "zoom", "pinch"];

/// How long after a phone's last word this computer still says that it is being controlled.
/// A phone that shows its trackpad asks every two seconds (`open` with `ask` false).
const GONE_AFTER: Duration = Duration::from_secs(6);
/// How long a phone's `open` waits for the person to answer the question about it, before it hears
/// of that. A desktop that remembers the answer needs less.
const ANSWER_WITHIN: Duration = Duration::from_secs(2);
const ASKED_ABOUT: &str = "Your computer is asking about this phone. Somebody has to answer there first. Tap to try again.";

/// Whether a phone is on its trackpad now. The desktop's own leave to be controlled outlasts
/// that by far, so that coming back asks nothing, and is not to be taken for it.
struct Presence {
    after: Duration,
    last: Mutex<Option<Instant>>,
    heard: Notify,
}

impl Presence {
    fn new(after: Duration) -> Self {
        Self { after, last: Mutex::default(), heard: Notify::new() }
    }

    fn last(&self) -> std::sync::MutexGuard<'_, Option<Instant>> {
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes in a word from a phone, and says whether none was there before it.
    fn hear(&self) -> bool {
        let came = self.last().replace(Instant::now()).is_none_or(|before| before.elapsed() >= self.after);
        if came {
            self.heard.notify_one();
        }
        came
    }

    fn here(&self) -> bool {
        self.last().is_some_and(|last| last.elapsed() < self.after)
    }

    fn leave(&self) {
        *self.last() = None;
    }

    /// Returns once a phone that came has gone quiet.
    async fn gone(&self) {
        self.heard.notified().await;
        loop {
            let left = self.last().and_then(|last| self.after.checked_sub(last.elapsed()));
            let Some(left) = left else { return };
            sleep(left).await;
        }
    }
}

struct Inner {
    remote: platform::Remote,
    phone: Phone,
    presence: Presence,
}

impl Inner {
    /// The platform's state, with `active` only while a phone is there.
    fn state(&self) -> Value {
        let mut state = self.remote.state();
        if !self.presence.here() {
            state["active"] = false.into();
        }
        state
    }

    fn tell(&self) {
        self.phone.tell_ui("input", "state", self.state());
    }

    fn heard(&self) {
        if self.presence.hear() {
            self.tell();
        }
    }
}

pub struct RemoteInput {
    inner: Arc<Inner>,
}

impl RemoteInput {
    pub fn start(phone: Phone) -> Arc<dyn Feature> {
        let inner = Arc::new(Inner {
            remote: platform::Remote::start(phone.clone()),
            phone,
            presence: Presence::new(GONE_AFTER),
        });
        let watched = inner.clone();
        async_runtime::spawn(async move {
            loop {
                watched.presence.gone().await;
                watched.tell();
            }
        });
        Arc::new(Self { inner })
    }
}

#[async_trait::async_trait]
impl Feature for RemoteInput {
    fn id(&self) -> &'static str {
        "input"
    }

    async fn command(&self, method: &str, _body: &Value) -> Option<Result<Value>> {
        match method {
            "state" => Some(Ok(self.inner.state())),
            _ => None,
        }
    }

    /// `open` gets the desktop ready, asking the user if it has to. With `ask` false
    /// it only reports, so a phone can check now and then without asking again
    /// someone who just said no. `zoom` says that this version takes `zoom` notices, and
    /// `zoomStep` how much one of the desktop's zoom steps zooms, for the phone to fit its pinch;
    /// `pinch` that it zooms smoothly with `pinch` notices instead. `pinchZooms` says what: the
    /// whole `screen`, or the `program` under the pointer. `os` is this computer's system
    /// (`linux`, `windows`), for the phone to name its keys by.
    ///
    /// While the person is asked about the phone, it hears that instead, once the desktop had its say.
    async fn answer(&self, peer: &PeerId, method: &str, body: &Value) -> Option<Result<Value>> {
        if method != "open" {
            return None;
        }
        let ignored = &self.inner.phone.ignored;
        if !ignored.has(peer) {
            self.inner.heard();
        }
        let ask = body["ask"].as_bool().unwrap_or(true);
        let ready = || {
            json!({
                "ready": true,
                "zoomStep": platform::zoom_step(),
                "pinch": platform::smooth_zoom(),
                "pinchZooms": platform::PINCH_ZOOMS,
                "os": std::env::consts::OS,
            })
        };
        Some(match self.inner.remote.open(ask).await {
            Ok(()) if ignored.keeps(peer, ANSWER_WITHIN).await => Err(anyhow!(ASKED_ABOUT)),
            Ok(()) => Ok(ready()),
            Err(error) => Err(anyhow!(error)),
        })
    }

    fn notice(&self, peer: &PeerId, method: &str, body: &Value) -> bool {
        let ignored = &self.inner.phone.ignored;
        match taken(ignored, peer, method, body) {
            Some(input) => {
                self.inner.heard();
                self.inner.remote.send(*peer, input);
            }
            None if !METHODS.contains(&method) => return false,
            None if ignored.has(peer) => {}
            None => tracing::debug!("odd input {method}: {body}"),
        }
        true
    }

    fn let_go(&self, peer: &PeerId) {
        self.inner.remote.release(peer);
    }

    /// Nothing stays held for a phone that went away mid-drag or mid-chord.
    fn disconnected(&self, peer: &PeerId) {
        self.inner.remote.release(peer);
        self.inner.presence.leave();
        self.inner.tell();
    }

    fn stopping(&self) {
        self.inner.remote.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_phone_is_there_until_it_goes_quiet() {
        let presence = Presence::new(Duration::from_millis(200));
        assert!(!presence.here());
        assert!(presence.hear(), "it came");
        let started = Instant::now();
        let asking = async {
            for _ in 0..3 {
                sleep(Duration::from_millis(100)).await;
                assert!(!presence.hear(), "it was there all along");
            }
        };
        tokio::join!(presence.gone(), asking);
        assert!(started.elapsed() >= Duration::from_millis(500), "gone after {:?}", started.elapsed());
        assert!(!presence.here());
        assert!(presence.hear(), "it came back");
        presence.leave();
        assert!(!presence.here());
    }

    #[test]
    fn reads_every_notice() {
        assert_eq!(Input::read("move", &json!({ "dx": 1.5, "dy": -2 })), Some(Input::Move { dx: 1.5, dy: -2.0 }));
        let held = Input::Button { button: Button::Left, down: true };
        assert_eq!(Input::read("button", &json!({ "button": "left", "down": true })), Some(held));
        assert_eq!(Input::read("click", &json!({ "button": "middle" })), Some(Input::Click(Button::Middle)));
        let scroll = Input::Scroll { dx: 0.0, dy: 12.0, end: false };
        assert_eq!(Input::read("scroll", &json!({ "dy": 12 })), Some(scroll));
        assert_eq!(Input::read("text", &json!({ "text": "hé" })), Some(Input::Text("hé".into())));
        let chord = Input::Key { key: Key::Control, down: Some(true) };
        assert_eq!(Input::read("key", &json!({ "key": "Control", "down": true })), Some(chord));
        assert_eq!(Input::read("key", &json!({ "key": "F12" })), Some(Input::Key { key: Key::Function(12), down: None }));
        assert_eq!(Input::read("zoom", &json!({ "steps": -2 })), Some(Input::Zoom { steps: -2 }));
        assert_eq!(Input::read("pinch", &json!({ "scale": 1.5 })), Some(Input::Pinch { scale: 1.5 }));
        assert_eq!(Input::read("pinch", &json!({ "end": true })), Some(Input::PinchEnd { done: false }));
        assert_eq!(Input::read("pinch", &json!({ "end": true, "done": true })), Some(Input::PinchEnd { done: true }));
        assert_eq!(Input::read("pinch", &json!({ "scale": 0 })), None);
        assert_eq!(Input::read("pinch", &json!({ "ready": true })), Some(Input::PinchReady));
    }

    /// Two phones, by keys that are valid.
    fn phones() -> [PeerId; 2] {
        ["d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a", "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c"]
            .map(|key| key.parse().unwrap())
    }

    /// Everything that could answer the question, as phones send it: a tap on "Allow once", and
    /// Tab, Tab, Enter, which is "Always allow", as keys and as text.
    fn answers() -> Vec<(&'static str, Value)> {
        vec![
            ("move", json!({ "dx": 113, "dy": 74 })),
            ("click", json!({ "button": "left" })),
            ("button", json!({ "button": "left", "down": true })),
            ("button", json!({ "button": "left", "down": false })),
            ("key", json!({ "key": "Tab" })),
            ("key", json!({ "key": "Tab" })),
            ("key", json!({ "key": "Enter" })),
            ("key", json!({ "key": " " })),
            ("text", json!({ "text": "\t\t\n" })),
            ("scroll", json!({ "dy": 12 })),
            ("zoom", json!({ "steps": 1 })),
            ("pinch", json!({ "ready": true })),
            ("pinch", json!({ "scale": 1.5 })),
            ("pinch", json!({ "end": true, "done": true })),
        ]
    }

    #[test]
    fn a_phone_cannot_answer_the_question_about_itself() {
        let (ignored, [asking, other]) = (Ignored::default(), phones());
        let reach = |peer: &PeerId| answers().iter().filter(|(method, body)| taken(&ignored, peer, method, body).is_some()).count();
        let all = answers().len();
        assert_eq!(reach(&asking), all);

        let question = ignored.add(asking);
        assert_eq!(reach(&asking), 0, "nothing it does gets through");
        assert_eq!(reach(&other), all, "another phone is not affected");

        // It asks anew, over this connection or another, before the first question is over.
        let again = ignored.add(asking);
        drop(question);
        assert_eq!(reach(&asking), 0, "there is a question still");
        drop(again);
        assert_eq!(reach(&asking), all, "it was answered");
    }

    #[test]
    fn what_a_phone_holds_comes_up_and_what_others_hold_stays_down() {
        let [asking, other] = phones();
        let mut held = Held::default();
        held.note("left button", Some(asking));
        held.note("Control", Some(asking));
        held.note("Control", None);
        held.note("Shift", Some(other));
        assert_eq!(held.take(Some(&asking)), ["left button"], "a drag begun before the question");
        assert!(!held.has("left button") && held.has("Shift"));
        assert_eq!(held.take(Some(&asking)), [""; 0]);
        assert_eq!(held.take(None), ["Shift"]);
    }

    #[tokio::test]
    async fn a_phone_hears_of_a_question_that_stays() {
        let (ignored, [asking, _]) = (Ignored::default(), phones());
        assert!(!ignored.keeps(&asking, Duration::from_secs(60)).await, "it says so at once");
        let question = ignored.add(asking);
        assert!(ignored.keeps(&asking, Duration::from_millis(50)).await);
        let answered = async {
            sleep(Duration::from_millis(50)).await;
            drop(question);
        };
        assert!(!tokio::join!(ignored.keeps(&asking, Duration::from_secs(60)), answered).0, "it was answered in time");
    }

    #[test]
    fn zoom_takes_a_few_steps_at_a_time() {
        assert_eq!(Input::read("zoom", &json!({ "steps": 400 })), Some(Input::Zoom { steps: MOST_ZOOM_STEPS }));
        assert_eq!(Input::read("zoom", &json!({ "steps": 0 })), None);
        assert_eq!(Input::read("zoom", &json!({ "steps": 1.5 })), None);
    }

    #[test]
    fn rejects_what_it_cannot_do() {
        assert_eq!(Input::read("click", &json!({ "button": "fourth" })), None);
        assert_eq!(Input::read("button", &json!({ "button": "left" })), None);
        assert_eq!(Input::read("key", &json!({ "key": "F13" })), None);
        assert_eq!(Input::read("key", &json!({ "key": "Hyper" })), None);
        assert_eq!(Input::read("wave", &json!({})), None);
    }

    #[test]
    fn knows_every_named_key() {
        let names = [
            "Enter", "Backspace", "Delete", "Tab", "Escape", "Space", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown",
            "Home", "End", "PageUp", "PageDown", "Control", "Alt", "Shift", "Meta",
        ];
        assert!(names.iter().all(|name| Key::named(name).is_some()));
        assert!((1..=12).all(|number| Key::named(&format!("F{number}")) == Some(Key::Function(number))));
        assert_eq!(Key::named("F0"), None);
    }

    #[test]
    fn a_motion_that_is_not_a_number_does_not_move() {
        assert_eq!(Input::read("move", &json!({ "dx": "far" })), Some(Input::Move { dx: 0.0, dy: 0.0 }));
    }
}
