//! The class that programs load: a DirectShow filter with one pin that gives the phone's
//! pictures, or a still one that says what to do. No method lets a panic out into the program.

use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{
            CLASS_E_NOAGGREGATION, E_FAIL, E_INVALIDARG, E_NOTIMPL, E_POINTER, E_UNEXPECTED, S_FALSE, S_OK, SIZE,
        },
        Media::{
            DirectShow::*,
            IReferenceClock,
            KernelStreaming::{IKsPropertySet, IKsPropertySet_Impl},
            MediaFoundation::{AM_MEDIA_TYPE, AMPROPSETID_Pin, FORMAT_VideoInfo, PIN_CATEGORY_CAPTURE},
        },
        System::Com::{IClassFactory, IClassFactory_Impl, IPersist_Impl},
    },
    core::{BOOL, GUID, HRESULT, IUnknown, IUnknownImpl, Interface, OutRef, PCWSTR, PWSTR, Ref, Result, Weak, implement, w},
};

use crate::{
    CLASS,
    board::Found,
    picture::{self, FPS, Format, HEIGHT, PICTURE, WIDTH},
    raw::{self, Clock, Com, Graph, Memory, Taker, Type},
};

/// A picture's time, in DirectShow's units of 100 ns.
pub const PICTURE_TIME: i64 = 10_000_000 / FPS as i64;
const EVERY: Duration = Duration::from_nanos(1_000_000_000 / FPS as u64);
/// How often it looks whether Orither has come.
const LOOK_AGAIN: Duration = Duration::from_secs(1);
/// How long the phone may take to film before the still picture says what to do.
const STARTS_WITHIN: Duration = Duration::from_secs(3);
/// The pin's name and id.
const PIN: PCWSTR = w!("Capture");
/// What `IKsPropertySet` says of a property that can be read.
const READABLE: u32 = 1;

/// Runs what a method does. A panic ends here, as an error.
fn caught<T>(does: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(does)).unwrap_or_else(|_| Err(E_UNEXPECTED.into()))
}

/// The same, for what answers with a bare result.
pub fn code(does: impl FnOnce() -> Result<()>) -> HRESULT {
    caught(does).map_or_else(|err| err.code(), |()| S_OK)
}

/// What a panic left behind counts as it is.
fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

#[implement(IClassFactory)]
pub struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, wanted: *const GUID, object: *mut *mut c_void) -> Result<()> {
        caught(|| {
            if !outer.is_null() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            raw::query(&Filter::make()?.into(), wanted, object).ok()
        })
    }

    /// The DLL stays anyway.
    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// What the filter and its pin both know.
struct Shared {
    /// The filter, which holds the pin.
    filter: Mutex<Option<Weak<IBaseFilter>>>,
    state: Mutex<FILTER_STATE>,
    /// The one format a program has chosen.
    chosen: Mutex<Option<Format>>,
    taker: Mutex<Option<Arc<Taker>>>,
    streaming: Mutex<Option<Streaming>>,
    time: Arc<Time>,
}

/// The time pictures are marked with.
#[derive(Default)]
struct Time {
    clock: Mutex<Option<Arc<Clock>>>,
    /// Since when the graph runs, by its clock and by this computer's. None while it does not.
    runs: Mutex<Option<(i64, Instant)>>,
}

impl Time {
    fn now(&self) -> Option<i64> {
        let (since, ran) = (*lock(&self.runs))?;
        let clock = lock(&self.clock).clone();
        let by_clock = clock.and_then(|clock| clock.now()).map(|now| now.wrapping_sub(since));
        Some(by_clock.unwrap_or_else(|| (ran.elapsed().as_nanos() / 100) as i64))
    }
}

impl Shared {
    fn stopped(&self) -> Result<()> {
        if *lock(&self.state) == State_Stopped { Ok(()) } else { Err(VFW_E_NOT_STOPPED.into()) }
    }

    fn formats(&self) -> Vec<Format> {
        lock(&self.chosen).map_or(Format::ALL.to_vec(), |format| vec![format])
    }

