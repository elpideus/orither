//! Input goes through the XDG desktop portal's RemoteDesktop interface, which the
//! Wayland desktops that allow remote control offer, and which asks the user in its
//! own dialog. The desktop hands back a token for persist mode 2, and with it the
//! next session starts without asking. It is kept in [`TOKEN`].
//!
//! The bus is blocking, so it lives on a thread of its own and orders reach it over a
//! channel. Each input call waits for the portal's reply before the next goes out:
//! the portal runs every call on a thread of its own and passes it to the desktop
//! before it replies, so calls sent without waiting reach the desktop in any order,
//! and a key released before it was pressed stays down and repeats. Motion that
//! queues up meanwhile goes out as one move. The portal answers its requests with
//! `Response` signals, which the thread looks for while it waits on them.

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow};
use dbus::{
    Message, Path,
    arg::{AppendAll, PropMap, RefArg, Variant},
    blocking::{Connection, stdintf::org_freedesktop_dbus::Properties},
    message::MatchRule,
};
use orither_link::PeerId;
use serde_json::{Value, json};
use tokio::{sync::oneshot, time::timeout};
use xkeysym::Keysym;

use super::{
    Button, Held, Input, Key,
    touchpad::{self, Squeeze, Touchpad},
};
use crate::{
    features::{Phone, is_kde_on_x11},
    preferences,
};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const DESKTOP_PATH: &str = "/org/freedesktop/portal/desktop";
const REMOTE_DESKTOP: &str = "org.freedesktop.portal.RemoteDesktop";
const REGISTRY: &str = "org.freedesktop.host.portal.Registry";
/// The app id the portal knows Orither by, as for the monitor and the screens.
const APP_ID: &str = "dev.orither.desktop";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";
const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// Closing happens as Orither quits, which should not wait long on the portal.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
/// How long one input call may wait for the portal. It usually answers within a
/// millisecond; a portal that hangs should cost a keystroke, not the session.
const INPUT_TIMEOUT: Duration = Duration::from_secs(1);
const KEYBOARD: u32 = 1;
const POINTER: u32 = 2;
/// Asks the desktop to remember the user's answer until they take it back.
const PERSIST_UNTIL_REVOKED: u32 = 2;
/// The portal answers 0 for yes and 1 when the user said no. Anything else went wrong.
const ALLOWED: u32 = 0;
const REFUSED_BY_USER: u32 = 1;
const RELEASED: u32 = 0;
const PRESSED: u32 = 1;
const TOKEN: &str = "input-restore-token";
/// How long the desktop stays controlled without any input.
const IDLE_FOR: Duration = Duration::from_secs(10 * 60);
/// How long a phone's `open` waits before it hears what the user has to do.
const ANSWER_WITHIN: Duration = Duration::from_secs(2);
/// How often the thread looks for the portal's answers while it waits for them.
const WHILE_STARTING: Duration = Duration::from_millis(50);
/// How often it looks for the desktop ending a session, and for idleness.
const WHILE_RUNNING: Duration = Duration::from_secs(1);
/// Input held back while the desktop gets ready, at most.
const HOLD_AT_MOST: usize = 256;
/// A wheel notch scrolls 15 axis units. A notch for each 50 pixels a finger
/// scrolls feels like a laptop's touchpad.
const AXIS_PER_PIXEL: f64 = 15.0 / 50.0;
const LEFT: i32 = 0x110;
const RIGHT: i32 = 0x111;
const MIDDLE: i32 = 0x112;
const RETURN: u32 = 0xff0d;
const TAB: u32 = 0xff09;
/// The portal's axes, for `NotifyPointerAxisDiscrete`.
const VERTICAL: u32 = 0;
/// A pinch holds the zoom shortcut's modifiers between its steps, and lets go once this long
/// passed without another, or as soon as other input comes.
const PINCH_ENDS: Duration = Duration::from_millis(350);
const WHILE_PINCHING: Duration = Duration::from_millis(100);
/// How long the zoom touchpad stays after zooming is over, for KWin to read its fingers lift.
const TOUCHPAD_LINGERS: Duration = Duration::from_secs(1);
/// How much one step of KWin's zoom effect zooms, unless its settings say otherwise.
const KWIN_ZOOM_FACTOR: f64 = 1.2;

const ASKING: &str = "Allow Orither on your computer to control it";
// Why control does not start, for the phone. One that another try can help ends in "Tap to ….", by which
// the phone knows to offer a tap; the others do not.
const REFUSED: &str = "Your computer did not allow it. Tap to ask again.";
const STOPPED: &str = "Control was stopped on your computer. Tap to start it again.";
const FAILED: &str = "Your computer could not start remote control. Tap to try again.";
const NO_PORTAL: &str = "This computer's desktop does not let other devices control it.";
const KDE_ON_X11: &str = "On X11, KDE does not let other devices control this computer. Choose the Wayland session when you log in to it.";

#[derive(Default)]
struct Shared {
    supported: AtomicBool,
    active: AtomicBool,
}

