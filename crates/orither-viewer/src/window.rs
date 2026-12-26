//! The window itself: video comes in on one thread, input goes out on another,
//! and the event loop in between draws the newest picture.

use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use orither_link::rate::{BitRate, Lateness};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{Icon, Window, WindowId},
};

use crate::{
    control,
    decode::{Frame, H264},
    input::Input,
    place,
    render::{Renderer, Viewport},
    stats::{Drawing, Stats},
    stream::{Packet, Reader},
};

/// Waits for a window drag to settle before the phone redraws at the new size.
const RESIZE_SETTLES: Duration = Duration::from_millis(180);
const START_SIZE: LogicalSize<u32> = LogicalSize::new(420, 880);
const FLEX_START_SIZE: LogicalSize<u32> = LogicalSize::new(1100, 720);
const SHARE_OF_SCREEN: f64 = 0.85;
/// How often the window may ask for a fresh key frame after the phone dropped
/// pictures. The phone says so again while it still waits for one.
const RESETS_APART: Duration = Duration::from_secs(1);

pub struct Options {
    pub title: String,
    /// What the desktop knows this window by, tying it to its `.desktop` file.
    pub app_id: String,
    /// An app's own. The phone's screen shows Orither's.
    pub icon: Option<PathBuf>,
    /// Whether the phone's display follows the size of the window.
    pub flex: bool,
    /// The bit rate the phone's video starts at, which the window may lower and raise
    /// again to fit the link, or 0 to leave it as it is.
    pub bit_rate: u32,
}

impl Options {
    /// How one process asks another for this window, read back by [`Self::from_args`].
    pub fn to_args(&self) -> Vec<String> {
        let icon = self.icon.as_ref().map(|icon| icon.to_string_lossy().into_owned());
        let flex = if self.flex { "flex" } else { "fixed" };
        vec![self.title.clone(), self.app_id.clone(), icon.unwrap_or_default(), flex.to_owned(), self.bit_rate.to_string()]
    }

    pub fn from_args(mut args: impl Iterator<Item = String>) -> Option<Self> {
        let (title, app_id, icon, flex) = (args.next()?, args.next()?, args.next()?, args.next()?);
        let icon = (!icon.is_empty()).then(|| icon.into());
        let bit_rate = args.next().and_then(|rate| rate.parse().ok()).unwrap_or(0);
        Some(Self { title, app_id, icon, flex: flex == "flex", bit_rate })
    }
}

enum Wake {
    Picture,
    Size(u32, u32),
    Lost,
    Back,
    Ended,
}

type Latest = Arc<Mutex<Option<Frame>>>;

fn receive(
    input: impl Read,
    latest: &Latest,
    wake: &EventLoopProxy<Wake>,
    control: &Sender<Vec<u8>>,
    bit_rate: u32,
) -> Result<()> {
    let mut reader = Reader::new(input)?;
    let mut decoder = H264::new()?;
    let mut stats = Stats::new("window");
    let mut reset_at: Option<Instant> = None;
    let (mut rate, mut lateness) = (BitRate::new(bit_rate, Instant::now()), Lateness::default());
    while let Some(packet) = reader.next_packet()? {
        match packet {
            Packet::Session { width, height } => {
                let _ = wake.send_event(Wake::Size(width, height));
            }
            // A key frame comes sooner when asked for, but each one costs a lot of the link.
            Packet::Skipped => {
                // A lower bit rate first, so that the fresh key frame comes at it.
                let changed = rate.as_mut().and_then(|rate| rate.dropped(Instant::now()));
                set_rate(control, &stats, changed, "the phone dropped pictures");
                if reset_at.is_none_or(|at| at.elapsed() >= RESETS_APART) {
                    reset_at = Some(Instant::now());
                    let _ = control.send(control::reset_video());
                }
            }
            Packet::Lost => {
                let _ = wake.send_event(Wake::Lost);
            }
            Packet::Here => {
                let _ = wake.send_event(Wake::Back);
            }
            // Another capture, with a clock and an encoder of its own.
            Packet::Back { bit_rate } => {
                (decoder, stats, reset_at) = (H264::new()?, Stats::new("window"), None);
                (rate, lateness) = (BitRate::new(bit_rate, Instant::now()), Lateness::default());
                let _ = wake.send_event(Wake::Back);
            }
            Packet::Media { config, key, pts, data } => {
                if !config {
                    stats.arrived(pts, key, data.len());
                    let now = Instant::now();
                    let late = lateness.arrived(pts, now);
                    let changed = rate.as_mut().and_then(|rate| rate.arrived(late, now));
                    set_rate(control, &stats, changed, "to fit how pictures arrive");
                }
                let decoding = Instant::now();
                let decoded = decoder.decode(&data)?;
                stats.decoded(decoding.elapsed());
                if let Some(frame) = decoded {
                    *latest.lock().unwrap() = Some(frame);
                    let _ = wake.send_event(Wake::Picture);
                }
            }
        }
    }
    Ok(())
}

