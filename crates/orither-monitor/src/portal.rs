//! The monitor itself: a RemoteDesktop portal session whose ScreenCast source is of the
//! VIRTUAL type. KDE (xdg-desktop-portal-kde 6.8) and GNOME then add an output that is
//! not plugged in anywhere, stream it over PipeWire and hand out a libei socket whose
//! absolute device has a region for it.
//!
//! The order of calls is fixed by the portal: CreateSession, SelectDevices, SelectSources,
//! Start (this is when the desktop asks the user, unless a restore token still holds), then
//! OpenPipeWireRemote and ConnectToEIS. Every request answers with a `Response` signal on
//! its own object; [`Portal`] waits for those on a blocking connection, so it lives on a
//! thread of its own.
//!
//! On KDE the output is created only when the source types are exactly VIRTUAL, starts at
//! 1920×1080 and takes the size its PipeWire consumer negotiates (KWin 6.8+), so the size
//! asked for here is the caps on `pipewiresrc` ([`crate::capture`]), not a portal option.

use std::{
    os::fd::OwnedFd,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, anyhow, bail};
use dbus::{
    Message, Path,
    arg::{ArgType, PropMap, RefArg, Variant},
    blocking::{Connection, stdintf::org_freedesktop_dbus::Properties},
    message::MatchRule,
};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const DESKTOP_PATH: &str = "/org/freedesktop/portal/desktop";
const REMOTE_DESKTOP: &str = "org.freedesktop.portal.RemoteDesktop";
const SCREEN_CAST: &str = "org.freedesktop.portal.ScreenCast";
const REGISTRY: &str = "org.freedesktop.host.portal.Registry";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

pub const KEYBOARD: u32 = 1;
pub const POINTER: u32 = 2;
pub const TOUCHSCREEN: u32 = 4;
/// The source types: a monitor that is plugged in, and one the desktop makes up.
pub const MONITOR: u32 = 1;
pub const VIRTUAL: u32 = 4;
/// The cursor is drawn into the pictures. Metadata would save bandwidth, later.
pub const CURSOR_EMBEDDED: u32 = 2;
/// Asks the desktop to remember the user's answer until they take it back.
pub const PERSIST_UNTIL_REVOKED: u32 = 2;
const ALLOWED: u32 = 0;
const REFUSED_BY_USER: u32 = 1;

/// What the portal said about one stream.
#[derive(Clone, Debug, Default)]
pub struct Stream {
    /// The PipeWire node.
    pub node: u32,
    /// The node's `object.serial` (ScreenCast version 6), which `target-object` takes.
    pub serial: Option<u64>,
    /// The size the output started with; the negotiated size replaces it.
    pub size: Option<(i32, i32)>,
    pub position: Option<(i32, i32)>,
    pub source_type: Option<u32>,
    /// The output's name, which the libei region for it carries too.
    pub mapping_id: Option<String>,
}

#[derive(Debug)]
pub struct Started {
    pub session: Path<'static>,
    pub devices: u32,
    pub streams: Vec<Stream>,
    /// Good for one more start without asking; save it.
    pub restore_token: Option<String>,
}

#[derive(Debug)]
pub enum Failure {
    /// The user said no in the desktop's dialog.
    Refused,
    /// No answer came, as when nobody saw the desktop's dialog.
    Unanswered,
    /// The desktop has no VIRTUAL source or no RemoteDesktop portal.
    Unsupported,
    /// The desktop has no ScreenCast portal that shares monitors.
    NoScreens,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Failure::Refused => "the desktop's user refused",
            Failure::Unanswered => "no answer came",
            Failure::Unsupported => "the desktop cannot make a virtual monitor",
            Failure::NoScreens => "the desktop cannot share its screens",
        })
    }
}

impl std::error::Error for Failure {}

pub struct Options<'a> {
    pub devices: u32,
    pub restore_token: Option<&'a str>,
    /// How long Start may wait for the user to answer the dialog.
    pub answer_within: Duration,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Self { devices: POINTER | TOUCHSCREEN, restore_token: None, answer_within: Duration::from_secs(120) }
    }
}

pub struct Portal {
    bus: Connection,
    responses: Receiver<(String, u32, PropMap)>,
    tokens: u32,
}

/// What a desktop offers, read without opening anything or showing the user anything.
#[derive(Debug, Default)]
pub struct Offer {
    pub remote_desktop_version: u32,
    pub screen_cast_version: u32,
    pub source_types: u32,
    pub device_types: u32,
    pub cursor_modes: u32,
}

impl Offer {
    pub fn virtual_monitor(&self) -> bool {
        self.remote_desktop_version >= 2 && self.source_types & VIRTUAL != 0
    }

