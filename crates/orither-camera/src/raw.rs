//! All of this crate that Rust cannot check. Everywhere else `unsafe` does not appear.
//!
//! First the memory that Orither and the programs that film share, then what DirectShow's
//! interfaces hand over as bare pointers.
//!
//! One exception to Rust's rules: [`put`], [`id`], [`name`] and [`Type::fits`] are safe to call and
//! trust the pointers they get. They are only for pointers that a COM caller gave, unchanged or one
//! of the places in its list, and for nothing else.

use std::{ffi::c_void, marker::PhantomData, mem, ptr, slice};

use windows::{
    Win32::{
        Foundation::{
            CLASS_E_CLASSNOTAVAILABLE, CloseHandle, E_ACCESSDENIED, E_FAIL, ERROR_FILE_NOT_FOUND, E_OUTOFMEMORY, E_POINTER, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree, S_FALSE, S_OK,
        },
        Graphics::Gdi::BITMAPINFOHEADER,
        Media::{
            DirectShow::{ALLOCATOR_PROPERTIES, IFilterGraph, IMemAllocator, IMemInputPin, IPin},
            IReferenceClock,
            MediaFoundation::{AM_MEDIA_TYPE, CLSID_MemoryAllocator, FORMAT_VideoInfo, MEDIATYPE_Video, VIDEOINFOHEADER},
        },
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
                SE_KERNEL_OBJECT,
            },
            ACE_HEADER, ACL, GetAce, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, LABEL_SECURITY_INFORMATION,
            OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SYSTEM_MANDATORY_LABEL_ACE, TOKEN_QUERY, TOKEN_USER,
            TokenUser,
        },
        Storage::FileSystem::READ_CONTROL,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, CO_MTA_USAGE_COOKIE, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED, CoCreateInstance,
                CoDecrementMTAUsage, CoIncrementMTAUsage, CoInitializeEx, CoTaskMemAlloc, CoTaskMemFree, CoUninitialize, IClassFactory,
            },
            LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleHandleExW},
            Memory::{
                CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEM_COMMIT, MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS,
                MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile, VirtualQuery,
            },
            SystemInformation::GetTickCount64,
            SystemServices::{SECURITY_MANDATORY_MEDIUM_RID, SYSTEM_MANDATORY_LABEL_ACE_TYPE},
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    },
    core::{Error, GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, PWSTR, Result, w},
};

use crate::{
    CLASS,
    board::Board,
    filter,
    picture::{FPS, Format, HEIGHT, WIDTH},
};

/// The memory's name, in the person's own session. Its number goes up when [`Board`] changes, as
/// a program may film with an older DLL than the Orither that runs.
const NAME: PCWSTR = w!("Local\\Orither.Camera.1");

/// The memory with the [`Board`], mapped into this program.
pub struct Memory {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    section: HANDLE,
}

// SAFETY: the view and the handle belong to the program, not to a thread, and all of a `Board` is
// atomic.
unsafe impl Send for Memory {}
unsafe impl Sync for Memory {}