/// Asks the phone for a new bit rate, when there is one.
fn set_rate(control: &Sender<Vec<u8>>, stats: &Stats, bit_rate: Option<u32>, why: &str) {
    if let Some(bit_rate) = bit_rate {
        stats.note(&format!("bit rate {} kbit/s, {why}", bit_rate / 1000));
        let _ = control.send(control::set_video_bit_rate(bit_rate));
    }
}

/// Writes on a thread of its own, so that a slow link never stalls the window.
fn start_control() -> Sender<Vec<u8>> {
    let (sender, messages) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {
        let mut output = io::stdout().lock();
        while let Ok(message) = messages.recv() {
            if output.write_all(&message).and_then(|()| output.flush()).is_err() {
                break;
            }
        }
    });
    sender
}

/// Orither's own, for the phone's screen. Windows shows a blank one where a window has none.
const OWN_ICON: &[u8] = include_bytes!("../../../desktop/src-tauri/icons/128x128.png");

fn load_icon(path: Option<&Path>) -> Result<Icon> {
    match path {
        Some(path) => read_icon(io::BufReader::new(File::open(path)?)),
        None => read_icon(io::Cursor::new(OWN_ICON)),
    }
}

fn read_icon(png: impl io::BufRead + io::Seek) -> Result<Icon> {
    let mut reader = png::Decoder::new(png).read_info()?;
    let mut pixels = vec![0; reader.output_buffer_size().context("icon too large")?];
    let info = reader.next_frame(&mut pixels)?;
    pixels.truncate(info.buffer_size());
    Ok(Icon::from_rgba(pixels, info.width, info.height)?)
}

struct Viewer {
    options: Options,
    latest: Latest,
    control: Sender<Vec<u8>>,
    input: Input,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    video: (u32, u32),
    fitted: bool,
    resize_at: Option<Instant>,
    /// Whether the phone is out of reach. Nothing said meanwhile is for the capture that comes next.
    lost: bool,
    failure: Option<anyhow::Error>,
    drawing: Drawing,
}

impl Viewer {
    fn viewport(&self) -> Viewport {
        let size = self.window.as_ref().map_or(PhysicalSize::new(1, 1), |window| window.inner_size());
        Viewport::fit(size, self.video)
    }

