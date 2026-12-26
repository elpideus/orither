//! Tries the camera on a Windows test machine, from both ends and as somebody who means harm. See
//! docs/testing.md.

#![allow(unsafe_code)]

#[cfg(not(windows))]
fn main() {
    println!("only on Windows");
}

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    check::main()
}

#[cfg(windows)]
mod check {
    use std::{
        ffi::c_void,
        ptr,
        sync::{
            Arc,
            atomic::{AtomicI64, AtomicU32, Ordering},
        },
        thread::sleep,
        time::{Duration, Instant},
    };

    use orither_camera::{CLASS, Feed, HEIGHT, PICTURE, WIDTH};
    use windows::{
        Win32::{
            Foundation::{CloseHandle, E_NOTIMPL, FreeLibrary, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree, S_FALSE, S_OK},
            Media::{DirectShow::*, MediaFoundation::*},
            Security::{
                Authorization::*, GetSidSubAuthority, GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_MANDATORY_LABEL,
                TOKEN_QUERY, TokenIntegrityLevel,
            },
            System::{
                Com::*,
                LibraryLoader::{GetProcAddress, LoadLibraryW},
                Memory::*,
                ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX},
                Threading::{GetCurrentProcess, GetProcessHandleCount, OpenProcessToken},
            },
        },
        core::{BOOL, GUID, HRESULT, HSTRING, Interface, OutRef, PCWSTR, PWSTR, Ref, Result, implement, s, w},
    };

    const NAME: PCWSTR = w!("Local\\Orither.Camera.1");

    pub fn main() -> Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let number = |at: usize| args.get(at).and_then(|text| text.parse().ok()).unwrap_or(5u64);
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        match args[..] {
            // Orither's side: a picture that moves, while somebody films.
            ["feed", ..] => feed(Duration::from_secs(number(1))),
            // A program that films, with the DLL at a path or as it is registered.
            ["film", dll, ..] => {
                let filter = Filter::load(dll)?;
                let film = Film::start(&filter, None)?;
                for _ in 0..number(2) {
                    sleep(Duration::from_secs(1));
                    println!("{}", film.told());
                }
                Ok(())
            }
            // The program lets go of COM while it films, and then ends in order or without a word.
            ["careless", dll, how] => careless(dll, how),
            ["formats", dll] => formats(dll),
            ["reload", dll, ..] => reload(dll, number(2)),
            // Somebody who made the memory first, in one way or another, or writes noise into it.
            ["squat", how, ..] => squat(how, Duration::from_secs(number(2))),
            ["noise", ..] => noise(Duration::from_secs(number(1))),
            ["peek"] => peek(),
            _ => {
                println!("feed <s> | film <dll|registered> <s> | formats <dll> | reload <dll> <times> | careless <dll> <tidies|ends|leaves> | squat <plain|reserve|small|hides|lies> <s> | noise <s> | peek");
                Ok(())
            }
        }
    }

    fn feed(lasts: Duration) -> Result<()> {
        let feed = match Feed::new() {
            Ok(feed) => feed,
            Err(err) => {
                println!("feed: refused, {err}");
                return Ok(());
            }
        };
        println!("feed: ready");
        let (since, mut used, mut shown, mut picture) = (Instant::now(), false, 0usize, vec![128; PICTURE]);
        while since.elapsed() < lasts {
            if feed.in_use(1_000) != used {
                used = !used;
                println!("feed: {} after {} ms, {shown} shown", if used { "in use" } else { "not in use" }, since.elapsed().as_millis());
                if !used {
                    feed.clear();
                }
            }
            if used {
                for (at, bright) in picture[..WIDTH * HEIGHT].iter_mut().enumerate() {
                    *bright = 40 + ((at % WIDTH + shown * 8) / 160 % 8 * 24) as u8;
                }
                feed.show(&picture);
                shown += 1;
            }
            sleep(Duration::from_millis(33));
        }
        println!("feed: ends, {shown} shown");
        Ok(())
    }

    /// The class from a DLL that was loaded by hand, as COM does it.
    struct Filter {
        filter: Option<IBaseFilter>,
        dll: Option<(windows::Win32::Foundation::HMODULE, unsafe extern "system" fn() -> HRESULT)>,
    }

    impl Filter {
        fn load(dll: &str) -> Result<Self> {
            let class = GUID::from_u128(CLASS);
            unsafe {
                if dll == "registered" {
                    return Ok(Self { filter: Some(CoCreateInstance(&class, None, CLSCTX_INPROC_SERVER)?), dll: None });
                }
                let module = LoadLibraryW(&HSTRING::from(dll))?;
                type Get = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
                let get: Get = std::mem::transmute(GetProcAddress(module, s!("DllGetClassObject")).unwrap());
                let unused = std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn() -> HRESULT>(GetProcAddress(module, s!("DllCanUnloadNow")).unwrap());
                let mut factory = ptr::null_mut();
                get(&class, &IClassFactory::IID, &mut factory).ok()?;
                let factory = IClassFactory::from_raw(factory);
                Ok(Self { filter: Some(factory.CreateInstance(None)?), dll: Some((module, unused)) })
            }
        }

        fn pin(&self) -> Result<IPin> {
            unsafe {
                let mut pin = [None];
                self.filter.as_ref().unwrap().EnumPins()?.Next(&mut pin, None).ok()?;
                Ok(pin[0].take().unwrap())
            }
        }
    }

    impl Drop for Filter {
        fn drop(&mut self) {
            self.filter = None;
            if let Some((module, unused)) = self.dll {
                unsafe {
                    if unused() != S_FALSE {
                        println!("the DLL would let itself be unloaded");
                    }
                    let _ = FreeLibrary(module);
                }
            }
        }
    }

    /// What a pin that films counted.
    #[derive(Default)]
    struct Seen {
        pictures: AtomicU32,
        changes: AtomicU32,
        sum: AtomicI64,
        ends: AtomicI64,
        wrong: AtomicU32,
        row: std::sync::Mutex<Vec<u8>>,
    }

    /// The least that takes pictures: one pin, with Windows' own memory for them.
    #[implement(IPin, IMemInputPin)]
    struct Sink {
        seen: Arc<Seen>,
        only: Option<GUID>,
        size: AtomicU32,
    }

    impl IMemInputPin_Impl for Sink_Impl {
        fn GetAllocator(&self) -> Result<IMemAllocator> {
            Err(VFW_E_NO_ALLOCATOR.into())
        }

        fn NotifyAllocator(&self, _allocator: Ref<IMemAllocator>, _readonly: BOOL) -> Result<()> {
            Ok(())
        }

        fn GetAllocatorRequirements(&self) -> Result<ALLOCATOR_PROPERTIES> {
            Err(E_NOTIMPL.into())
        }

        fn Receive(&self, sample: Ref<IMediaSample>) -> Result<()> {
            let sample = sample.ok()?;
            unsafe {
                let (bytes, length) = (sample.GetPointer()?, sample.GetActualDataLength() as usize);
                let bytes = std::slice::from_raw_parts(bytes, length);
                let (mut from, mut to) = (0, 0);
                sample.GetTime(&mut from, &mut to)?;
                if length as u32 != self.size.load(Ordering::Relaxed) || from < self.seen.ends.swap(from + 1, Ordering::Relaxed) || to <= from {
                    self.seen.wrong.fetch_add(1, Ordering::Relaxed);
                }
                let per_row = length / HEIGHT;
                let row: Vec<u8> = bytes[per_row * 200..][..WIDTH].iter().step_by(161).copied().collect();
                let sum = row.iter().fold(0i64, |sum, &byte| sum * 31 + i64::from(byte));
                if self.seen.sum.swap(sum, Ordering::Relaxed) != sum {
                    self.seen.changes.fetch_add(1, Ordering::Relaxed);
                }
                *self.seen.row.lock().unwrap() = row;
            }
            self.seen.pictures.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }

        fn ReceiveMultiple(&self, _samples: *const Option<IMediaSample>, _count: i32) -> Result<i32> {
            Err(E_NOTIMPL.into())
        }

        fn ReceiveCanBlock(&self) -> Result<()> {
            Err(S_FALSE.into())
        }
    }

    impl IPin_Impl for Sink_Impl {
        fn Connect(&self, _pin: Ref<IPin>, _type: *const AM_MEDIA_TYPE) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn ReceiveConnection(&self, pin: Ref<IPin>, offered: *const AM_MEDIA_TYPE) -> Result<()> {
            let offered = unsafe { &*offered };
            if self.only.is_some_and(|only| only != offered.subtype) {
                return Err(VFW_E_TYPE_NOT_ACCEPTED.into());
            }
            // As a program does that looks who is asking.
            let mut info = PIN_INFO::default();
            unsafe { pin.ok()?.QueryPinInfo(&mut info)? };
            assert!(unsafe { std::mem::ManuallyDrop::take(&mut info.pFilter) }.is_some());
            self.size.store(offered.lSampleSize, Ordering::Relaxed);
            Ok(())
        }

        fn Disconnect(&self) -> Result<()> {
            Ok(())
        }

        fn ConnectedTo(&self) -> Result<IPin> {
            Err(VFW_E_NOT_CONNECTED.into())
        }

        fn ConnectionMediaType(&self, _to: *mut AM_MEDIA_TYPE) -> Result<()> {
            Err(VFW_E_NOT_CONNECTED.into())
        }

        fn QueryPinInfo(&self, _info: *mut PIN_INFO) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn QueryDirection(&self) -> Result<PIN_DIRECTION> {
            Ok(PINDIR_INPUT)
        }

        fn QueryId(&self) -> Result<PWSTR> {
            Err(E_NOTIMPL.into())
        }

        fn QueryAccept(&self, _type: *const AM_MEDIA_TYPE) -> HRESULT {
            S_OK
        }

        fn EnumMediaTypes(&self) -> Result<IEnumMediaTypes> {
            Err(E_NOTIMPL.into())
        }

        fn QueryInternalConnections(&self, _pins: OutRef<IPin>, _count: *mut u32) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn EndOfStream(&self) -> Result<()> {
            Ok(())
        }

        fn BeginFlush(&self) -> Result<()> {
            Ok(())
        }

        fn EndFlush(&self) -> Result<()> {
            Ok(())
        }

        fn NewSegment(&self, _from: i64, _to: i64, _rate: f64) -> Result<()> {
            Ok(())
        }
    }

    struct Film<'a> {
        filter: &'a Filter,
        pin: IPin,
        seen: Arc<Seen>,
    }

    impl<'a> Film<'a> {
        fn start(filter: &'a Filter, only: Option<GUID>) -> Result<Self> {
            let (pin, seen) = (filter.pin()?, Arc::<Seen>::default());
            let sink: IPin = Sink { seen: seen.clone(), only, size: 0.into() }.into();
            unsafe {
                pin.Connect(&sink, None)?;
                let filter = filter.filter.as_ref().unwrap();
                filter.Pause()?;
                filter.Run(0)?;
            }
            Ok(Self { filter, pin, seen })
        }

        fn told(&self) -> String {
            let [pictures, changes, wrong] = [&self.seen.pictures, &self.seen.changes, &self.seen.wrong].map(|count| count.load(Ordering::Relaxed));
            format!("film: {pictures} pictures, {changes} changes, {wrong} wrong, row {:?}", self.seen.row.lock().unwrap())
        }
    }

    impl Drop for Film<'_> {
        fn drop(&mut self) {
            unsafe {
                let _ = self.filter.filter.as_ref().unwrap().Stop();
                let _ = self.pin.Disconnect();
            }
        }
    }

    /// What a program that asks about the camera first is told, and each format filmed.
    fn formats(dll: &str) -> Result<()> {
        let filter = Filter::load(dll)?;
        let pin = filter.pin()?;
        let config: IAMStreamConfig = pin.cast()?;
        let (mut count, mut size) = (0, 0);
        unsafe { config.GetNumberOfCapabilities(&mut count, &mut size)? };
        for index in 0..count {
            let (mut offered, mut caps) = (ptr::null_mut(), VIDEO_STREAM_CONFIG_CAPS::default());
            unsafe {
                config.GetStreamCaps(index, &mut offered, (&raw mut caps).cast())?;
                let subtype = (*offered).subtype;
                config.SetFormat(offered)?;
                let film = Film::start(&filter, Some(subtype))?;
                sleep(Duration::from_millis(500));
                println!("{:?} {}x{}: {}", subtype.data1.to_le_bytes().map(char::from), caps.InputSize.cx, caps.InputSize.cy, film.told());
                drop(film);
                CoTaskMemFree(Some((*offered).pbFormat.cast()));
                CoTaskMemFree(Some(offered.cast()));
            }
        }
        unsafe { config.SetFormat(ptr::null()) }
    }

    fn careless(dll: &str, how: &str) -> Result<()> {
        let filter = Filter::load(dll)?;
        let film = Film::start(&filter, None)?;
        sleep(Duration::from_millis(500));
        println!("{}", film.told());
        if how != "leaves" {
            // Its main thread was all that had COM, but for the DLL's own.
            unsafe { CoUninitialize() };
            sleep(Duration::from_secs(1));
            println!("without COM, {}", film.told());
        }
        if how != "tidies" {
            std::process::exit(0);
        }
        drop(film);
        println!("stopped");
        drop(filter);
        println!("let go");
        Ok(())
    }

    fn weight() -> (u32, usize) {
        let (mut handles, mut memory) = (0, PROCESS_MEMORY_COUNTERS_EX::default());
        unsafe {
            let _ = GetProcessHandleCount(GetCurrentProcess(), &mut handles);
            let size = size_of_val(&memory) as u32;
            let _ = GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut memory).cast::<PROCESS_MEMORY_COUNTERS>(), size);
        }
        (handles, memory.PrivateUsage / 1024)
    }

    /// Loads the DLL, films a few pictures and unloads it, again and again.
    fn reload(dll: &str, times: u64) -> Result<()> {
        for time in 1..=times {
            let filter = Filter::load(dll)?;
            let film = Film::start(&filter, None)?;
            if time % 10 == 0 {
                sleep(Duration::from_millis(70));
            }
            drop(film);
            drop(filter);
            if time == 10 || time % (times / 5).max(1) == 0 {
                let (handles, memory) = weight();
                println!("reload: {time} times, {handles} handles, {memory} KB");
            }
        }
        Ok(())
    }

    fn view(section: HANDLE, access: FILE_MAP, size: usize) -> Result<*mut c_void> {
        let view = unsafe { MapViewOfFile(section, access, 0, 0, size) };
        if view.Value.is_null() { Err(windows::core::Error::from_thread()) } else { Ok(view.Value) }
    }

    fn squat(how: &str, lasts: Duration) -> Result<()> {
        let (kind, size, rights) = match how {
            "reserve" => (PAGE_READWRITE | SEC_RESERVE, 1 << 22, w!("D:(A;;GA;;;WD)")),
            "small" => (PAGE_READWRITE, 4096, w!("D:(A;;GA;;;WD)")),
            // A label that says nothing of the memory itself, and one of a level this may not have.
            "hides" => (PAGE_READWRITE, 1 << 22, w!("D:(A;;GA;;;WD)S:(ML;IO;NW;;;LW)")),
            "lies" => (PAGE_READWRITE, 1 << 22, w!("D:(A;;GA;;;WD)S:(ML;;NW;;;ME)")),
            // Open to everybody.
            _ => (PAGE_READWRITE, 1 << 22, w!("D:(A;;GA;;;WD)")),
        };
        unsafe {
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(rights, SDDL_REVISION_1, &mut descriptor, None)?;
            let attributes = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor.0, bInheritHandle: false.into() };
            let section = CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&attributes), kind, 0, size, NAME);
            let already = windows::Win32::Foundation::GetLastError();
            LocalFree(Some(HLOCAL(descriptor.0)));
            println!("squat {how} at {}: {section:?}, {already:?}", level()?);
            sleep(lasts);
            CloseHandle(section?)
        }
    }

    /// Writes numbers of all kinds over the whole memory, times and counter included.
    fn noise(lasts: Duration) -> Result<()> {
        unsafe {
            let section = OpenFileMappingW((FILE_MAP_READ | FILE_MAP_WRITE).0, false, NAME)?;
            let words = view(section, FILE_MAP_READ | FILE_MAP_WRITE, 0)?.cast::<u64>();
            let (since, mut noise, mut rounds) = (Instant::now(), 0x2545_f491_4f6c_dd1du64, 0);
            while since.elapsed() < lasts {
                for at in 0..PICTURE / 8 {
                    noise ^= noise << 13;
                    noise ^= noise >> 7;
                    noise ^= noise << 17;
                    words.add(at).write_volatile(noise);
                    // The times are now and then right, so that the pictures count.
                    if at % 1000 == 0 {
                        words.write_volatile(noise);
                        words.add(1).write_volatile(windows::Win32::System::SystemInformation::GetTickCount64());
                        words.add(2).write_volatile(noise);
                    }
                }
                rounds += 1;
            }
            println!("noise: {rounds} rounds");
            CloseHandle(section)
        }
    }

    /// The level of rights this runs with: 8192 is the usual, 4096 a low one.
    fn level() -> Result<u32> {
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
            let (mut label, mut size) = ([0u64; 16], 0);
            GetTokenInformation(token, TokenIntegrityLevel, Some(label.as_mut_ptr().cast()), size_of_val(&label) as u32, &mut size)?;
            CloseHandle(token)?;
            Ok(*GetSidSubAuthority((*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid, 0))
        }
    }

    fn peek() -> Result<()> {
        println!("peek at {}", level()?);
        if let Ok(view) = unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, NAME) }.and_then(|section| view(section, FILE_MAP_READ, 0)) {
            let words = unsafe { std::slice::from_raw_parts(view.cast::<u64>(), 3 + PICTURE / 8) };
            println!("peek: {} of {} words of a picture", words[3..].iter().filter(|&&word| word != 0).count(), PICTURE / 8);
        }
        for (what, access) in [("read", FILE_MAP_READ), ("write", FILE_MAP_WRITE), ("execute", FILE_MAP_EXECUTE)] {
            match unsafe { OpenFileMappingW(access.0, false, NAME) }.and_then(|section| view(section, access, 0)) {
                Ok(view) => println!("peek: may {what}, starts with {}", if access == FILE_MAP_READ { unsafe { view.cast::<u64>().read_volatile() } } else { 0 }),
                Err(err) => println!("peek: may not {what}, {err}"),
            }
        }
        Ok(())
    }
}