impl Memory {
    /// Orither's side: makes the memory, or takes it up again where a program that films still
    /// has it from the last time. This person's account owns it, and nobody else may open it, nor
    /// a program of theirs that runs with fewer rights, such as a page in a browser. Where one of
    /// those made it first, it is refused, and there is no other name to go to.
    pub fn make() -> Result<Self> {
        match Self::open() {
            Err(err) if err.code() == ERROR_FILE_NOT_FOUND.to_hresult() => {}
            opened => return opened,
        }
        let person = person()?;
        let rights = HSTRING::from(format!("O:{person}D:P(A;;GA;;;{person})S:(ML;;NRNWNX;;;ME)"));
        unsafe {
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&rights, SDDL_REVISION_1, &mut descriptor, None)?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let section = CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&attributes), PAGE_READWRITE, 0, size_of::<Board>() as u32, NAME);
            LocalFree(Some(HLOCAL(descriptor.0)));
            // Another program may have made one of that name meanwhile, so it is checked too.
            Self::map(section?, &person)
        }
    }

    /// The other side: opens the memory, if Orither has made it.
    pub fn open() -> Result<Self> {
        let person = person()?;
        unsafe { Self::map(OpenFileMappingW((FILE_MAP_READ | FILE_MAP_WRITE).0 | READ_CONTROL.0, false, NAME)?, &person) }
    }

    /// Takes over `section`, and maps it if it is this person's, whole and large enough.
    ///
    /// # Safety
    ///
    /// `section` is a file mapping that nobody else closes.
    unsafe fn map(section: HANDLE, person: &str) -> Result<Self> {
        unsafe {
            let mut memory = Self { view: MEMORY_MAPPED_VIEW_ADDRESS::default(), section };
            // Another account, or a program that runs with fewer rights, could have made it first, to
            // show its own pictures or to see these.
            let (owner, level) = made_by(section)?;
            if owner != person || level < SECURITY_MANDATORY_MEDIUM_RID as u32 {
                return Err(E_ACCESSDENIED.into());
            }
            // Windows refuses this for a smaller one.
            memory.view = MapViewOfFile(section, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, size_of::<Board>());
            if memory.view.Value.is_null() {
                return Err(Error::from_thread());
            }
            // One that is only reserved maps too, and the first touch of it would end the program.
            let mut pages = MEMORY_BASIC_INFORMATION::default();
            let told = VirtualQuery(Some(memory.view.Value), &mut pages, size_of_val(&pages));
            let whole = pages.State == MEM_COMMIT && pages.Protect == PAGE_READWRITE && pages.RegionSize >= size_of::<Board>();
            if told == size_of_val(&pages) && whole { Ok(memory) } else { Err(E_ACCESSDENIED.into()) }
        }
    }

    pub fn board(&self) -> &Board {
        // SAFETY: `map` gave it only with a view this large, at the start of a page, which stays
        // until `drop`. Any bytes are a `Board`, and what others change meanwhile is atomic.
        unsafe { &*self.view.Value.cast::<Board>() }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        unsafe {
            if !self.view.Value.is_null() {
                let _ = UnmapViewOfFile(self.view);
            }
            let _ = CloseHandle(self.section);
        }
    }
}

/// Milliseconds since Windows started.
pub fn now() -> u64 {
    unsafe { GetTickCount64() }
}

/// The account that owns an object, by the text of its SID, and the level of rights it was made
/// with, which Windows writes on it if that is less than usual.
///
/// # Safety
///
/// `object` is an open handle.
unsafe fn made_by(object: HANDLE) -> Result<(String, u32)> {
    let (mut sid, mut labels, mut descriptor) = (PSID::default(), ptr::null_mut(), PSECURITY_DESCRIPTOR::default());
    let wanted = OWNER_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION;
    unsafe {
        GetSecurityInfo(object, SE_KERNEL_OBJECT, wanted, Some(&mut sid), None, None, Some(&mut labels), Some(&mut descriptor)).ok()?;
        let made_by = text(sid).map(|owner| (owner, lowest(labels)));
        LocalFree(Some(HLOCAL(descriptor.0)));
        made_by
    }
}

/// The lowest level among `labels`, whatever else they say. None counts as the usual one.
///
/// # Safety
///
/// `labels` is null or a list that Windows gave.
unsafe fn lowest(labels: *const ACL) -> u32 {
    let mut lowest = SECURITY_MANDATORY_MEDIUM_RID as u32;
    if labels.is_null() {
        return lowest;
    }
    let (mut label, mut at) = (ptr::null_mut(), 0);
    unsafe {
        while GetAce(labels, at, &mut label).is_ok() {
            at += 1;
            if u32::from((*label.cast::<ACE_HEADER>()).AceType) == SYSTEM_MANDATORY_LABEL_ACE_TYPE {
                let sid = PSID((&raw mut (*label.cast::<SYSTEM_MANDATORY_LABEL_ACE>()).SidStart).cast());
                let parts = *GetSidSubAuthorityCount(sid);
                // The level is the last part. A label without any has no rights at all.
                lowest = lowest.min(if parts == 0 { 0 } else { *GetSidSubAuthority(sid, u32::from(parts) - 1) });
            }
        }
    }
    lowest
}