    fn send(&self, messages: Vec<Vec<u8>>) {
        if self.lost {
            return;
        }
        for message in messages {
            let _ = self.control.send(message);
        }
    }

    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let size = if self.options.flex { FLEX_START_SIZE } else { START_SIZE };
        let mut attributes = Window::default_attributes().with_title(&self.options.title).with_inner_size(size);
        // Windows shows it once it is in its place, and elsewhere the desktop places it by its size.
        #[cfg(windows)]
        {
            attributes = attributes.with_visible(false);
        }
        #[cfg(not(windows))]
        {
            attributes = attributes.with_inner_size(self.start_size(event_loop, size));
        }
        let icon = load_icon(self.options.icon.as_deref()).ok();
        // Windows shows the big icon in Alt+Tab, where the small one would be blurred up to size.
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes = attributes.with_taskbar_icon(icon.clone());
        }
        attributes = attributes.with_window_icon(icon);
        #[cfg(target_os = "linux")]
        {
            use winit::platform::{wayland::WindowAttributesExtWayland, x11::WindowAttributesExtX11};
            let name = &self.options.app_id;
            attributes = WindowAttributesExtWayland::with_name(attributes, name, name);
            attributes = WindowAttributesExtX11::with_name(attributes, name, name);
        }
        let window = Arc::new(event_loop.create_window(attributes).context("opening the window")?);
        #[cfg(windows)]
        {
            let wanted: PhysicalSize<f64> = size.to_physical(window.scale_factor());
            self.settle(&window, (wanted.width, wanted.height));
            window.set_visible(true);
        }
        // Before the first size, as the screen's scale decides how large Android draws the app.
        if self.options.flex {
            self.send(vec![control::screen_scale(window.scale_factor())]);
        }
        self.renderer = Some(Renderer::new(window.clone())?);
        self.window = Some(window);
        Ok(())
    }

    /// `wanted` within `room`. A phone keeps its shape, and an app takes any.
    fn sized(&self, wanted: (f64, f64), room: (u32, u32)) -> (u32, u32) {
        if self.options.flex { place::cut(wanted, room) } else { place::shaped(wanted, room) }
    }

    /// The size to open at on the smallest of the screens, since nothing says yet on which.
    #[cfg(not(windows))]
    fn start_size(&self, event_loop: &ActiveEventLoop, wanted: LogicalSize<u32>) -> LogicalSize<u32> {
        let rooms = event_loop.available_monitors().map(|screen| screen.size().to_logical::<f64>(screen.scale_factor()));
        let Some(room) = rooms.filter(|room| room.height >= 1.0).min_by(|a, b| a.height.total_cmp(&b.height)) else { return wanted };
        let room = ((room.width * SHARE_OF_SCREEN) as u32, (room.height * SHARE_OF_SCREEN) as u32);
        self.sized((wanted.width.into(), wanted.height.into()), room).into()
    }

    /// Makes the window as large as `wanted`, as far as its screen has room for all of it, and
    /// moves it in where it would reach under the taskbar or past the screen's edge.
    #[cfg(windows)]
    fn settle(&mut self, window: &Window, wanted: (f64, f64)) {
        let (outer, inner) = (window.outer_size(), window.inner_size());
        let frame = (outer.width.saturating_sub(inner.width), outer.height.saturating_sub(inner.height));
        let Some(area) = window.current_monitor().and_then(|screen| place::work_area(&screen)) else { return };
        let (width, height) = self.sized(wanted, area.inside(frame));
        self.ask_size(window, PhysicalSize::new(width, height));
        if let Ok(at) = window.outer_position() {
            let held = area.hold((at.x, at.y), (width + frame.0, height + frame.1));
            if held != (at.x, at.y) {
                window.set_outer_position(winit::dpi::PhysicalPosition::new(held.0, held.1));
            }
        }
    }

    /// Where the desktop places windows, only the size is asked for.
    #[cfg(not(windows))]
    fn settle(&mut self, window: &Window, wanted: (f64, f64)) {
        let screen = window.current_monitor().map(|screen| screen.size());
        let share = |side: u32| (f64::from(side) * SHARE_OF_SCREEN) as u32;
        let room = screen.map_or((u32::MAX, u32::MAX), |screen| (share(screen.width), share(screen.height)));
        let (width, height) = self.sized(wanted, room);
        self.ask_size(window, PhysicalSize::new(width, height));
    }

    /// Where the window itself decides its size, as on Wayland, it has it at once, and no event says so.
    fn ask_size(&mut self, window: &Window, size: PhysicalSize<u32>) {
        if let Some(size) = window.request_inner_size(size) {
            self.resized(size);
        }
    }

    /// Draws at the window's new size from here on.
    fn resized(&mut self, size: PhysicalSize<u32>) {
        if let Some(renderer) = &mut self.renderer {
            renderer.resize(size);
        }
        if self.options.flex {
            self.resize_at = Some(Instant::now() + RESIZE_SETTLES);
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Gives a mirrored phone a window of its own shape, once, at a sensible size.
    fn fit_window(&mut self, event_loop: &ActiveEventLoop) {
        let Some(window) = self.window.clone() else { return };
        if self.fitted || self.options.flex || self.video.1 == 0 {
            return;
        }
        self.fitted = true;
        let screen = window.current_monitor().or_else(|| event_loop.primary_monitor());
        let room = screen.map_or(1000, |screen| screen.size().height);
        let height = f64::from(room) * SHARE_OF_SCREEN;
        let width = height * f64::from(self.video.0) / f64::from(self.video.1);
        self.settle(&window, (width, height));
    }

    /// The phone went out of reach, or is back.
    fn set_lost(&mut self, lost: bool) {
        self.lost = lost;
        // The new capture has the size that the window had at first.
        if !lost && self.options.flex {
            self.resize_at = Some(Instant::now());
        }
        let Some(window) = &self.window else { return };
        window.set_title(&if lost { format!("{} · Reconnecting…", self.options.title) } else { self.options.title.clone() });
        window.request_redraw();
    }

    fn draw(&mut self) {
        let viewport = self.viewport();
        let Some(renderer) = &mut self.renderer else { return };
        let started = Instant::now();
        let fresh = self.latest.lock().unwrap().take();
        if let Some(frame) = &fresh {
            renderer.upload(frame);
        }
        if let Err(err) = renderer.draw(viewport, self.lost) {
            self.failure = Some(err);
        }
        if fresh.is_some() {
            self.drawing.drew(started.elapsed());
        }
    }
}

impl ApplicationHandler<Wake> for Viewer {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none()
            && let Err(err) = self.open(event_loop)
        {
            self.failure = Some(err);
            event_loop.exit();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, wake: Wake) {
        match wake {
            Wake::Picture => {
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            Wake::Size(width, height) => {
                self.video = (width, height);
                self.fit_window(event_loop);
            }
            Wake::Lost => self.set_lost(true),
            Wake::Back => self.set_lost(false),
            Wake::Ended => event_loop.exit(),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let viewport = self.viewport();
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::Resized(size) => self.resized(size),
            WindowEvent::ModifiersChanged(modifiers) => self.input.modifiers(modifiers.state()),
            WindowEvent::CursorMoved { position, .. } => {
                let messages = self.input.moved(position.x, position.y, viewport);
                self.send(messages);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let messages = self.input.button(button, state, viewport);
                self.send(messages);
            }
            WindowEvent::MouseWheel { delta, .. } => self.send(self.input.wheel(delta, viewport)),
            WindowEvent::KeyboardInput { event, .. } => self.send(self.input.key(&event)),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(when) = self.resize_at else {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        };
        if Instant::now() < when {
            event_loop.set_control_flow(ControlFlow::WaitUntil(when));
            return;
        }
        self.resize_at = None;
        if let Some(window) = &self.window {
            self.send(sized(window.inner_size()).into_iter().collect());
        }
    }
}

/// What tells the phone that an app's display is to have the window's size. Windows gives a minimised window none,
/// and a display without a size would end the capture: the app keeps the one it has until the window is back.
fn sized(window: PhysicalSize<u32>) -> Option<Vec<u8>> {
    (window.width > 0 && window.height > 0).then(|| control::resize_display(window.width as u16, window.height as u16))
}

/// Shows the video from stdin until it ends or the user closes the window.
pub fn run(options: Options) -> Result<()> {
    #[cfg(windows)]
    take_app_id(&options);
    let event_loop = EventLoop::<Wake>::with_user_event().build().context("reaching the display")?;
    let wake = event_loop.create_proxy();
    let latest = Latest::default();

    let incoming = latest.clone();
    let bit_rate = options.bit_rate;
    let control = start_control();
    let asking = control.clone();
    thread::spawn(move || {
        if let Err(err) = receive(io::stdin().lock(), &incoming, &wake, &asking, bit_rate) {
            eprintln!("video stream: {err:#}");
        }
        let _ = wake.send_event(Wake::Ended);
    });

    let mut viewer = Viewer {
        options,
        latest,
        control,
        input: Input::default(),
        window: None,
        renderer: None,
        video: (0, 0),
        fitted: false,
        resize_at: None,
        lost: false,
        failure: None,
        drawing: Drawing::new(),
    };
    event_loop.run_app(&mut viewer).context("running the window")?;
    viewer.failure.map_or(Ok(()), Err)
}

/// Windows groups windows on the taskbar by their process's app id, the way Linux
/// desktops go by `app_id`. An app's window takes the id of the Start-menu shortcut
/// Orither wrote for it, so it gets a button of its own with the shortcut's name and
/// icon, which pins as that shortcut. Only an app has an icon, and a shortcut: the
/// phone's mirror keeps Orither's id, and so Orither's button. This has to happen
/// before the first window opens.
#[cfg(windows)]
fn take_app_id(options: &Options) {
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;

    if options.icon.is_none() || options.app_id.is_empty() {
        return;
    }
    let id: Vec<u16> = options.app_id.encode_utf16().chain([0]).collect();
    // SAFETY: `id` ends with a zero and outlives the call, which copies it.
    let result = unsafe { SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
    if result < 0 {
        eprintln!("taking the app id {}: error {result:#010x}", options.app_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_survive_the_trip_between_processes() {
        let options = Options { title: "Maps".into(), app_id: "orither-maps".into(), icon: None, flex: true, bit_rate: 6_000_000 };
        let back = Options::from_args(options.to_args().into_iter()).unwrap();
        assert_eq!((back.title.as_str(), back.app_id.as_str()), ("Maps", "orither-maps"));
        assert!(back.icon.is_none() && back.flex);
        assert_eq!(back.bit_rate, 6_000_000);
    }

    #[test]
    fn a_minimised_window_asks_for_no_display_without_a_size() {
        assert_eq!(sized(PhysicalSize::new(1100, 720)), Some(control::resize_display(1100, 720)));
        assert_eq!(sized(PhysicalSize::new(0, 0)), None);
    }

    #[test]
    fn a_window_without_an_app_shows_orithers_icon() {
        assert!(load_icon(None).is_ok());
    }
}