    fn connected(&self) -> Result<Arc<Taker>> {
        lock(&self.taker).clone().ok_or_else(|| VFW_E_NOT_CONNECTED.into())
    }

    fn start(&self) -> Result<()> {
        let mut streaming = lock(&self.streaming);
        if let (None, Ok(taker)) = (&*streaming, self.connected()) {
            *streaming = Some(Streaming::start(taker, self.time.clone())?);
        }
        Ok(())
    }

    fn stop(&self) {
        *lock(&self.time.runs) = None;
        let streaming = lock(&self.streaming).take();
        if let Some(streaming) = streaming {
            streaming.stop();
        }
    }
}

/// The thread that gives a program its pictures, as DirectShow asks of whatever films.
struct Streaming {
    taker: Arc<Taker>,
    ends: Arc<(Mutex<bool>, Condvar)>,
    thread: JoinHandle<()>,
}

impl Streaming {
    fn start(taker: Arc<Taker>, time: Arc<Time>) -> Result<Self> {
        taker.open(true)?;
        let ends = Arc::new((Mutex::new(false), Condvar::new()));
        let (to, told) = (taker.clone(), ends.clone());
        let films = move || {
            let com = Com::start();
            let _ = caught(|| {
                film(&to, &time, &told);
                Ok(())
            });
            // Whatever this holds of others goes before COM does.
            drop((to, time, told));
            drop(com);
        };
        match thread::Builder::new().spawn(films) {
            Ok(thread) => Ok(Self { taker, ends, thread }),
            Err(_) => {
                let _ = taker.open(false);
                Err(E_FAIL.into())
            }
        }
    }

    fn stop(self) {
        *lock(&self.ends.0) = true;
        self.ends.1.notify_all();
        let _ = self.taker.open(false);
        // A program that stops the filter from inside its own pin would wait for itself.
        if self.thread.thread().id() != thread::current().id() {
            let _ = self.thread.join();
        }
    }
}

/// Gives a picture each thirtieth of a second until it is told to end or they take no more.
fn film(taker: &Taker, time: &Time, (ended, told): &(Mutex<bool>, Condvar)) {
    let mut eye = Eye::new();
    let (mut next, mut last) = (Instant::now(), None);
    loop {
        let wait = next.saturating_duration_since(Instant::now());
        let (ends, _) = told.wait_timeout_while(lock(ended), wait, |ends| !*ends).unwrap_or_else(PoisonError::into_inner);
        if *ends {
            return;
        }
        drop(ends);
        // Pictures that a slow program had no time for are not made up for.
        next = (next + EVERY).max(Instant::now());
        // Each begins after the one before, whatever the clock does. Time stands until the graph runs.
        let from = time.now().unwrap_or(0).clamp(last.map_or(0, |last| last + 1), i64::MAX - PICTURE_TIME);
        let seen = caught(|| {
            eye.look();
            Ok(())
        });
        let picture = if seen.is_ok() { eye.picture() } else { &eye.still };
        if !matches!(taker.take(picture, (from, from + PICTURE_TIME), last.is_none()), Ok(true)) {
            return;
        }
        last = Some(from);
    }
}

/// What the filter sees: Orither's pictures, or a still one.
struct Eye {
    memory: Option<Memory>,
    /// When it last looked for the memory, and since when nothing came.
    looked: Option<Instant>,
    dark_since: Instant,
    /// The last picture that was whole, and room for the next.
    last: Option<Vec<u8>>,
    room: Vec<u8>,
    dark: Vec<u8>,
    still: Vec<u8>,
}

impl Eye {
    fn new() -> Self {
        Self {
            memory: None,
            looked: None,
            dark_since: Instant::now(),
            last: None,
            room: vec![0; PICTURE],
            dark: picture::dark(),
            still: picture::still(),
        }
    }