/// The account this program runs for, by the text of its SID.
fn person() -> Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        // A SID takes 68 bytes at most, behind a structure of 16. Eight at a time, for its
        // alignment.
        let (mut user, mut size) = ([0u64; 16], 0);
        let known = GetTokenInformation(token, TokenUser, Some(user.as_mut_ptr().cast::<c_void>()), size_of_val(&user) as u32, &mut size);
        let _ = CloseHandle(token);
        known?;
        // SAFETY: Windows filled the buffer with a TOKEN_USER, which points into it.
        text((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}

/// # Safety
///
/// `sid` is null or points at a SID.
unsafe fn text(sid: PSID) -> Result<String> {
    unsafe {
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text)?;
        let said = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(said?)
    }
}

/// Writes what a method hands back through its caller's pointer.
pub fn put<T>(to: *mut T, value: T) -> Result<()> {
    if to.is_null() {
        return Err(E_POINTER.into());
    }
    // SAFETY: by COM's rules a caller gives null or room for one.
    unsafe { to.write_unaligned(value) };
    Ok(())
}

/// What a caller's pointer to a class or a property's name says, which may be null.
pub fn id(from: *const GUID) -> GUID {
    // SAFETY: by COM's rules a caller gives null or one of these.
    unsafe { from.as_ref() }.copied().unwrap_or_default()
}

/// Hands out `object` as the interface that is asked for.
pub fn query(object: &IUnknown, wanted: *const GUID, to: *mut *mut c_void) -> HRESULT {
    if wanted.is_null() || to.is_null() {
        return E_POINTER;
    }
    // SAFETY: neither is null, so by COM's rules both are the caller's.
    unsafe {
        to.write(ptr::null_mut());
        object.query(wanted, to)
    }
}

/// # Safety
///
/// COM calls it with pointers it owns.
#[unsafe(no_mangle)]
unsafe extern "system" fn DllGetClassObject(class: *const GUID, wanted: *const GUID, to: *mut *mut c_void) -> HRESULT {
    filter::code(|| {
        if id(class) != GUID::from_u128(CLASS) {
            return Err(CLASS_E_CLASSNOTAVAILABLE.into());
        }
        stay()?;
        let factory: IClassFactory = filter::Factory.into();
        query(&factory.into(), wanted, to).ok()
    })
}

/// Keeps the DLL in the program until that ends. COM lets go of its DLLs when a program is done
/// with it, whatever `DllCanUnloadNow` says, though the thread that films may still run, and so may
/// what Rust does when a program's own threads end.
fn stay() -> Result<()> {
    let flags = GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS;
    let mut ours = Default::default();
    // SAFETY: with this flag it takes an address in the DLL instead of a name.
    unsafe { GetModuleHandleExW(flags, PCWSTR(stay as *const () as *const u16), &mut ours) }
}

#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

/// COM on the thread that has this, until it is dropped, for what filters behind this one make
/// while they take a picture.
pub struct Com(PhantomData<*const ()>);

impl Com {
    pub fn start() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED | COINIT_DISABLE_OLE1DDE).ok()? };
        Ok(Self(PhantomData))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: it stays on its thread, where `start` succeeded.
        unsafe { CoUninitialize() };
    }
}

/// Text that the caller frees, as COM's methods hand it out.
pub fn handed_out(text: &[u16; 128]) -> Result<PWSTR> {
    unsafe {
        let room = CoTaskMemAlloc(size_of_val(text)).cast::<[u16; 128]>();
        put(room, *text).map_err(|_| Error::from(E_OUTOFMEMORY))?;
        Ok(PWSTR(room.cast()))
    }
}

/// A caller's text, as far as it fits, with a zero behind it. None at all is empty.
pub fn name(text: &PCWSTR) -> [u16; 128] {
    let mut name = [0; 128];
    if !text.is_null() {
        for (at, letter) in name[..127].iter_mut().enumerate() {
            // SAFETY: a zero ends the text, and nothing behind it is read.
            *letter = unsafe { text.0.add(at).read() };
            if *letter == 0 {
                break;
            }
        }
    }
    name
}

/// The graph a filter is in. It holds the filter and says when it lets go of it, so by
/// DirectShow's rules the filter does not hold it.
pub struct Graph(*mut c_void);

