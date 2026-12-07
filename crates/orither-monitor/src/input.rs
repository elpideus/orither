//! Touch, pen and mouse from the phone, onto the virtual output, over libei.
//!
//! The portal's `ConnectToEIS` socket leads to the compositor's EIS server. KWin offers an
//! "absolute device" with a region per output, and gives each region the output's name as
//! its `mapping_id`, the same id the portal put on the stream. So a touch at a fraction of
//! the phone's screen lands at that fraction of exactly this output, wherever the person
//! moved it. KWin replaces the device when outputs change (a resize, a new layout); the
//! region is found again each time.
//!
//! The portal's own `NotifyTouch*` calls are no substitute on KDE: they ignore their stream
//! argument and land in global coordinates.

use std::{
    collections::HashMap,
    os::{
        fd::{AsFd, AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow, bail};
use reis::{Interface, PendingRequestResult, ei};

/// One input record from the phone. Positions are fractions of the monitor, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    TouchDown { slot: u32, x: f32, y: f32 },
    TouchMove { slot: u32, x: f32, y: f32 },
    TouchUp { slot: u32 },
    TouchCancel { slot: u32 },
    /// A mouse, or a pen while neither the portal nor KWin has a tablet tool.
    PointerMove { x: f32, y: f32 },
    /// A Linux button code (`BTN_LEFT` is 0x110).
    Button { code: u32, pressed: bool },
    Scroll { dx: f32, dy: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

impl Region {
    /// Logical pixels in the compositor's space, kept inside the output.
    pub fn place(&self, x: f32, y: f32) -> (f32, f32) {
        let inside = |fraction: f32, size: u32| fraction.clamp(0.0, 1.0) * (size.max(1) - 1) as f32;
        (self.x as f32 + inside(x, self.width), self.y as f32 + inside(y, self.height))
    }
}

#[derive(Default)]
struct DeviceData {
    name: Option<String>,
    regions: Vec<(Option<String>, Region)>,
    next_mapping_id: Option<String>,
    interfaces: HashMap<String, reis::Object>,
    done: bool,
    resumed: bool,
    emulating: bool,
}

impl DeviceData {
    fn interface<T: Interface>(&self) -> Option<T> {
        self.interfaces.get(T::NAME)?.clone().downcast()
    }
}

pub struct Eis {
    context: ei::Context,
    name: String,
    mapping_id: String,
    serial: u32,
    sequence: u32,
    connected: bool,
    devices: HashMap<ei::Device, DeviceData>,
    /// What each seat offers that this needs.
    capabilities: HashMap<ei::Seat, u64>,
    /// The device whose region is the monitor.
    target: Option<ei::Device>,
    /// Touches down now, to lift if the device goes away under them.
    down: Vec<u32>,
}

/// Microseconds on CLOCK_MONOTONIC, which libei timestamps use.
fn now_us() -> u64 {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: a valid clock and a valid pointer.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) };
    time.tv_sec as u64 * 1_000_000 + time.tv_nsec as u64 / 1000
}

impl Eis {
    /// Speaks libei as a sender on the portal's socket, for the output named `mapping_id`.
    pub fn connect(socket: OwnedFd, name: &str, mapping_id: &str) -> Result<Self> {
        let context = ei::Context::new(UnixStream::from(socket)).context("libei")?;
        let eis = Self {
            context,
            name: name.into(),
            mapping_id: mapping_id.into(),
            serial: 0,
            sequence: 0,
            connected: false,
            devices: HashMap::new(),
            capabilities: HashMap::new(),
            target: None,
            down: Vec::new(),
        };
        eis.context.flush().map_err(|err| anyhow!("libei: {err}"))?;
        Ok(eis)
    }

    /// Waits until the device for the monitor can take input.
    pub fn ready_within(&mut self, within: Duration) -> Result<Region> {
        let until = Instant::now() + within;
        loop {
            if let Some(region) = self.region() {
                return Ok(region);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                bail!("no libei region named {} ({})", self.mapping_id, self.describe());
            }
            self.dispatch(left.min(Duration::from_millis(100)))?;
        }
    }

    /// Every region the server offered, for diagnostics.
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        for data in self.devices.values() {
            for (id, region) in &data.regions {
                parts.push(format!(
                    "{}: {} at {},{} {}x{} scale {}",
                    data.name.as_deref().unwrap_or("?"),
                    id.as_deref().unwrap_or("-"),
                    region.x,
                    region.y,
                    region.width,
                    region.height,
                    region.scale
                ));
            }
        }
        if parts.is_empty() { "none".into() } else { parts.join("; ") }
    }

    /// The monitor's region, once its device is resumed.
    pub fn region(&self) -> Option<Region> {
        let data = self.devices.get(self.target.as_ref()?)?;
        if !data.resumed {
            return None;
        }
        data.regions.iter().find(|(id, _)| id.as_deref() == Some(&self.mapping_id)).map(|(_, region)| *region)
    }

    /// Reads what the server sent, waiting up to `within` for something to arrive.
    pub fn dispatch(&mut self, within: Duration) -> Result<()> {
        let mut poll = libc::pollfd { fd: self.context.as_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd.
        let ready = unsafe { libc::poll(&mut poll, 1, within.as_millis().min(i32::MAX as u128) as i32) };
        if ready > 0 {
            match self.context.read() {
                Ok(0) => bail!("the compositor closed libei"),
                Ok(_) => {}
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(err) => return Err(err).context("reading libei"),
            }
        }
        while let Some(event) = self.context.pending_event() {
            match event {
                PendingRequestResult::Request(event) => self.handle(event),
                PendingRequestResult::ParseError(err) => bail!("libei: {err:?}"),
                PendingRequestResult::InvalidObject(_) => {}
            }
        }
        self.context.flush().map_err(|err| anyhow!("libei: {err}"))?;
        Ok(())
    }

    fn handle(&mut self, event: ei::Event) {
        match event {
            ei::Event::Handshake(handshake, ei::handshake::Event::HandshakeVersion { .. }) => {
                handshake.handshake_version(1);
                handshake.name(&self.name);
                handshake.context_type(ei::handshake::ContextType::Sender);
                for (name, version) in [
                    (ei::Connection::NAME, ei::Connection::VERSION),
                    (ei::Callback::NAME, ei::Callback::VERSION),
                    (ei::Pingpong::NAME, ei::Pingpong::VERSION),
                    (ei::Seat::NAME, ei::Seat::VERSION),
                    (ei::Device::NAME, ei::Device::VERSION),
                    (ei::PointerAbsolute::NAME, ei::PointerAbsolute::VERSION),
                    (ei::Button::NAME, ei::Button::VERSION),
                    (ei::Scroll::NAME, ei::Scroll::VERSION),
                    (ei::Touchscreen::NAME, ei::Touchscreen::VERSION),
                ] {
                    handshake.interface_version(name, version);
                }
                handshake.finish();
            }
            ei::Event::Handshake(_, ei::handshake::Event::Connection { serial, .. }) => {
                self.serial = serial;
                self.connected = true;
            }
            ei::Event::Connection(_, ei::connection::Event::Ping { ping }) => ping.done(0),
            ei::Event::Connection(_, ei::connection::Event::Disconnected { reason, explanation, .. }) => {
                tracing::info!("libei disconnected: {reason:?} {explanation:?}");
                self.connected = false;
            }
            ei::Event::Seat(seat, ei::seat::Event::Capability { mask, interface }) => {
                // Bound on Done, once every capability is known. The bits are the server's
                // own, named by interface; binding any other is an error.
                let wanted = [ei::PointerAbsolute::NAME, ei::Touchscreen::NAME, ei::Button::NAME, ei::Scroll::NAME];
                if wanted.contains(&interface.as_str()) {
                    *self.capabilities.entry(seat).or_default() |= mask;
                }
            }
            ei::Event::Seat(seat, ei::seat::Event::Done) => {
                seat.bind(self.capabilities.get(&seat).copied().unwrap_or(0));
            }
            ei::Event::Seat(_, ei::seat::Event::Device { device }) => {
                self.devices.insert(device, DeviceData::default());
            }
            ei::Event::Device(device, event) => self.device(device, event),
            _ => {}
        }
    }

    fn device(&mut self, device: ei::Device, event: ei::device::Event) {
        let Some(data) = self.devices.get_mut(&device) else { return };
        match event {
            ei::device::Event::Name { name } => data.name = Some(name),
            ei::device::Event::RegionMappingId { mapping_id } => data.next_mapping_id = Some(mapping_id),
            ei::device::Event::Region { offset_x, offset_y, width, hight, scale } => {
                let region = Region { x: offset_x, y: offset_y, width, height: hight, scale };
                data.regions.push((data.next_mapping_id.take(), region));
            }
            ei::device::Event::Interface { object } => {
                data.interfaces.insert(object.interface().to_owned(), object);
            }
            ei::device::Event::Done => {
                data.done = true;
                let ours = data.regions.iter().any(|(id, _)| id.as_deref() == Some(&self.mapping_id));
                let absolute = data.interface::<ei::Touchscreen>().is_some() || data.interface::<ei::PointerAbsolute>().is_some();
                if ours && absolute {
                    self.target = Some(device);
                }
            }
            ei::device::Event::Resumed { serial } => {
                self.serial = serial;
                data.resumed = true;
            }
            ei::device::Event::Paused { serial } => {
                self.serial = serial;
                data.resumed = false;
                data.emulating = false;
            }
            ei::device::Event::Destroyed { serial } => {
                self.serial = serial;
                self.devices.remove(&device);
                if self.target.as_ref() == Some(&device) {
                    self.target = None;
                    self.down.clear();
                }
            }
            _ => {}
        }
    }

    /// Sends one gesture as one frame. Without a resumed device it is dropped: input that
    /// old would only surprise.
    pub fn send(&mut self, gesture: Gesture) -> Result<bool> {
        let Some(region) = self.region() else { return Ok(false) };
        let device = self.target.clone().ok_or_else(|| anyhow!("no device"))?;
        let data = self.devices.get_mut(&device).ok_or_else(|| anyhow!("no device"))?;
        if !data.emulating {
            self.sequence += 1;
            device.start_emulating(self.serial, self.sequence);
            data.emulating = true;
        }
        match gesture {
            Gesture::TouchDown { slot, x, y } | Gesture::TouchMove { slot, x, y } => {
                let Some(touch) = data.interface::<ei::Touchscreen>() else { return Ok(false) };
                let (x, y) = region.place(x, y);
                if self.down.contains(&slot) {
                    touch.motion(slot, x, y);
                } else {
                    touch.down(slot, x, y);
                    self.down.push(slot);
                }
            }
            Gesture::TouchUp { slot } | Gesture::TouchCancel { slot } => {
                let Some(touch) = data.interface::<ei::Touchscreen>() else { return Ok(false) };
                if !self.down.contains(&slot) {
                    return Ok(false);
                }
                self.down.retain(|down| *down != slot);
                // ei_touchscreen.cancel is version 2; KWin may only speak version 1.
                if matches!(gesture, Gesture::TouchCancel { .. }) && touch.version() >= 2 {
                    touch.cancel(slot);
                } else {
                    touch.up(slot);
                }
            }
            Gesture::PointerMove { x, y } => {
                let Some(pointer) = data.interface::<ei::PointerAbsolute>() else { return Ok(false) };
                let (x, y) = region.place(x, y);
                pointer.motion_absolute(x, y);
            }
            Gesture::Button { code, pressed } => {
                let Some(button) = data.interface::<ei::Button>() else { return Ok(false) };
                let state = if pressed { ei::button::ButtonState::Press } else { ei::button::ButtonState::Released };
                button.button(code, state);
            }
            Gesture::Scroll { dx, dy } => {
                let Some(scroll) = data.interface::<ei::Scroll>() else { return Ok(false) };
                scroll.scroll(dx, dy);
            }
        }
        device.frame(self.serial, now_us());
        self.context.flush().map_err(|err| anyhow!("libei: {err}"))?;
        Ok(true)
    }

    /// Lifts every touch still down, as when the phone goes away mid-gesture.
    pub fn release(&mut self) -> Result<()> {
        for slot in std::mem::take(&mut self.down) {
            self.down.push(slot);
            self.send(Gesture::TouchUp { slot })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_fractions_inside_the_region() {
        let region = Region { x: 1920, y: 0, width: 2560, height: 1600, scale: 1.0 };
        assert_eq!(region.place(0.0, 0.0), (1920.0, 0.0));
        assert_eq!(region.place(0.5, 0.5), (1920.0 + 1279.5, 799.5));
        assert_eq!(region.place(1.0, 1.0), (1920.0 + 2559.0, 1599.0));
        assert_eq!(region.place(1.5, -1.0), (1920.0 + 2559.0, 0.0));
    }
}