    /// Whether the desktop shares its monitors with a remote desktop session, and remembers
    /// that it may.
    pub fn screens(&self) -> bool {
        self.remote_desktop_version >= 2 && self.screen_cast_version >= 4 && self.source_types & MONITOR != 0 && self.device_types & POINTER != 0
    }
}

/// How to open a session of the computer's own monitors.
pub struct ScreenOptions<'a> {
    pub restore_token: Option<&'a str>,
    /// How long Start may wait for the user to answer the dialog.
    pub answer_within: Duration,
}

impl Portal {
    /// Connects, telling the portal who this is first: a host app has no app id of its own,
    /// and KDE keys its permissions and remembered output position by it.
    pub fn connect(app_id: Option<&str>) -> Result<Self> {
        let bus = Connection::new_session()?;
        if let Some(app_id) = app_id {
            let registry = bus.with_proxy(DESKTOP, DESKTOP_PATH, CALL_TIMEOUT);
            // Portals older than 1.19 have no registry; they guess the app from its cgroup.
            if let Err(err) = registry.method_call::<(), _, _, _>(REGISTRY, "Register", (app_id, PropMap::new())) {
                tracing::debug!("no host app registry: {err}");
            }
        }
        let (tell, responses) = mpsc::channel();
        bus.add_match(MatchRule::new_signal(REQUEST, "Response"), move |(code, results): (u32, PropMap), _: &Connection, message: &Message| {
            let request = message.path().map(|path| path.to_string()).unwrap_or_default();
            tell.send((request, code, results)).is_ok()
        })?;
        Ok(Self { bus, responses, tokens: 0 })
    }

    pub fn offer(&self) -> Offer {
        let portal = self.bus.with_proxy(DESKTOP, DESKTOP_PATH, CALL_TIMEOUT);
        Offer {
            remote_desktop_version: portal.get(REMOTE_DESKTOP, "version").unwrap_or(0),
            screen_cast_version: portal.get(SCREEN_CAST, "version").unwrap_or(0),
            source_types: portal.get(SCREEN_CAST, "AvailableSourceTypes").unwrap_or(0),
            device_types: portal.get(REMOTE_DESKTOP, "AvailableDeviceTypes").unwrap_or(0),
            cursor_modes: portal.get(SCREEN_CAST, "AvailableCursorModes").unwrap_or(0),
        }
    }

    fn token(&mut self) -> String {
        self.tokens += 1;
        format!("orither_monitor{}_{}", std::process::id(), self.tokens)
    }