impl Graph {
    pub fn new(graph: Option<&IFilterGraph>) -> Self {
        Self(graph.map_or(ptr::null_mut(), Interface::as_raw))
    }

    pub fn get(&self) -> Option<IFilterGraph> {
        // SAFETY: the graph is there for as long as it has not said otherwise.
        unsafe { IFilterGraph::from_raw_borrowed(&self.0) }.cloned()
    }
}

fn subtype(format: Format) -> GUID {
    GUID::from_values(u32::from_le_bytes(format.code()), 0, 0x10, [0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71])
}

/// How DirectShow describes one of the camera's formats.
pub struct Type(AM_MEDIA_TYPE);

impl Type {
    pub fn new(format: Format) -> Result<Self> {
        let header = VIDEOINFOHEADER {
            dwBitRate: format.size() as u32 * 8 * FPS,
            AvgTimePerFrame: filter::PICTURE_TIME,
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: WIDTH as i32,
                biHeight: HEIGHT as i32,
                biPlanes: 1,
                biBitCount: format.bits(),
                biCompression: u32::from_le_bytes(format.code()),
                biSizeImage: format.size() as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        let room = unsafe { CoTaskMemAlloc(size_of::<VIDEOINFOHEADER>()) }.cast::<VIDEOINFOHEADER>();
        put(room, header).map_err(|_| Error::from(E_OUTOFMEMORY))?;
        Ok(Self(AM_MEDIA_TYPE {
            majortype: MEDIATYPE_Video,
            subtype: subtype(format),
            bFixedSizeSamples: true.into(),
            lSampleSize: format.size() as u32,
            formattype: FORMAT_VideoInfo,
            cbFormat: size_of::<VIDEOINFOHEADER>() as u32,
            pbFormat: room.cast(),
            ..Default::default()
        }))
    }

    /// Writes it where the caller has room for one, and leaves its parts to the caller.
    pub fn write(self, to: *mut AM_MEDIA_TYPE) -> Result<()> {
        if to.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: `self` is forgotten, so only the copy frees the parts.
        let whole = unsafe { ptr::read(&self.0) };
        mem::forget(self);
        put(to, whole)
    }

    /// The same in room of its own, which the caller frees too.
    pub fn hand_out(self) -> Result<*mut AM_MEDIA_TYPE> {
        let room = unsafe { CoTaskMemAlloc(size_of::<AM_MEDIA_TYPE>()) }.cast();
        self.write(room).map_err(|_| Error::from(E_OUTOFMEMORY))?;
        Ok(room)
    }

    /// Whether what a caller asks for is this format, or leaves it open.
    pub fn fits(asked: *const AM_MEDIA_TYPE, format: Format) -> bool {
        // SAFETY: by DirectShow's rules a caller gives null or one of these.
        let Some(asked) = (unsafe { asked.as_ref() }) else { return true };
        let open = GUID::default();
        if ![open, MEDIATYPE_Video].contains(&asked.majortype) || ![open, subtype(format)].contains(&asked.subtype) {
            return false;
        }
        if asked.formattype == open {
            return true;
        }
        if asked.formattype != FORMAT_VideoInfo || asked.pbFormat.is_null() || (asked.cbFormat as usize) < size_of::<VIDEOINFOHEADER>() {
            return false;
        }
        // SAFETY: the block is as long as it says, which is enough.
        let picture = unsafe { asked.pbFormat.cast::<VIDEOINFOHEADER>().read_unaligned() }.bmiHeader;
        picture.biWidth == WIDTH as i32 && picture.biHeight.unsigned_abs() == HEIGHT as u32
    }
}

impl Drop for Type {
    fn drop(&mut self) {
        // SAFETY: it was made with CoTaskMemAlloc, and `write` forgets what it gives away.
        unsafe { CoTaskMemFree(Some(self.0.pbFormat.cast())) };
    }
}

/// The time the graph goes by.
pub struct Clock(pub IReferenceClock);

// SAFETY: DirectShow's clocks, pins and allocators are called from any thread, and its streaming
// threads are why.
unsafe impl Send for Clock {}
unsafe impl Sync for Clock {}

impl Clock {
    /// In units of 100 ns.
    pub fn now(&self) -> Option<i64> {
        unsafe { self.0.GetTime() }.ok()
    }
}

/// The program's pin that takes the pictures, and the memory they go in.
pub struct Taker {
    pub pin: IPin,
    pub format: Format,
    input: IMemInputPin,
    allocator: IMemAllocator,
    // Last, as COM unloads the DLLs that the others are from.
    _stays: ComStays,
}

/// Keeps COM in the program, though not on any one thread, until it is dropped. A program may be
/// done with COM before it lets go of the filter.
struct ComStays(CO_MTA_USAGE_COOKIE);

impl ComStays {
    fn new() -> Result<Self> {
        Ok(Self(unsafe { CoIncrementMTAUsage()? }))
    }
}

impl Drop for ComStays {
    fn drop(&mut self) {
        // SAFETY: it is what `new` got, and given back once.
        let _ = unsafe { CoDecrementMTAUsage(self.0) };
    }
}

// SAFETY: as for `Clock`.
unsafe impl Send for Taker {}
unsafe impl Sync for Taker {}

impl Taker {
    /// Connects `ours` with `theirs`, if they take this format.
    pub fn connect(ours: &IPin, theirs: &IPin, format: Format) -> Result<Self> {
        let offered = Type::new(format)?;
        unsafe { theirs.ReceiveConnection(ours, &offered.0)? };
        let taker = Self::agree(theirs, format);
        if taker.is_err() {
            let _ = unsafe { theirs.Disconnect() };
        }
        taker
    }

