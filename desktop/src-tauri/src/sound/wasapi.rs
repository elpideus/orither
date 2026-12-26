//! Sound through WASAPI in shared mode, so that other programs keep theirs. Windows converts
//! between the device's format and the link's. Each device works on a thread of its own, which
//! sleeps until WASAPI wants or has sound, and moves to another device when the user picks one.

use std::{
    mem::{ManuallyDrop, size_of},
    slice,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::{Notify, oneshot},
};
use windows::{
    Devices::Enumeration::{DeviceAccessInformation, DeviceAccessStatus, DeviceClass},
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::{CloseHandle, E_ACCESSDENIED, ERROR_NOT_FOUND, HANDLE, PROPERTYKEY, WAIT_OBJECT_0},
        Media::Audio::*,
        System::{
            Com::{
                BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, STGM_READ,
                StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0},
            },
            Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
            Variant::VT_BLOB,
        },
    },
    core::{HRESULT, HSTRING, IUnknown, Interface, PCWSTR, Ref, implement},
};

pub use super::queue::{Format, Waiting};
use super::queue::{Queue, Silence};

/// What WASAPI holds of a stream, in its units of 100 ns.
const BUFFER: i64 = 20 * 10_000;
/// How late a recording may be when the link is slow. What is older goes.
const RECORDED: Waiting = Waiting { first: Duration::ZERO, most: Duration::from_millis(200) };
/// Silence that has gone on for this long is not worth sending.
const SILENT_AFTER: Duration = Duration::from_secs(1);
/// Windows takes a moment to name the next device when one goes.
const NEXT_DEVICE_IN: Duration = Duration::from_millis(300);
/// Windows activates the loopback at once, or not at all.
const ACTIVATES_IN: u32 = 5_000;

/// How many calls play here now.
static CALLS: AtomicUsize = AtomicUsize::new(0);

/// Where sound plays.
#[derive(Clone, Debug)]
pub enum Output {
    /// The device the user keeps for calls.
    Call,
    /// One in particular, by its id.
    Device(String),
}

/// A sound device, as Windows lists it.
#[derive(Clone, Debug)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
}

/// What a recording hears.
#[derive(Clone, Copy, Debug)]
pub enum Input {
    /// The microphone the user keeps for calls.
    Microphone,
    /// Everything this computer plays, but for Orither's own sound where Windows can tell it apart.
    Everything,
}

/// What a call's sound needs and this computer has not got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lacks {
    Speakers,
    Microphone,
    /// Windows' privacy settings keep the microphone from apps.
    MicrophonePermission,
}

/// What is missing for a call's sound, without opening anything.
pub fn lacks() -> Option<Lacks> {
    let _com = Com::start().ok()?;
    let devices = Devices::new().ok()?;
    if devices.default(eRender, eCommunications).is_err() {
        return Some(Lacks::Speakers);
    }
    if devices.default(eCapture, eCommunications).is_err() {
        return Some(Lacks::Microphone);
    }
    let access = DeviceAccessInformation::CreateFromDeviceClass(DeviceClass::AudioCapture).and_then(|access| access.CurrentStatus());
    let denied = matches!(access, Ok(DeviceAccessStatus::DeniedByUser | DeviceAccessStatus::DeniedBySystem));
    denied.then_some(Lacks::MicrophonePermission)
}

/// The devices that play and those that record, as far as they are plugged in and turned on.
pub fn endpoints() -> Result<(Vec<Endpoint>, Vec<Endpoint>)> {
    let _com = Com::start()?;
    let devices = Devices::new()?;
    Ok((devices.list(eRender)?, devices.list(eCapture)?))
}