    fn look(&mut self) {
        if self.memory.is_none() && self.looked.is_none_or(|looked| looked.elapsed() >= LOOK_AGAIN) {
            self.looked = Some(Instant::now());
            self.memory = Memory::open().ok();
        }
        let found = self.memory.as_ref().map_or(Found::Nothing, |memory| memory.board().take(&mut self.room, raw::now()));
        match found {
            Found::Picture => match &mut self.last {
                Some(last) => std::mem::swap(last, &mut self.room),
                None => self.last = Some(std::mem::replace(&mut self.room, vec![0; PICTURE])),
            },
            Found::Busy => {}
            // The phone or Orither went. Nothing of the person stays, neither here nor there.
            Found::Nothing => {
                if self.last.take().is_some() {
                    self.room.fill(0);
                    self.dark_since = Instant::now();
                    if let Some(memory) = &self.memory {
                        memory.board().clear_stale(raw::now());
                    }
                }
            }
        }
    }

    fn picture(&self) -> &[u8] {
        match &self.last {
            Some(last) => last,
            None if self.dark_since.elapsed() < STARTS_WITHIN => &self.dark,
            None => &self.still,
        }
    }
}

#[implement(IBaseFilter)]
struct Filter {
    pin: IPin,
    shared: Arc<Shared>,
    joined: Mutex<(Graph, [u16; 128])>,
}

impl Filter {
    fn make() -> Result<IBaseFilter> {
        let shared = Arc::new(Shared {
            filter: Mutex::default(),
            state: Mutex::new(State_Stopped),
            chosen: Mutex::default(),
            taker: Mutex::default(),
            streaming: Mutex::default(),
            time: Arc::default(),
        });
        let pin = Pin { shared: shared.clone() }.into();
        let joined = Mutex::new((Graph::new(None), [0; 128]));
        let filter: IBaseFilter = Self { pin, shared: shared.clone(), joined }.into();
        *lock(&shared.filter) = Some(filter.downgrade()?);
        Ok(filter)
    }
}

impl Drop for Filter {
    fn drop(&mut self) {
        let _ = caught(|| {
            self.shared.stop();
            Ok(())
        });
    }
}

impl IPersist_Impl for Filter_Impl {
    fn GetClassID(&self) -> Result<GUID> {
        Ok(GUID::from_u128(CLASS))
    }
}

impl IMediaFilter_Impl for Filter_Impl {
    fn Stop(&self) -> Result<()> {
        caught(|| {
            self.shared.stop();
            *lock(&self.shared.state) = State_Stopped;
            Ok(())
        })
    }

    /// Pictures come from here on: whatever shows them waits with the first until it runs.
    fn Pause(&self) -> Result<()> {
        caught(|| {
            *lock(&self.shared.time.runs) = None;
            self.shared.start()?;
            *lock(&self.shared.state) = State_Paused;
            Ok(())
        })
    }

    fn Run(&self, since: i64) -> Result<()> {
        caught(|| {
            *lock(&self.shared.time.runs) = Some((since, Instant::now()));
            self.shared.start()?;
            *lock(&self.shared.state) = State_Running;
            Ok(())
        })
    }

    fn GetState(&self, _wait: u32) -> Result<FILTER_STATE> {
        caught(|| Ok(*lock(&self.shared.state)))
    }

    fn SetSyncSource(&self, clock: Ref<IReferenceClock>) -> Result<()> {
        caught(|| {
            *lock(&self.shared.time.clock) = clock.cloned().map(|clock| Arc::new(Clock(clock)));
            Ok(())
        })
    }

    fn GetSyncSource(&self) -> Result<IReferenceClock> {
        caught(|| lock(&self.shared.time.clock).as_ref().map(|clock| clock.0.clone()).ok_or_else(|| VFW_E_NO_CLOCK.into()))
    }
}

impl IBaseFilter_Impl for Filter_Impl {
    fn EnumPins(&self) -> Result<IEnumPins> {
        caught(|| Ok(Pins::list(&self.pin, 0)))
    }