    /// Calls a method that answers with a request, then waits for that request's Response.
    fn request(&mut self, interface: &str, method: &str, arguments: impl dbus::arg::AppendAll, within: Duration) -> Result<PropMap> {
        let portal = self.bus.with_proxy(DESKTOP, DESKTOP_PATH, CALL_TIMEOUT);
        let (request,): (Path<'static>,) =
            portal.method_call(interface, method, arguments).with_context(|| format!("{interface}.{method}"))?;
        let request = request.to_string();
        let until = Instant::now() + within;
        loop {
            while let Ok((path, code, results)) = self.responses.try_recv() {
                if path != request {
                    continue;
                }
                return match code {
                    ALLOWED => Ok(results),
                    REFUSED_BY_USER => Err(Failure::Refused.into()),
                    code => Err(anyhow!("{method} answered {code}")),
                };
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(anyhow!(Failure::Unanswered).context(format!("{method} within {within:?}")));
            }
            self.bus.process(left.min(Duration::from_millis(100)))?;
        }
    }

    /// Opens the session and the monitor. The desktop asks the user here, unless the
    /// restore token still holds or (on KDE) the app is pre-authorized.
    pub fn start(&mut self, options: &Options) -> Result<Started> {
        if !self.offer().virtual_monitor() {
            return Err(Failure::Unsupported.into());
        }
        let mut create = PropMap::new();
        put(&mut create, "handle_token", self.token());
        put(&mut create, "session_handle_token", self.token());
        let results = self.request(REMOTE_DESKTOP, "CreateSession", (create,), CALL_TIMEOUT)?;
        let session = text(&results, "session_handle").ok_or_else(|| anyhow!("no session handle"))?;
        let session = Path::new(session).map_err(|err| anyhow!("odd session handle: {err}"))?;
        let started = self.select_and_start(&session, options);
        if started.is_err() {
            self.close(&session);
        }
        started
    }

    fn select_and_start(&mut self, session: &Path<'static>, options: &Options) -> Result<Started> {
        let mut devices = PropMap::new();
        put(&mut devices, "handle_token", self.token());
        put(&mut devices, "types", options.devices);
        put(&mut devices, "persist_mode", PERSIST_UNTIL_REVOKED);
        if let Some(token) = options.restore_token {
            put(&mut devices, "restore_token", token.to_owned());
        }
        self.request(REMOTE_DESKTOP, "SelectDevices", (session.clone(), devices), CALL_TIMEOUT)?;

        // No persist options here: the spec forbids them on RemoteDesktop sessions, whose
        // SelectDevices carries them for both.
        let mut sources = PropMap::new();
        put(&mut sources, "handle_token", self.token());
        put(&mut sources, "types", VIRTUAL);
        put(&mut sources, "multiple", false);
        put(&mut sources, "cursor_mode", CURSOR_EMBEDDED);
        self.request(SCREEN_CAST, "SelectSources", (session.clone(), sources), CALL_TIMEOUT)?;

        let mut start = PropMap::new();
        put(&mut start, "handle_token", self.token());
        let results = self.request(REMOTE_DESKTOP, "Start", (session.clone(), "", start), options.answer_within)?;
        let streams = results.get("streams").map(|value| streams(&value.0)).unwrap_or_default();
        if streams.is_empty() {
            bail!("the desktop started no stream");
        }
        Ok(Started {
            session: session.clone(),
            devices: results.get("devices").and_then(|value| value.0.as_u64()).unwrap_or(0) as u32,
            streams,
            restore_token: text(&results, "restore_token"),
        })
    }

    /// Opens a remote desktop session of the monitors the person picks in the desktop's
    /// dialog, every one of them a stream with the pointer drawn in, and of the pointer, which
    /// [`Self::point_at`] puts on the monitor the phone shows. Typing and the trackpad go
    /// through the `input` feature's session. The dialog shows only the first time; the
    /// restore token, saved, skips it after.
    pub fn start_screens(&mut self, options: &ScreenOptions) -> Result<Started> {
        let offer = self.offer();
        if !offer.screens() {
            return Err(Failure::NoScreens.into());
        }
        let mut create = PropMap::new();
        put(&mut create, "handle_token", self.token());
        put(&mut create, "session_handle_token", self.token());
        let results = self.request(REMOTE_DESKTOP, "CreateSession", (create,), CALL_TIMEOUT)?;
        let session = text(&results, "session_handle").ok_or_else(|| anyhow!("no session handle"))?;
        let session = Path::new(session).map_err(|err| anyhow!("odd session handle: {err}"))?;
        let started = self.select_screens(&session, options, &offer);
        if started.is_err() {
            self.close(&session);
        }
        started
    }

    fn select_screens(&mut self, session: &Path<'static>, options: &ScreenOptions, offer: &Offer) -> Result<Started> {
        let mut devices = PropMap::new();
        put(&mut devices, "handle_token", self.token());
        put(&mut devices, "types", POINTER);
        put(&mut devices, "persist_mode", PERSIST_UNTIL_REVOKED);
        if let Some(token) = options.restore_token {
            put(&mut devices, "restore_token", token.to_owned());
        }
        self.request(REMOTE_DESKTOP, "SelectDevices", (session.clone(), devices), CALL_TIMEOUT)?;

        // No persist options here: SelectDevices carries them for both.
        let mut sources = PropMap::new();
        put(&mut sources, "handle_token", self.token());
        put(&mut sources, "types", MONITOR);
        put(&mut sources, "multiple", true);
        if offer.cursor_modes & CURSOR_EMBEDDED != 0 {
            put(&mut sources, "cursor_mode", CURSOR_EMBEDDED);
        }
        self.request(SCREEN_CAST, "SelectSources", (session.clone(), sources), CALL_TIMEOUT)?;

        let mut start = PropMap::new();
        put(&mut start, "handle_token", self.token());
        let results = self.request(REMOTE_DESKTOP, "Start", (session.clone(), "", start), options.answer_within)?;
        let mut streams = results.get("streams").map(|value| streams(&value.0)).unwrap_or_default();
        if streams.is_empty() {
            bail!("the desktop shared no screen");
        }
        // Left to right, then top to bottom, as the person sees them on the desk.
        streams.sort_by_key(|stream| stream.position.unwrap_or((i32::MAX, i32::MAX)));
        Ok(Started { session: session.clone(), devices: 0, streams, restore_token: text(&results, "restore_token") })
    }

    /// Puts the pointer at `x`, `y` of stream `node`, in the stream's own logical pixels.
    pub fn point_at(&self, session: &Path<'static>, node: u32, x: f64, y: f64) -> Result<()> {
        let portal = self.bus.with_proxy(DESKTOP, DESKTOP_PATH, CALL_TIMEOUT);
        portal.method_call::<(), _, _, _>(REMOTE_DESKTOP, "NotifyPointerMotionAbsolute", (session.clone(), PropMap::new(), node, x, y))?;
        Ok(())
    }

    /// The PipeWire connection that can see this session's streams and nothing else.
    pub fn pipewire(&self, session: &Path<'static>) -> Result<OwnedFd> {
        let portal = self.bus.with_proxy(DESKTOP, DESKTOP_PATH, CALL_TIMEOUT);
        let (fd,): (OwnedFd,) = portal.method_call(SCREEN_CAST, "OpenPipeWireRemote", (session.clone(), PropMap::new()))?;
        Ok(fd)
    }

    /// The libei socket. After this the portal's own Notify* calls fail for the session.
    pub fn eis(&self, session: &Path<'static>) -> Result<OwnedFd> {
        let portal = self.bus.with_proxy(DESKTOP, DESKTOP_PATH, CALL_TIMEOUT);
        let (fd,): (OwnedFd,) = portal.method_call(REMOTE_DESKTOP, "ConnectToEIS", (session.clone(), PropMap::new()))?;
        Ok(fd)
    }

    /// Ends the session; the desktop removes the output and moves its windows back.
    pub fn close(&self, session: &Path<'static>) {
        let proxy = self.bus.with_proxy(DESKTOP, session.clone(), Duration::from_secs(1));
        if let Err(err) = proxy.method_call::<(), _, _, _>(SESSION, "Close", ()) {
            tracing::debug!("closing the monitor session: {err}");
        }
    }

    /// Waits up to `within` for the desktop to end the session itself.
    pub fn wait_closed(&self, session: &Path<'static>, within: Duration) -> Result<bool> {
        let (tell, closed) = mpsc::channel();
        let ours = session.to_string();
        let token = self.bus.add_match(MatchRule::new_signal(SESSION, "Closed"), move |(): (), _: &Connection, message: &Message| {
            if message.path().is_some_and(|path| *path == *ours) {
                let _ = tell.send(());
            }
            true
        })?;
        let until = Instant::now() + within;
        let mut ended = false;
        while !ended && Instant::now() < until {
            self.bus.process(Duration::from_millis(100))?;
            ended = closed.try_recv().is_ok();
        }
        self.bus.remove_match(token)?;
        Ok(ended)
    }
}

fn put(options: &mut PropMap, key: &str, value: impl RefArg + 'static) {
    options.insert(key.into(), Variant(Box::new(value)));
}

fn text(results: &PropMap, key: &str) -> Option<String> {
    results.get(key).and_then(|value| value.0.as_str()).map(str::to_owned)
}

/// Looks through variants to what they hold.
fn inner(mut arg: &dyn RefArg) -> &dyn RefArg {
    while arg.arg_type() == ArgType::Variant {
        match arg.as_iter().and_then(|mut inside| inside.next()) {
            Some(inside) => arg = inside,
            None => break,
        }
    }
    arg
}

fn pair(arg: &dyn RefArg) -> Option<(i32, i32)> {
    let mut fields = inner(arg).as_iter()?;
    Some((fields.next()?.as_i64()? as i32, fields.next()?.as_i64()? as i32))
}

/// Reads `a(ua{sv})`.
fn streams(value: &dyn RefArg) -> Vec<Stream> {
    let mut found = Vec::new();
    let Some(items) = inner(value).as_iter() else { return found };
    for item in items {
        let Some(mut fields) = inner(item).as_iter() else { continue };
        let Some(node) = fields.next().and_then(|node| inner(node).as_u64()) else { continue };
        let mut stream = Stream { node: node as u32, ..Stream::default() };
        if let Some(mut entries) = fields.next().and_then(|map| inner(map).as_iter()) {
            while let (Some(key), Some(value)) = (entries.next(), entries.next()) {
                let value = inner(value);
                match key.as_str().unwrap_or_default() {
                    "size" => stream.size = pair(value),
                    "position" => stream.position = pair(value),
                    "source_type" => stream.source_type = value.as_u64().map(|kind| kind as u32),
                    "mapping_id" => stream.mapping_id = value.as_str().map(str::to_owned),
                    "pipewire-serial" => stream.serial = value.as_u64(),
                    _ => {}
                }
            }
        }
        found.push(stream);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_streams_as_kde_sends_them() {
        let mut props = PropMap::new();
        put(&mut props, "size", (1920i32, 1080i32));
        put(&mut props, "source_type", 4u32);
        put(&mut props, "mapping_id", "Virtual-virtual-xdp-kde-dev.orither.desktop".to_owned());
        put(&mut props, "pipewire-serial", 812u64);
        let value: Vec<(u32, PropMap)> = vec![(97, props)];
        let found = streams(&Variant(value));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].node, 97);
        assert_eq!(found[0].size, Some((1920, 1080)));
        assert_eq!(found[0].source_type, Some(4));
        assert_eq!(found[0].serial, Some(812));
        assert_eq!(found[0].mapping_id.as_deref(), Some("Virtual-virtual-xdp-kde-dev.orither.desktop"));
    }
}