/// Whether a program records from a device now. Its own meters in Windows' settings count too.
pub fn in_use(recorder: &Endpoint) -> Result<bool> {
    let _com = Com::start()?;
    unsafe {
        let device = Devices::new()?.by_id(&recorder.id)?;
        let sessions = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator()?;
        for at in 0..sessions.GetCount()? {
            if sessions.GetSession(at)?.GetState()? == AudioSessionStateActive {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Sound on its way between a device's thread and the link.
struct Line {
    queue: Mutex<Queue>,
    came: Notify,
}

impl Line {
    fn new(format: Format, waiting: Waiting) -> Arc<Self> {
        Arc::new(Self { queue: Mutex::new(Queue::new(format, waiting)), came: Notify::new() })
    }

    fn put(&self, sound: &[u8]) {
        self.queue.lock().unwrap().put(sound);
        self.came.notify_one();
    }

    async fn next(&self) -> Vec<u8> {
        loop {
            let waiting = self.queue.lock().unwrap().take();
            if !waiting.is_empty() {
                return waiting;
            }
            self.came.notified().await;
        }
    }
}

/// A device at work, which stops when this is dropped.
struct Device {
    line: Arc<Line>,
    stop: Arc<Event>,
    ended: oneshot::Receiver<Result<()>>,
}

impl Device {
    /// Returns once the device is open, or with why it is not.
    async fn open(line: Arc<Line>, work: impl FnOnce(&Line, &Event, oneshot::Sender<()>) -> Result<()> + Send + 'static) -> Result<Self> {
        let stop = Arc::new(Event::new()?);
        let (ready, opened) = oneshot::channel();
        let (done, ended) = oneshot::channel();
        let (theirs, stopped) = (line.clone(), stop.clone());
        thread::spawn(move || {
            let _ = done.send(work(&theirs, &stopped, ready));
        });
        let device = Self { line, stop, ended };
        if opened.await.is_err() {
            return Err(device.why().await);
        }
        Ok(device)
    }

    async fn why(mut self) -> anyhow::Error {
        match (&mut self.ended).await {
            Ok(Err(err)) => err,
            _ => anyhow!("the sound device stopped"),
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.stop.signal();
    }
}

/// An open output.
pub struct Player(Device);

impl Player {
    pub async fn open(to: Output, format: Format, waiting: Waiting) -> Result<Self> {
        let work = move |line: &Line, stop: &Event, ready: oneshot::Sender<()>| {
            keep_open(stop, ready, eRender, |devices| Playing::open(devices, &to, format), line)
        };
        Ok(Self(Device::open(Line::new(format, waiting), work).await?))
    }

    /// Plays what `sound` brings, until it ends.
    pub async fn play(mut self, mut sound: impl AsyncRead + Unpin) -> Result<()> {
        let mut buffer = [0; 4096];
        loop {
            tokio::select! {
                read = sound.read(&mut buffer) => match read? {
                    0 => return Ok(()),
                    read => self.0.line.put(&buffer[..read]),
                },
                _ = &mut self.0.ended => return Err(self.0.why().await),
            }
        }
    }
}

/// An open input.
pub struct Recorder {
    device: Device,
    format: Format,
}

impl Recorder {
    pub async fn open(from: Input, format: Format) -> Result<Self> {
        let flow = if matches!(from, Input::Microphone) { eCapture } else { eRender };
        let work = move |line: &Line, stop: &Event, ready: oneshot::Sender<()>| {
            keep_open(stop, ready, flow, |devices| Recording::open(devices, from, format), line)
        };
        Ok(Self { device: Device::open(Line::new(format, RECORDED), work).await?, format })
    }

    /// Hands what it hears to `sink`, until either goes. A long silence is left out.
    pub async fn record(mut self, mut sink: impl AsyncWrite + Unpin) -> Result<()> {
        let mut silence = Silence::new(self.format, SILENT_AFTER);
        loop {
            let line = self.device.line.clone();
            tokio::select! {
                sound = line.next() => if !silence.goes_on(&sound) {
                    sink.write_all(&sound).await?;
                },
                _ = &mut self.device.ended => return Err(self.device.why().await),
            }
        }
    }
}

/// An open stream, which moves sound between a device and a [`Line`] whenever `due` is signalled.
trait Stream {
    fn due(&self) -> &Event;
    fn start(&self) -> windows::core::Result<()>;
    fn pass(&self, line: &Line) -> windows::core::Result<()>;
}

/// Runs a stream until `stop`, opening it again when Windows' default device becomes another
/// or the device in use changes.
fn keep_open<S: Stream>(
    stop: &Event,
    ready: oneshot::Sender<()>,
    flow: EDataFlow,
    open: impl Fn(&Devices) -> Result<S>,
    line: &Line,
) -> Result<()> {
    let _com = Com::start()?;
    let devices = Devices::new()?;
    let moved = devices.follow(flow)?;
    let mut ready = Some(ready);
    loop {
        let stream = open(&devices)?;
        stream.start().context("starting the sound device")?;
        if let Some(ready) = ready.take() {
            let _ = ready.send(());
        }
        loop {
            match Event::first_of(&[stop, &moved.0, stream.due()])? {
                0 => return Ok(()),
                1 => break,
                _ => match stream.pass(line) {
                    Err(err) if err.code() == AUDCLNT_E_DEVICE_INVALIDATED => {
                        thread::sleep(NEXT_DEVICE_IN);
                        break;
                    }
                    passed => passed.context("the sound device stopped")?,
                },
            }
        }
        tracing::info!("the sound device changed");
    }
}

struct Playing {
    client: IAudioClient,
    render: IAudioRenderClient,
    due: Event,
    /// The size of the device's buffer and of one frame.
    frames: u32,
    frame: usize,
    call: bool,
}

impl Playing {
    fn open(devices: &Devices, to: &Output, format: Format) -> Result<Self> {
        let due = Event::new()?;
        let call = matches!(to, Output::Call);
        let client = match to {
            Output::Call => {
                let device = devices.default(eRender, eCommunications).map_err(|err| explain(err, "This computer has no speakers or headphones"))?;
                for_calls(&device, format, &due)?
            }
            Output::Device(id) => {
                let device = devices.by_id(id).map_err(|err| explain(err, "The sound device went away"))?;
                let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };
                share(&client, format, 0, &due)?;
                client
            }
        };
        let (render, frames) = unsafe { (client.GetService()?, client.GetBufferSize()?) };
        if call {
            CALLS.fetch_add(1, Ordering::Relaxed);
        }
        Ok(Self { client, render, due, frames, frame: format.frame(), call })
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        if self.call {
            CALLS.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

impl Stream for Playing {
    fn due(&self) -> &Event {
        &self.due
    }

    fn start(&self) -> windows::core::Result<()> {
        unsafe { self.client.Start() }
    }

    fn pass(&self, line: &Line) -> windows::core::Result<()> {
        unsafe {
            let free = self.frames - self.client.GetCurrentPadding()?;
            if free > 0 {
                // SAFETY: WASAPI lends exactly this many frames until they are released.
                let out = slice::from_raw_parts_mut(self.render.GetBuffer(free)?, free as usize * self.frame);
                line.queue.lock().unwrap().play(out);
                self.render.ReleaseBuffer(free, 0)?;
            }
            Ok(())
        }
    }
}

struct Recording {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    due: Event,
    frame: usize,
    /// Whether it hears what Orither plays too. Then it goes quiet during a call, whose sound
    /// would go back to the phone it came from.
    hears_calls: bool,
}

impl Recording {
    fn open(devices: &Devices, from: Input, format: Format) -> Result<Self> {
        let due = Event::new()?;
        let mut hears_calls = false;
        let client = match from {
            Input::Microphone => {
                let device = devices.default(eCapture, eCommunications).map_err(|err| explain(err, "This computer has no microphone"))?;
                for_calls(&device, format, &due)?
            }
            Input::Everything => everything_else(format, &due).or_else(|err| {
                tracing::info!("this Windows cannot leave Orither's own sound out: {err:#}");
                hears_calls = true;
                let device = devices.default(eRender, eConsole).map_err(|err| explain(err, "This computer has no speakers or headphones"))?;
                let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };
                share(&client, format, AUDCLNT_STREAMFLAGS_LOOPBACK, &due)?;
                anyhow::Ok(client)
            })?,
        };
        let capture = unsafe { client.GetService()? };
        Ok(Self { client, capture, due, frame: format.frame(), hears_calls })
    }
}

impl Stream for Recording {
    fn due(&self) -> &Event {
        &self.due
    }

    fn start(&self) -> windows::core::Result<()> {
        unsafe { self.client.Start() }
    }

    fn pass(&self, line: &Line) -> windows::core::Result<()> {
        let quiet = self.hears_calls && CALLS.load(Ordering::Relaxed) > 0;
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut sound, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture.GetBuffer(&mut sound, &mut frames, &mut flags, None, None)?;
                let size = frames as usize * self.frame;
                if quiet || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    line.put(&vec![0; size]);
                } else if size > 0 {
                    // SAFETY: WASAPI lends exactly this many frames until they are released.
                    line.put(slice::from_raw_parts(sound, size));
                }
                self.capture.ReleaseBuffer(frames)?;
            }
            Ok(())
        }
    }
}

/// Opens a device for a call, so that Windows treats it as one: it quietens other programs, and
/// takes the echo out where the driver can.
fn for_calls(device: &IMMDevice, format: Format, due: &Event) -> Result<IAudioClient> {
    let client: IAudioClient2 = unsafe { device.Activate(CLSCTX_ALL, None)? };
    let call = AudioClientProperties {
        cbSize: size_of::<AudioClientProperties>() as u32,
        eCategory: AudioCategory_Communications,
        ..Default::default()
    };
    unsafe { client.SetClientProperties(&call)? };
    let client: IAudioClient = client.cast()?;
    share(&client, format, 0, due)?;
    Ok(client)
}

/// Sets a client up in shared mode, with sound in `format` whatever the device uses.
fn share(client: &IAudioClient, format: Format, flags: u32, due: &Event) -> Result<()> {
    let wave = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: format.channels,
        nSamplesPerSec: format.rate,
        nAvgBytesPerSec: format.rate * format.frame() as u32,
        nBlockAlign: format.frame() as u16,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let flags = flags | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    unsafe {
        client
            .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, &wave, None)
            .map_err(|err| explain(err, "The sound device went away"))?;
        client.SetEventHandle(due.0)?;
    }
    Ok(())
}

/// Everything this computer plays except what Orither and the programs it started play, so that a
/// call's sound does not go back to the phone it came from. Windows 11 has this. It hears every
/// output device, before their volume.
fn everything_else(format: Format, due: &Event) -> Result<IAudioClient> {
    let mut asked = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: std::process::id(),
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    let blob = BLOB { cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32, pBlobData: (&raw mut asked).cast() };
    // Not dropped, as that would free `asked`, which is on the stack.
    let asked = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                Anonymous: PROPVARIANT_0_0_0 { blob },
                ..Default::default()
            }),
        },
    });
    let answered = Arc::new(Event::new()?);
    let handler: IActivateAudioInterfaceCompletionHandler = Answered(answered.clone()).into();
    let (mut outcome, mut client) = (HRESULT(0), None::<IUnknown>);
    unsafe {
        let asking =
            ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*asked), &handler)?;
        if WaitForMultipleObjects(&[answered.0], false, ACTIVATES_IN) != WAIT_OBJECT_0 {
            bail!("Windows did not answer");
        }
        asking.GetActivateResult(&mut outcome, &mut client)?;
    }
    outcome.ok()?;
    let client: IAudioClient = client.context("no sound to listen to")?.cast()?;
    share(&client, format, AUDCLNT_STREAMFLAGS_LOOPBACK, due)?;
    Ok(client)
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Answered(Arc<Event>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Answered_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        self.0.signal();
        Ok(())
    }
}