impl Shared {
    fn state(&self) -> Value {
        json!({ "supported": self.supported.load(Relaxed), "active": self.active.load(Relaxed), "why": refuses_always() })
    }
}

type Reply = oneshot::Sender<Result<(), String>>;

enum Order {
    Open { ask: bool, reply: Reply },
    Input(PeerId, Input),
    Release(PeerId),
    Stop(Sender<()>),
}

/// The thread that speaks to the portal.
pub struct Remote {
    orders: Sender<Order>,
    shared: Arc<Shared>,
}

impl Remote {
    pub fn start(phone: Phone) -> Self {
        let (orders, taken) = mpsc::channel();
        let shared = Arc::<Shared>::default();
        let (theirs, asked) = (shared.clone(), phone.control_asked.clone());
        std::thread::spawn(move || {
            if let Err(err) = Desktop::run(&taken, phone, &theirs) {
                tracing::warn!("no remote input: {err:#}");
            }
            theirs.supported.store(false, Relaxed);
            theirs.active.store(false, Relaxed);
            asked.store(false, Relaxed);
        });
        Self { orders, shared }
    }

    pub fn state(&self) -> Value {
        self.shared.state()
    }

    pub async fn open(&self, ask: bool) -> Result<(), String> {
        let (reply, answer) = oneshot::channel();
        if self.orders.send(Order::Open { ask, reply }).is_err() {
            return Err(NO_PORTAL.into());
        }
        match timeout(ANSWER_WITHIN, answer).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(NO_PORTAL.into()),
            // Only the user's answer takes this long.
            Err(_) => Err(ASKING.into()),
        }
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
            let _ = stopped.recv_timeout(CLOSE_TIMEOUT * 2);
        }
    }
}

/// What the portal said about one of its requests.
struct Response {
    request: String,
    code: u32,
    session: Option<String>,
    token: Option<String>,
}

enum Heard {
    Response(Response),
    Closed(String),
}

#[derive(Clone, Copy)]
enum Step {
    Create,
    Select,
    Start,
}