    fn FindPin(&self, id: &PCWSTR) -> Result<IPin> {
        caught(|| if raw::name(id) == raw::name(&PIN) { Ok(self.pin.clone()) } else { Err(VFW_E_NOT_FOUND.into()) })
    }

    fn QueryFilterInfo(&self, info: *mut FILTER_INFO) -> Result<()> {
        caught(|| {
            let joined = lock(&self.joined);
            raw::put(info, FILTER_INFO { achName: joined.1, pGraph: std::mem::ManuallyDrop::new(joined.0.get()) })
        })
    }

    fn JoinFilterGraph(&self, graph: Ref<IFilterGraph>, name: &PCWSTR) -> Result<()> {
        caught(|| {
            *lock(&self.joined) = (Graph::new(graph.as_ref()), raw::name(name));
            Ok(())
        })
    }

    fn QueryVendorInfo(&self) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }
}

#[implement(IPin, IAMStreamConfig, IKsPropertySet)]
struct Pin {
    shared: Arc<Shared>,
}

impl IPin_Impl for Pin_Impl {
    fn Connect(&self, theirs: Ref<IPin>, asked: *const AM_MEDIA_TYPE) -> Result<()> {
        caught(|| {
            let theirs = theirs.ok()?;
            self.shared.stopped()?;
            if self.shared.connected().is_ok() {
                return Err(VFW_E_ALREADY_CONNECTED.into());
            }
            // They ask this pin about itself meanwhile, so nothing is locked.
            let (ours, mut why) = (self.to_interface::<IPin>(), VFW_E_TYPE_NOT_ACCEPTED.into());
            for format in self.shared.formats().into_iter().filter(|&format| Type::fits(asked, format)) {
                match Taker::connect(&ours, theirs, format) {
                    Ok(taker) => {
                        *lock(&self.shared.taker) = Some(Arc::new(taker));
                        return Ok(());
                    }
                    Err(err) => why = err,
                }
            }
            Err(why)
        })
    }

    fn ReceiveConnection(&self, _theirs: Ref<IPin>, _type: *const AM_MEDIA_TYPE) -> Result<()> {
        Err(VFW_E_INVALID_DIRECTION.into())
    }

    fn Disconnect(&self) -> Result<()> {
        caught(|| {
            self.shared.stopped()?;
            // Let go of with nothing locked, as it may be the last to hold their pin.
            let taker = lock(&self.shared.taker).take();
            if taker.is_some() { Ok(()) } else { Err(S_FALSE.into()) }
        })
    }

    fn ConnectedTo(&self) -> Result<IPin> {
        caught(|| Ok(self.shared.connected()?.pin.clone()))
    }

    fn ConnectionMediaType(&self, to: *mut AM_MEDIA_TYPE) -> Result<()> {
        caught(|| Type::new(self.shared.connected()?.format)?.write(to))
    }

    fn QueryPinInfo(&self, info: *mut PIN_INFO) -> Result<()> {
        caught(|| {
            // Programs use it unchecked, and a pin that outlives its filter has none to give.
            let filter = lock(&self.shared.filter).as_ref().and_then(Weak::upgrade).ok_or(E_UNEXPECTED)?;
            raw::put(info, PIN_INFO { pFilter: std::mem::ManuallyDrop::new(Some(filter)), dir: PINDIR_OUTPUT, achName: raw::name(&PIN) })
        })
    }

    fn QueryDirection(&self) -> Result<PIN_DIRECTION> {
        Ok(PINDIR_OUTPUT)
    }

    fn QueryId(&self) -> Result<PWSTR> {
        caught(|| raw::handed_out(&raw::name(&PIN)))
    }

    fn QueryAccept(&self, asked: *const AM_MEDIA_TYPE) -> HRESULT {
        code(|| {
            if asked.is_null() {
                return Err(E_POINTER.into());
            }
            if self.shared.formats().into_iter().any(|format| Type::fits(asked, format)) { Ok(()) } else { Err(S_FALSE.into()) }
        })
    }