/// What a person should read when WASAPI says no.
fn explain(err: windows::core::Error, gone: &str) -> anyhow::Error {
    match err.code() {
        code if code == ERROR_NOT_FOUND.to_hresult() || code == AUDCLNT_E_DEVICE_INVALIDATED => anyhow!("{gone}"),
        E_ACCESSDENIED => anyhow!("Windows does not let apps use the microphone"),
        _ => anyhow::Error::from(err).context("opening the sound device"),
    }
}

/// This computer's sound devices.
struct Devices(IMMDeviceEnumerator);

impl Devices {
    fn new() -> Result<Self> {
        Ok(Self(unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? }))
    }

    fn default(&self, flow: EDataFlow, role: ERole) -> windows::core::Result<IMMDevice> {
        unsafe { self.0.GetDefaultAudioEndpoint(flow, role) }
    }

    fn by_id(&self, id: &str) -> windows::core::Result<IMMDevice> {
        unsafe { self.0.GetDevice(&HSTRING::from(id)) }
    }

    fn list(&self, flow: EDataFlow) -> Result<Vec<Endpoint>> {
        unsafe {
            let found = self.0.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
            (0..found.GetCount()?)
                .map(|at| {
                    let device = found.Item(at)?;
                    let id = device.GetId()?;
                    let name = device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string();
                    let endpoint = Endpoint { id: id.to_string()?, name };
                    CoTaskMemFree(Some(id.0.cast()));
                    Ok(endpoint)
                })
                .collect()
        }
    }

    /// Signals whenever another device becomes the default one.
    fn follow(&self, flow: EDataFlow) -> Result<Following> {
        let moved = Arc::new(Event::new()?);
        let watch: IMMNotificationClient = Watch { flow, moved: moved.clone() }.into();
        unsafe { self.0.RegisterEndpointNotificationCallback(&watch)? };
        Ok(Following(moved, self.0.clone(), watch))
    }
}