enum State {
    Closed,
    /// Waiting for the portal to answer `request`. Every step after the first has a session.
    Starting { step: Step, request: String, session: Option<Path<'static>> },
    Running { session: Path<'static> },
    /// Reported to phones until one asks again.
    Failed(&'static str),
}

/// What is held down on the desktop, to let go of once nobody is there to.
#[derive(Default)]
struct Pressed {
    keys: Held<i32>,
    buttons: Held<i32>,
}

struct Desktop {
    bus: Connection,
    heard: Receiver<Heard>,
    phone: Phone,
    shared: Arc<Shared>,
    version: u32,
    devices: u32,
    state: State,
    waiting: Vec<Reply>,
    held_back: VecDeque<(PeerId, Input)>,
    pressed: Pressed,
    /// The phone that sent input last.
    controller: Option<PeerId>,
    last_input: Instant,
    tokens: u32,
    /// The pinch under way: the modifiers it pressed, and when its last step came.
    pinch: Option<(Vec<i32>, Instant)>,
    /// Smooth zoom on KDE: the phone's pinch on a touchpad of Orither's, made as zooming starts.
    squeeze: Squeeze,
    touchpad: Option<Touchpad>,
    /// When the touchpad goes, once zooming is over and its fingers lifted.
    touchpad_goes: Option<Instant>,
}

fn option(options: &mut PropMap, key: &str, value: impl RefArg + 'static) {
    options.insert(key.into(), Variant(Box::new(value)));
}

fn object(path: String) -> Result<Path<'static>> {
    Path::new(path).map_err(|err| anyhow!("odd session: {err}"))
}

impl Desktop {
    fn run(orders: &Receiver<Order>, phone: Phone, shared: &Arc<Shared>) -> Result<()> {
        let bus = Connection::new_session()?;
        // Says who this is before anything else, as the monitor does. Without a desktop file of
        // that name (an AppImage has `orither.desktop`) the portal refuses, and goes by the
        // process's systemd scope as before.
        let registry = bus.with_proxy(DESKTOP, DESKTOP_PATH, CALL_TIMEOUT);
        if let Err(err) = registry.method_call::<(), _, _, _>(REGISTRY, "Register", (APP_ID, PropMap::new())) {
            tracing::debug!("remote input as an unregistered app: {err}");
        }
        let (tell, heard) = mpsc::channel();
        let responded = tell.clone();
        let on_response = move |(code, results): (u32, PropMap), _: &Connection, message: &Message| {
            let text = |key: &str| results.get(key).and_then(|value| value.0.as_str()).map(str::to_owned);
            let request = message.path().map(|path| path.to_string()).unwrap_or_default();
            let response = Response { request, code, session: text("session_handle"), token: text("restore_token") };
            responded.send(Heard::Response(response)).is_ok()
        };
        bus.add_match(MatchRule::new_signal(REQUEST, "Response"), on_response)?;
        let on_closed = move |(): (), _: &Connection, message: &Message| {
            let session = message.path().map(|path| path.to_string()).unwrap_or_default();
            tell.send(Heard::Closed(session)).is_ok()
        };
        bus.add_match(MatchRule::new_signal(SESSION, "Closed"), on_closed)?;

        let mut desktop = Self {
            bus,
            heard,
            phone,
            shared: shared.clone(),
            version: 1,
            devices: 0,
            state: State::Closed,
            waiting: Vec::new(),
            held_back: VecDeque::new(),
            pressed: Pressed::default(),
            controller: None,
            last_input: Instant::now(),
            tokens: 0,
            pinch: None,
            squeeze: Squeeze::default(),
            touchpad: None,
            touchpad_goes: None,
        };
        desktop.check();
        let mut next = None;
        loop {
            let order = match next.take() {
                Some(order) => Ok(order),
                None => match desktop.patience() {
                    Some(patience) => orders.recv_timeout(patience),
                    None => orders.recv().map_err(|_| RecvTimeoutError::Disconnected),
                },
            };
            let order = order.map(|order| {
                let (order, after) = coalesce(order, orders);
                next = after;
                order
            });
            match order {
                Ok(Order::Stop(done)) => {
                    desktop.close();
                    let _ = done.send(());
                    return Ok(());
                }
                Ok(order) => desktop.follow(order),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    desktop.close();
                    return Ok(());
                }
            }
            desktop.listen()?;
            desktop.phone.control_asked.store(matches!(desktop.state, State::Starting { .. }), Relaxed);
            if desktop.pinch.as_ref().is_some_and(|(_, last)| last.elapsed() >= PINCH_ENDS) {
                desktop.end_pinch();
            }
            if let Some(up) = desktop.squeeze.due(Instant::now()) {
                desktop.touch(vec![up]);
            }
            if desktop.touchpad_goes.is_some_and(|when| when <= Instant::now()) {
                desktop.touchpad_goes = None;
                desktop.touchpad = None;
            }
            if matches!(desktop.state, State::Running { .. }) && desktop.last_input.elapsed() > IDLE_FOR {
                desktop.close();
            }
        }
    }

    /// Reads what the desktop offers. Asking costs nothing and shows the user nothing.
    fn check(&mut self) -> bool {
        if refuses_always().is_some() {
            return false;
        }
        let portal = self.bus.with_proxy(DESKTOP, DESKTOP_PATH, CALL_TIMEOUT);
        let devices: Result<u32, _> = portal.get(REMOTE_DESKTOP, "AvailableDeviceTypes");
        self.version = portal.get(REMOTE_DESKTOP, "version").unwrap_or(1);
        self.devices = devices.unwrap_or(0) & (KEYBOARD | POINTER);
        let supported = self.devices & POINTER != 0;
        self.shared.supported.store(supported, Relaxed);
        supported
    }

    fn patience(&self) -> Option<Duration> {
        if self.pinch.is_some() || self.squeeze.active() || self.touchpad_goes.is_some() {
            return Some(WHILE_PINCHING);
        }
        match self.state {
            State::Starting { .. } => Some(WHILE_STARTING),
            State::Running { .. } => Some(WHILE_RUNNING),
            State::Closed | State::Failed(_) => None,
        }
    }

    fn follow(&mut self, order: Order) {
        match order {
            Order::Open { ask, reply } => self.open(ask, reply),
            // It waited here since before the person was asked about the phone.
            Order::Input(peer, _) if self.phone.ignored.has(&peer) => {}
            Order::Input(peer, input) => self.input(peer, input),
            Order::Release(peer) => {
                if self.phone.ignored.has(&peer) {
                    self.held_back.retain(|(from, _)| *from != peer);
                }
                self.release(Some(&peer));
            }
            Order::Stop(_) => {}
        }
    }

    /// Sends what is waiting to go, and takes in what the portal said meanwhile.
    fn listen(&mut self) -> Result<()> {
        self.bus.channel().flush();
        while self.bus.process(Duration::ZERO)? {}
        while let Ok(heard) = self.heard.try_recv() {
            match heard {
                Heard::Response(response) => self.answered(response),
                Heard::Closed(session) => self.closed(&session),
            }
        }
        Ok(())
    }

    fn open(&mut self, ask: bool, reply: Reply) {
        if !self.shared.supported.load(Relaxed) && !self.check() {
            let _ = reply.send(Err(refuses_always().unwrap_or(NO_PORTAL).into()));
            return;
        }
        match &self.state {
            State::Running { .. } => {
                let _ = reply.send(Ok(()));
            }
            // Closed for being unused, which input undoes by itself.
            State::Closed if !ask => {
                let _ = reply.send(Ok(()));
            }
            State::Failed(why) if !ask => {
                let _ = reply.send(Err((*why).into()));
            }
            State::Starting { .. } => self.waiting.push(reply),
            State::Closed | State::Failed(_) => {
                self.waiting.push(reply);
                self.begin();
            }
        }
    }

    fn input(&mut self, peer: PeerId, input: Input) {
        self.controller = Some(peer);
        self.last_input = Instant::now();
        // The touchpad needs no portal session.
        match input {
            Input::PinchReady => return self.make_touchpad(),
            Input::Pinch { scale } => {
                let moves = self.squeeze.pinch(scale);
                return self.touch(moves);
            }
            Input::PinchEnd { done: false } => return self.squeeze.released(Instant::now()),
            Input::PinchEnd { done: true } => {
                let up = self.squeeze.done();
                self.touch(up.into_iter().collect());
                // Once KWin read the fingers lift, which it does in a moment.
                self.touchpad_goes = self.touchpad.as_ref().map(|_| Instant::now() + TOUCHPAD_LINGERS);
                return;
            }
            _ => {}
        }
        match &self.state {
            State::Running { session } => {
                let session = session.clone();
                self.inject(&session, peer, input);
            }
            State::Starting { .. } => self.hold(peer, input),
            // Input after the desktop closed for idleness opens it again.
            State::Closed if self.shared.supported.load(Relaxed) => {
                self.hold(peer, input);
                self.begin();
            }
            State::Closed | State::Failed(_) => {}
        }
    }

    /// Keeps what matters until the desktop is ready. Motion that old would only jump.
    fn hold(&mut self, peer: PeerId, input: Input) {
        if !matches!(input, Input::Move { .. } | Input::Scroll { .. }) && self.held_back.len() < HOLD_AT_MOST {
            self.held_back.push_back((peer, input));
        }
    }

    fn token(&mut self) -> String {
        self.tokens += 1;
        format!("orither{}_{}", std::process::id(), self.tokens)
    }

    fn request(&self, method: &str, arguments: impl AppendAll) -> Result<String> {
        let portal = self.bus.with_proxy(DESKTOP, DESKTOP_PATH, CALL_TIMEOUT);
        let (request,): (Path<'static>,) = portal.method_call(REMOTE_DESKTOP, method, arguments)?;
        Ok(request.to_string())
    }

    fn begin(&mut self) {
        // Before the dialog can be there.
        self.phone.control_asked.store(true, Relaxed);
        let mut options = PropMap::new();
        option(&mut options, "handle_token", self.token());
        option(&mut options, "session_handle_token", self.token());
        match self.request("CreateSession", (options,)) {
            Ok(request) => self.state = State::Starting { step: Step::Create, request, session: None },
            Err(err) => {
                tracing::warn!("creating a remote desktop session: {err:#}");
                self.fail(FAILED);
            }
        }
    }

    fn select(&mut self, session: Path<'static>) -> Result<()> {
        let mut options = PropMap::new();
        option(&mut options, "handle_token", self.token());
        option(&mut options, "types", self.devices);
        if self.version >= 2 {
            option(&mut options, "persist_mode", PERSIST_UNTIL_REVOKED);
            if let Some(token) = preferences::read::<String>(&self.phone.app, TOKEN) {
                option(&mut options, "restore_token", token);
            }
        }
        let request = self.request("SelectDevices", (session.clone(), options))?;
        self.state = State::Starting { step: Step::Select, request, session: Some(session) };
        Ok(())
    }

    /// Without a token that still holds, this is when the desktop asks the user.
    fn start(&mut self, session: Path<'static>) -> Result<()> {
        let mut options = PropMap::new();
        option(&mut options, "handle_token", self.token());
        let request = self.request("Start", (session.clone(), "", options))?;
        self.state = State::Starting { step: Step::Start, request, session: Some(session) };
        Ok(())
    }

    fn answered(&mut self, response: Response) {
        let State::Starting { step, request, session } = &self.state else { return };
        if *request != response.request {
            return;
        }
        let (step, session) = (*step, session.clone());
        let next = match (response.code, step, session.clone()) {
            (ALLOWED, Step::Create, _) => response.session.ok_or_else(|| anyhow!("no session")).and_then(object).and_then(|session| self.select(session)),
            (ALLOWED, Step::Select, Some(session)) => self.start(session),
            (ALLOWED, Step::Start, Some(session)) => {
                self.started(session, response.token);
                Ok(())
            }
            (REFUSED_BY_USER, ..) => Err(anyhow!(REFUSED)),
            (code, ..) => Err(anyhow!("the portal answered {code}")),
        };
        if let Err(err) = next {
            if let Some(session) = &session {
                self.close_session(session);
            }
            if response.code == REFUSED_BY_USER {
                self.fail(REFUSED);
            } else {
                tracing::warn!("starting remote input: {err:#}");
                self.fail(FAILED);
            }
        }
    }

    fn started(&mut self, session: Path<'static>, token: Option<String>) {
        // A token is good for one start, so each start leaves the next one.
        if let Some(token) = token {
            preferences::write(&self.phone.app, TOKEN, &token);
        }
        self.state = State::Running { session };
        self.last_input = Instant::now();
        self.set_active(true);
        self.waiting.drain(..).for_each(|reply| drop(reply.send(Ok(()))));
        for (peer, input) in std::mem::take(&mut self.held_back) {
            self.follow(Order::Input(peer, input));
        }
    }

    fn fail(&mut self, why: &'static str) {
        self.state = State::Failed(why);
        self.held_back.clear();
        self.pressed = Pressed::default();
        self.waiting.drain(..).for_each(|reply| drop(reply.send(Err(why.into()))));
        self.set_active(false);
    }

    /// The desktop ended a session, usually because the user stopped it there.
    fn closed(&mut self, closed: &str) {
        match &self.state {
            State::Running { session } if &**session == closed => self.fail(STOPPED),
            State::Starting { session: Some(session), .. } if &**session == closed => self.fail(FAILED),
            _ => {}
        }
    }

    fn close(&mut self) {
        if let State::Running { session } = &self.state {
            let session = session.clone();
            self.release(None);
            self.close_session(&session);
        } else if let State::Starting { session: Some(session), .. } = &self.state {
            let session = session.clone();
            self.close_session(&session);
        }
        let up = self.squeeze.done();
        self.touch(up.into_iter().collect());
        self.touchpad = None;
        self.touchpad_goes = None;
        self.state = State::Closed;
        self.held_back.clear();
        self.waiting.drain(..).for_each(|reply| drop(reply.send(Err(FAILED.into()))));
        self.set_active(false);
    }

    fn close_session(&self, session: &Path<'static>) {
        let session = self.bus.with_proxy(DESKTOP, session.clone(), CLOSE_TIMEOUT);
        if let Err(err) = session.method_call::<(), _, _, _>(SESSION, "Close", ()) {
            tracing::debug!("closing the remote desktop session: {err}");
        }
    }

    fn set_active(&self, active: bool) {
        if self.shared.active.swap(active, Relaxed) != active {
            self.phone.tell_ui("input", "state", self.shared.state());
        }
    }

    /// Sends one input call and waits until the portal has passed it on, so that the
    /// next one cannot overtake it. A session that went away says so with `Closed`.
    fn notify(&self, method: &str, arguments: impl AppendAll) {
        let mut message = Message::new_method_call(DESKTOP, DESKTOP_PATH, REMOTE_DESKTOP, method).expect("valid names");
        message.append_all(arguments);
        if let Err(err) = self.bus.channel().send_with_reply_and_block(message, INPUT_TIMEOUT) {
            tracing::debug!("{method}: {err}");
        }
    }

    fn inject(&mut self, session: &Path<'static>, peer: PeerId, input: Input) {
        // A click or a key after a pinch must not come with Meta and Ctrl held.
        if !matches!(input, Input::Zoom { .. }) {
            self.end_pinch();
        }
        let session = session.clone();
        match input {
            Input::Move { dx, dy } => self.notify("NotifyPointerMotion", (session, PropMap::new(), dx, dy)),
            Input::Button { button, down } => self.button(session, button_code(button), down.then_some(peer)),
            Input::Click(button) => {
                self.button(session.clone(), button_code(button), Some(peer));
                self.button(session, button_code(button), None);
            }
            Input::Scroll { dx, dy, end } => {
                let mut options = PropMap::new();
                if end {
                    option(&mut options, "finish", true);
                }
                self.notify("NotifyPointerAxis", (session, options, axis(dx), axis(dy)));
            }
            Input::Text(text) => {
                for keysym in text.chars().filter_map(keysym) {
                    // The question about the phone may come up in the middle of a long text.
                    if self.phone.ignored.has(&peer) {
                        break;
                    }
                    let keysym = keysym as i32;
                    self.notify("NotifyKeyboardKeysym", (session.clone(), PropMap::new(), keysym, PRESSED));
                    self.notify("NotifyKeyboardKeysym", (session.clone(), PropMap::new(), keysym, RELEASED));
                }
            }
            Input::Key { key, down } => {
                let code = keycode(key);
                if down != Some(false) {
                    self.key(session.clone(), code, Some(peer));
                }
                if down != Some(true) {
                    self.key(session, code, None);
                }
            }
            Input::Zoom { steps } => self.zoom(&session, peer, steps, Magnifier::of_this_desktop()),
            // The touchpad's, which `input` handles before anything reaches the portal.
            Input::Pinch { .. } | Input::PinchEnd { .. } | Input::PinchReady => {}
        }
    }

    /// Zooms with the desktop's own shortcut. The modifiers the phone does not hold already
    /// stay down for the rest of the pinch ([`Self::end_pinch`]), so its steps come as one
    /// gesture, as from a wheel turned with them held.
    fn zoom(&mut self, session: &Path<'static>, peer: PeerId, steps: i32, magnifier: Magnifier) {
        let (modifiers, step) = zoom_keys(magnifier, steps);
        if self.pinch.is_none() {
            let pressing: Vec<i32> = modifiers.iter().copied().filter(|code| !self.pressed.keys.has(*code)).collect();
            for code in &pressing {
                self.key(session.clone(), *code, Some(peer));
            }
            self.pinch = Some((pressing, Instant::now()));
        }
        if let Some((_, last)) = self.pinch.as_mut() {
            *last = Instant::now();
        }
        for _ in 0..steps.unsigned_abs() {
            match step {
                ZoomStep::Key(code) => {
                    self.key(session.clone(), code, Some(peer));
                    self.key(session.clone(), code, None);
                }
                // One event a step: KWin zooms a step for each axis event, however far it goes.
                ZoomStep::Wheel(notch) => self.notify("NotifyPointerAxisDiscrete", (session.clone(), PropMap::new(), VERTICAL, notch)),
            }
        }
    }

    /// Makes the touchpad as zooming starts, for KWin to have taken it up by the first pinch.
    fn make_touchpad(&mut self) {
        self.touchpad_goes = None;
        if self.touchpad.is_some() {
            return;
        }
        match Touchpad::create() {
            Ok(made) => self.touchpad = Some(made),
            Err(err) => tracing::warn!("no touchpad for zooming: {err}"),
        }
    }

    /// Moves the touchpad's fingers, making it if zooming started without saying so.
    fn touch(&mut self, moves: Vec<touchpad::Fingers>) {
        if moves.is_empty() {
            return;
        }
        self.make_touchpad();
        let Some(touchpad) = self.touchpad.as_mut() else {
            self.squeeze = Squeeze::default();
            return;
        };
        touchpad.wait_taken_up(&self.bus);
        for fingers in moves {
            if let Err(err) = touchpad.apply(fingers) {
                tracing::warn!("the zoom touchpad: {err}");
                self.touchpad = None;
                self.squeeze = Squeeze::default();
                return;
            }
        }
    }

    /// Lets go of the modifiers a pinch pressed.
    fn end_pinch(&mut self) {
        let Some((held, _)) = self.pinch.take() else { return };
        let State::Running { session } = &self.state else { return };
        let session = session.clone();
        for code in held.iter().rev() {
            self.key(session.clone(), *code, None);
        }
    }

    /// Pressed by a phone, or let go of.
    fn button(&mut self, session: Path<'static>, code: i32, by: Option<PeerId>) {
        self.pressed.buttons.note(code, by);
        self.notify("NotifyPointerButton", (session, PropMap::new(), code, if by.is_some() { PRESSED } else { RELEASED }));
    }

    fn key(&mut self, session: Path<'static>, code: i32, by: Option<PeerId>) {
        self.pressed.keys.note(code, by);
        self.notify("NotifyKeyboardKeycode", (session, PropMap::new(), code, if by.is_some() { PRESSED } else { RELEASED }));
    }

    /// Lets go of what `whose` phone holds down, or every phone.
    fn release(&mut self, whose: Option<&PeerId>) {
        if whose.is_none_or(|peer| self.controller.as_ref() == Some(peer)) {
            // Its modifiers are among the keys held, and come up with them.
            self.pinch = None;
            let up = self.squeeze.done();
            self.touch(up.into_iter().collect());
        }
        let State::Running { session } = &self.state else { return };
        let session = session.clone();
        let (keys, buttons) = (self.pressed.keys.take(whose), self.pressed.buttons.take(whose));
        keys.into_iter().for_each(|code| self.key(session.clone(), code, None));
        buttons.into_iter().for_each(|code| self.button(session.clone(), code, None));
    }
}

/// What a pinch zooms here.
pub const PINCH_ZOOMS: &str = "screen";

/// Whether pinching zooms smoothly here: on KDE, where Orither can make a touchpad to pinch.
pub fn smooth_zoom() -> bool {
    Magnifier::of_this_desktop() == Magnifier::Kwin && touchpad::possible()
}

/// How much one zoom step zooms on this desktop, for the phone to fit its pinch to: KWin's
/// own setting (`ZoomFactor` in kwinrc's `Effect-zoom`, 1.2 unless changed). GNOME's magnifier
/// is taken to step about as much.
pub fn zoom_step() -> f64 {
    let configured = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".config")))
        .and_then(|folder| std::fs::read_to_string(folder.join("kwinrc")).ok())
        .and_then(|kwinrc| kwin_zoom_factor(&kwinrc));
    configured.unwrap_or(KWIN_ZOOM_FACTOR)
}