    /// Settles on memory for pictures of this format: theirs, or Windows' own.
    fn agree(theirs: &IPin, format: Format) -> Result<Self> {
        let stays = ComStays::new()?;
        let input: IMemInputPin = theirs.cast()?;
        let size = format.size() as i32;
        let suits = |allocator: IMemAllocator| unsafe {
            let wish = input.GetAllocatorRequirements().unwrap_or_default();
            let ours = ALLOCATOR_PROPERTIES {
                cBuffers: wish.cBuffers.clamp(2, 8),
                cbBuffer: size,
                cbAlign: wish.cbAlign.max(1),
                cbPrefix: wish.cbPrefix.max(0),
            };
            if allocator.SetProperties(&ours)?.cbBuffer < size {
                return Err(E_FAIL.into());
            }
            input.NotifyAllocator(&allocator, false)?;
            Ok(allocator)
        };
        let allocator = unsafe { input.GetAllocator() }
            .and_then(suits)
            .or_else(|_| suits(unsafe { CoCreateInstance(&CLSID_MemoryAllocator, None, CLSCTX_INPROC_SERVER)? }))?;
        Ok(Self { pin: theirs.clone(), format, input, allocator, _stays: stays })
    }

    /// Lets pictures through, or not any more, which also ends a wait for memory.
    pub fn open(&self, open: bool) -> Result<()> {
        unsafe { if open { self.allocator.Commit() } else { self.allocator.Decommit() } }
    }

    /// Gives them an NV12 picture for the time between two moments. False once they take no more.
    pub fn take(&self, picture: &[u8], (from, to): (i64, i64), first: bool) -> Result<bool> {
        unsafe {
            let mut sample = None;
            self.allocator.GetBuffer(&mut sample, None, None, 0)?;
            let sample = sample.ok_or(E_POINTER)?;
            let (bytes, size) = (sample.GetPointer()?, self.format.size());
            if bytes.is_null() || sample.GetSize() < size as i32 {
                return Err(E_FAIL.into());
            }
            // SAFETY: the sample is ours until it is given on, and at least this long.
            self.format.write(picture, slice::from_raw_parts_mut(bytes, size));
            sample.SetActualDataLength(size as i32)?;
            sample.SetTime(Some(&from), Some(&to))?;
            sample.SetSyncPoint(true)?;
            sample.SetDiscontinuity(first)?;
            // By its bare result, as one of the good ones says that they take no more.
            let taken = (self.input.vtable().Receive)(self.input.as_raw(), sample.as_raw());
            taken.ok()?;
            Ok(taken == S_OK)
        }
    }
}