struct Following(Arc<Event>, IMMDeviceEnumerator, IMMNotificationClient);

impl Drop for Following {
    fn drop(&mut self) {
        let _ = unsafe { self.1.UnregisterEndpointNotificationCallback(&self.2) };
    }
}

#[implement(IMMNotificationClient)]
struct Watch {
    flow: EDataFlow,
    moved: Arc<Event>,
}

impl IMMNotificationClient_Impl for Watch_Impl {
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, _: ERole, _: &PCWSTR) -> windows::core::Result<()> {
        if flow == self.flow {
            self.moved.signal();
        }
        Ok(())
    }

    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Windows' event object, which resets as a wait on it ends.
struct Event(HANDLE);

// SAFETY: an event handle may be signalled and waited on from any thread.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    fn new() -> Result<Self> {
        Ok(Self(unsafe { CreateEventW(None, false, false, None)? }))
    }

    fn signal(&self) {
        let _ = unsafe { SetEvent(self.0) };
    }

    /// Waits for any of `events`, and returns the first one's place among them.
    fn first_of(events: &[&Event]) -> Result<usize> {
        let handles: Vec<HANDLE> = events.iter().map(|event| event.0).collect();
        let came = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) }.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        if came >= events.len() {
            return Err(windows::core::Error::from_thread().into());
        }
        Ok(came)
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// COM on this thread, for as long as this lives.
struct Com;

impl Com {
    fn start() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}