/// `ZoomFactor` in kwinrc's `[Effect-zoom]`, where it is set and sensible.
fn kwin_zoom_factor(kwinrc: &str) -> Option<f64> {
    let mut in_zoom = false;
    for line in kwinrc.lines().map(str::trim) {
        if line.starts_with('[') {
            in_zoom = line == "[Effect-zoom]";
        } else if in_zoom && let Some(value) = line.strip_prefix("ZoomFactor=") {
            return value.trim().parse::<f64>().ok().filter(|factor| (1.01..=10.0).contains(factor));
        }
    }
    None
}

/// Why this desktop never lets anything control it, though its portal offers to.
fn refuses_always() -> Option<&'static str> {
    is_kde_on_x11().then_some(KDE_ON_X11)
}

/// Which shortcut zooms the screen: KWin's zoom effect takes Meta+Ctrl and the wheel, and
/// GNOME's magnifier Super+Alt and = or -. Other desktops are taken for KDE's.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Magnifier {
    Kwin,
    Gnome,
}

impl Magnifier {
    fn of_this_desktop() -> Self {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        if desktop.split(':').any(|name| name.eq_ignore_ascii_case("GNOME")) { Self::Gnome } else { Self::Kwin }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ZoomStep {
    Key(i32),
    /// Wheel notches, negative up.
    Wheel(i32),
}

/// The modifiers to hold, and what to do once a step, to zoom in for positive `steps`.
fn zoom_keys(magnifier: Magnifier, steps: i32) -> (&'static [i32], ZoomStep) {
    const CONTROL: i32 = 29;
    const ALT: i32 = 56;
    const META: i32 = 125;
    const MINUS: i32 = 12;
    const EQUAL: i32 = 13;
    match magnifier {
        // The wheel turned up, away from the person, zooms in, as Ctrl and the wheel do in a page.
        Magnifier::Kwin => (&[META, CONTROL], ZoomStep::Wheel(if steps > 0 { -1 } else { 1 })),
        Magnifier::Gnome => (&[META, ALT], ZoomStep::Key(if steps > 0 { EQUAL } else { MINUS })),
    }
}

/// Adds up the motion from `first`'s phone that is already waiting behind it, so that
/// waiting on the portal never lets motion fall behind the finger. Returns the order
/// to follow now, and the first one that was not motion, to follow after it.
fn coalesce(first: Order, orders: &Receiver<Order>) -> (Order, Option<Order>) {
    let Order::Input(peer, Input::Move { mut dx, mut dy }) = first else { return (first, None) };
    let mut after = None;
    while let Ok(order) = orders.try_recv() {
        match order {
            Order::Input(from, Input::Move { dx: x, dy: y }) if from == peer => {
                dx += x;
                dy += y;
            }
            order => {
                after = Some(order);
                break;
            }
        }
    }
    (Order::Input(peer, Input::Move { dx, dy }), after)
}

fn axis(pixels: f64) -> f64 {
    pixels * AXIS_PER_PIXEL
}

/// Linux evdev button codes, which the portal takes.
fn button_code(button: Button) -> i32 {
    match button {
        Button::Left => LEFT,
        Button::Right => RIGHT,
        Button::Middle => MIDDLE,
    }
}

/// Linux evdev key codes, from `input-event-codes.h`. Named keys go by code rather
/// than by symbol, so they are the same key on every layout.
fn keycode(key: Key) -> i32 {
    match key {
        Key::Escape => 1,
        Key::Backspace => 14,
        Key::Tab => 15,
        Key::Enter => 28,
        Key::Control => 29,
        Key::Shift => 42,
        Key::Alt => 56,
        Key::Space => 57,
        Key::Function(number @ 1..=10) => 58 + i32::from(number),
        Key::Function(11) => 87,
        Key::Function(_) => 88,
        Key::Home => 102,
        Key::Up => 103,
        Key::PageUp => 104,
        Key::Left => 105,
        Key::Right => 106,
        Key::End => 107,
        Key::Down => 108,
        Key::PageDown => 109,
        Key::Delete => 111,
        Key::Meta => 125,
    }
}

/// The XKB keysym that types `character`, by xkbcommon's own rules: Latin-1 as it
/// is, the older keysyms where a script has them, and Unicode keysyms otherwise. The
/// desktop looks the keysym up in the keyboard layout, whose keys carry the older
/// ones, so `€` has to be `EuroSign` and not its Unicode keysym.
fn keysym(character: char) -> Option<u32> {
    match character {
        '\n' => Some(RETURN),
        '\t' => Some(TAB),
        _ if character.is_control() => None,
        _ => Some(Keysym::from_char(character)).filter(|keysym| *keysym != Keysym::NoSymbol).map(Keysym::raw),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn types_characters_as_the_layout_has_them() {
        assert_eq!(keysym('a'), Some(0x61));
        assert_eq!(keysym('A'), Some(0x41));
        assert_eq!(keysym(' '), Some(0x20));
        assert_eq!(keysym('é'), Some(0xe9));
        assert_eq!(keysym('€'), Some(0x20ac));
        assert_eq!(keysym('ж'), Some(0x6d6));
        assert_eq!(keysym('😀'), Some(0x0101_f600));
        assert_eq!(keysym('\n'), Some(RETURN));
        assert_eq!(keysym('\t'), Some(TAB));
        assert_eq!(keysym('\r'), None);
        assert_eq!(keysym('\u{7}'), None);
    }

    #[test]
    fn named_keys_are_evdev_codes() {
        assert_eq!(keycode(Key::Enter), 28);
        assert_eq!(keycode(Key::Function(1)), 59);
        assert_eq!(keycode(Key::Function(10)), 68);
        assert_eq!(keycode(Key::Function(11)), 87);
        assert_eq!(keycode(Key::Function(12)), 88);
        assert_eq!(keycode(Key::Left), 105);
        assert_eq!(keycode(Key::Meta), 125);
        let keys = [
            Key::Enter, Key::Backspace, Key::Delete, Key::Tab, Key::Escape, Key::Space, Key::Left, Key::Right, Key::Up,
            Key::Down, Key::Home, Key::End, Key::PageUp, Key::PageDown, Key::Control, Key::Alt, Key::Shift, Key::Meta,
        ];
        let codes: HashSet<i32> = keys.into_iter().chain((1..=12).map(Key::Function)).map(keycode).collect();
        assert_eq!(codes.len(), keys.len() + 12);
    }

    #[test]
    fn zooms_with_each_desktops_own_shortcut() {
        assert_eq!(zoom_keys(Magnifier::Kwin, 2), (&[keycode(Key::Meta), keycode(Key::Control)][..], ZoomStep::Wheel(-1)));
        assert_eq!(zoom_keys(Magnifier::Kwin, -1).1, ZoomStep::Wheel(1));
        assert_eq!(zoom_keys(Magnifier::Gnome, 1), (&[keycode(Key::Meta), keycode(Key::Alt)][..], ZoomStep::Key(13)));
        assert_eq!(zoom_keys(Magnifier::Gnome, -3).1, ZoomStep::Key(12));
    }

    #[test]
    fn reads_kwins_zoom_factor() {
        assert_eq!(kwin_zoom_factor("[Effect-zoom]\nZoomFactor=1.5\n"), Some(1.5));
        assert_eq!(kwin_zoom_factor("[Plugins]\nzoomEnabled=true\n[Effect-zoom]\nMouseTracking=1\nZoomFactor=2\n"), Some(2.0));
        // Another section's, a nonsense value, or none at all.
        assert_eq!(kwin_zoom_factor("[Effect-magnifier]\nZoomFactor=1.5\n[Effect-zoom]\n"), None);
        assert_eq!(kwin_zoom_factor("[Effect-zoom]\nZoomFactor=0.5\n"), None);
        assert_eq!(kwin_zoom_factor(""), None);
    }

    #[test]
    fn a_finger_scrolls_a_notch_every_fifty_pixels() {
        assert_eq!(axis(50.0), 15.0);
        assert_eq!(axis(-100.0), -30.0);
    }

    /// The public key of RFC 8032's first Ed25519 test vector.
    fn phone() -> PeerId {
        let key = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        let bytes: Vec<u8> = (0..32).map(|at| u8::from_str_radix(&key[at * 2..at * 2 + 2], 16).unwrap()).collect();
        PeerId::from_bytes(&bytes.try_into().unwrap()).unwrap()
    }

    fn moved(order: &Order) -> Option<(f64, f64)> {
        match order {
            Order::Input(_, Input::Move { dx, dy }) => Some((*dx, *dy)),
            _ => None,
        }
    }

    #[test]
    fn motion_that_waited_goes_as_one_move_and_keeps_its_place() {
        let phone = phone();
        let (tell, orders) = mpsc::channel();
        tell.send(Order::Input(phone, Input::Move { dx: 2.0, dy: -1.0 })).unwrap();
        tell.send(Order::Input(phone, Input::Move { dx: 0.5, dy: 4.0 })).unwrap();
        tell.send(Order::Input(phone, Input::Key { key: Key::Enter, down: None })).unwrap();
        tell.send(Order::Input(phone, Input::Move { dx: 9.0, dy: 9.0 })).unwrap();
        let first = orders.recv().unwrap();
        let (now, after) = coalesce(first, &orders);
        assert_eq!(moved(&now), Some((2.5, 3.0)));
        assert!(matches!(after, Some(Order::Input(_, Input::Key { key: Key::Enter, .. }))));
        // What came after the key is still waiting, in order.
        assert_eq!(moved(&orders.try_recv().unwrap()), Some((9.0, 9.0)));
    }

    #[test]
    fn keys_are_never_merged() {
        let phone = phone();
        let (tell, orders) = mpsc::channel();
        let press = Order::Input(phone, Input::Key { key: Key::Control, down: Some(true) });
        tell.send(Order::Input(phone, Input::Text("c".into()))).unwrap();
        let (now, after) = coalesce(press, &orders);
        assert!(matches!(now, Order::Input(_, Input::Key { key: Key::Control, down: Some(true) })));
        assert!(after.is_none());
        assert!(matches!(orders.try_recv().unwrap(), Order::Input(_, Input::Text(_))));
    }

    #[test]
    fn buttons_are_evdev_codes() {
        assert_eq!([Button::Left, Button::Right, Button::Middle].map(button_code), [0x110, 0x111, 0x112]);
    }
}