    fn EnumMediaTypes(&self) -> Result<IEnumMediaTypes> {
        caught(|| Ok(Types::list(self.shared.formats(), 0)))
    }

    fn QueryInternalConnections(&self, _pins: OutRef<IPin>, _count: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    // These go to pins that take pictures.
    fn EndOfStream(&self) -> Result<()> {
        Err(E_UNEXPECTED.into())
    }

    fn BeginFlush(&self) -> Result<()> {
        Err(E_UNEXPECTED.into())
    }

    fn EndFlush(&self) -> Result<()> {
        Err(E_UNEXPECTED.into())
    }

    fn NewSegment(&self, _from: i64, _to: i64, _rate: f64) -> Result<()> {
        Ok(())
    }
}

impl IAMStreamConfig_Impl for Pin_Impl {
    fn SetFormat(&self, asked: *const AM_MEDIA_TYPE) -> Result<()> {
        caught(|| {
            self.shared.stopped()?;
            if asked.is_null() {
                *lock(&self.shared.chosen) = None;
                return Ok(());
            }
            let format = Format::ALL.into_iter().find(|&format| Type::fits(asked, format)).ok_or(VFW_E_INVALIDMEDIATYPE)?;
            if self.shared.connected().is_ok_and(|taker| taker.format != format) {
                return Err(VFW_E_ALREADY_CONNECTED.into());
            }
            *lock(&self.shared.chosen) = Some(format);
            Ok(())
        })
    }

    fn GetFormat(&self) -> Result<*mut AM_MEDIA_TYPE> {
        caught(|| {
            let format = self.shared.connected().map_or_else(|_| self.shared.formats()[0], |taker| taker.format);
            Type::new(format)?.hand_out()
        })
    }

    fn GetNumberOfCapabilities(&self, count: *mut i32, size: *mut i32) -> Result<()> {
        caught(|| {
            raw::put(count, Format::ALL.len() as i32)?;
            raw::put(size, size_of::<VIDEO_STREAM_CONFIG_CAPS>() as i32)
        })
    }

    fn GetStreamCaps(&self, index: i32, to: *mut *mut AM_MEDIA_TYPE, caps: *mut u8) -> Result<()> {
        caught(|| {
            let format = *Format::ALL.get(usize::try_from(index).map_err(|_| E_INVALIDARG)?).ok_or(S_FALSE)?;
            let (size, bits) = (SIZE { cx: WIDTH as i32, cy: HEIGHT as i32 }, format.size() as i32 * 8 * FPS as i32);
            let only = VIDEO_STREAM_CONFIG_CAPS {
                guid: FORMAT_VideoInfo,
                InputSize: size,
                MinCroppingSize: size,
                MaxCroppingSize: size,
                MinOutputSize: size,
                MaxOutputSize: size,
                MinFrameInterval: PICTURE_TIME,
                MaxFrameInterval: PICTURE_TIME,
                MinBitsPerSecond: bits,
                MaxBitsPerSecond: bits,
                ..Default::default()
            };
            if to.is_null() {
                return Err(E_POINTER.into());
            }
            raw::put(caps.cast(), only)?;
            raw::put(to, Type::new(format)?.hand_out()?)
        })
    }
}

/// Programs ask here what kind of pin it is: one that films, not one for a preview.
impl IKsPropertySet_Impl for Pin_Impl {
    fn Set(&self, _set: *const GUID, _property: u32, _: *const c_void, _: u32, _: *const c_void, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Get(&self, set: *const GUID, property: u32, _: *const c_void, _: u32, to: *mut c_void, room: u32, size: *mut u32) -> Result<()> {
        caught(|| {
            self.QuerySupported(set, property)?;
            let needed = size_of::<GUID>() as u32;
            match (to.is_null(), size.is_null()) {
                (true, true) => return Err(E_POINTER.into()),
                (_, true) => {}
                (_, false) => raw::put(size, needed)?,
            }
            if to.is_null() {
                Ok(())
            } else if room < needed {
                Err(E_UNEXPECTED.into())
            } else {
                raw::put(to.cast(), PIN_CATEGORY_CAPTURE)
            }
        })
    }

    fn QuerySupported(&self, set: *const GUID, property: u32) -> Result<u32> {
        caught(|| {
            if raw::id(set) != AMPROPSETID_Pin {
                Err(E_PROP_SET_UNSUPPORTED.into())
            } else if property != AMPROPERTY_PIN_CATEGORY.0 as u32 {
                Err(E_PROP_ID_UNSUPPORTED.into())
            } else {
                Ok(READABLE)
            }
        })
    }
}

/// Where a list that a program goes through stands. The filter's two lists only differ in what
/// they hand out.
struct At(AtomicU32);

impl At {
    /// Hands out up to `count` of `all` from here with `hand_out`, and says how many through `given`.
    fn next<T>(&self, all: &[T], count: u32, given: *mut u32, hand_out: impl Fn(usize, &T) -> Result<()>) -> HRESULT {
        let mut handed = 0;
        let done = code(|| {
            if given.is_null() && count != 1 {
                return Err(E_POINTER.into());
            }
            for one in all.iter().skip(self.0.load(Ordering::Relaxed) as usize).take(count as usize) {
                hand_out(handed as usize, one)?;
                handed += 1;
                self.0.fetch_add(1, Ordering::Relaxed);
            }
            Ok(())
        });
        if !given.is_null() {
            let _ = raw::put(given, handed);
        }
        if done.is_ok() && handed < count { S_FALSE } else { done }
    }

    fn skip(&self, count: u32, of: usize) -> Result<()> {
        let at = self.0.load(Ordering::Relaxed).saturating_add(count);
        self.0.store(at.min(of as u32), Ordering::Relaxed);
        if at as usize > of { Err(S_FALSE.into()) } else { Ok(()) }
    }
}

#[implement(IEnumPins)]
struct Pins {
    pin: [IPin; 1],
    at: At,
}

impl Pins {
    fn list(pin: &IPin, at: u32) -> IEnumPins {
        Self { pin: [pin.clone()], at: At(at.into()) }.into()
    }
}

impl IEnumPins_Impl for Pins_Impl {
    fn Next(&self, count: u32, to: *mut Option<IPin>, given: *mut u32) -> HRESULT {
        self.at.next(&self.pin, count, given, |at, pin| raw::put(to.wrapping_add(at), Some(pin.clone())))
    }

    fn Skip(&self, count: u32) -> Result<()> {
        self.at.skip(count, 1)
    }

    fn Reset(&self) -> Result<()> {
        self.at.0.store(0, Ordering::Relaxed);
        Ok(())
    }

    fn Clone(&self) -> Result<IEnumPins> {
        caught(|| Ok(Pins::list(&self.pin[0], self.at.0.load(Ordering::Relaxed))))
    }
}

#[implement(IEnumMediaTypes)]
struct Types {
    formats: Vec<Format>,
    at: At,
}

impl Types {
    fn list(formats: Vec<Format>, at: u32) -> IEnumMediaTypes {
        Self { formats, at: At(at.into()) }.into()
    }
}

impl IEnumMediaTypes_Impl for Types_Impl {
    fn Next(&self, count: u32, to: *mut *mut AM_MEDIA_TYPE, given: *mut u32) -> HRESULT {
        self.at.next(&self.formats, count, given, |at, &format| {
            if to.is_null() { Err(E_POINTER.into()) } else { raw::put(to.wrapping_add(at), Type::new(format)?.hand_out()?) }
        })
    }

    fn Skip(&self, count: u32) -> Result<()> {
        self.at.skip(count, self.formats.len())
    }

    fn Reset(&self) -> Result<()> {
        self.at.0.store(0, Ordering::Relaxed);
        Ok(())
    }

    fn Clone(&self) -> Result<IEnumMediaTypes> {
        caught(|| Ok(Types::list(self.formats.clone(), self.at.0.load(Ordering::Relaxed))))
    }
}
