//! The few functions of Media Foundation this needs, looked up as they are needed: editions of
//! Windows for Europe and Korea ("N") come without it, and a program linked to it would not
//! start there at all.

use std::{ffi::c_void, mem::transmute, sync::OnceLock};

use anyhow::{Result, anyhow};
use windows::{
    Win32::{
        Media::MediaFoundation::{
            IMFActivate, IMFMediaBuffer, IMFMediaType, IMFSample, MF_VERSION, MFSTARTUP_LITE, MFT_ENUM_FLAG, MFT_REGISTER_TYPE_INFO,
        },
        System::{
            Com::CoTaskMemFree,
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        },
    },
    core::{GUID, HRESULT, PCSTR, s, w},
};

const MISSING: &str = "This edition of Windows comes without Media Feature Pack, which Orither needs to send pictures. \
    Add it in Windows' Settings, under Optional features";

type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type CreateMediaType = unsafe extern "system" fn(*mut Option<IMFMediaType>) -> HRESULT;
type CreateSample = unsafe extern "system" fn(*mut Option<IMFSample>) -> HRESULT;
type CreateMemoryBuffer = unsafe extern "system" fn(u32, *mut Option<IMFMediaBuffer>) -> HRESULT;
type EnumTransforms = unsafe extern "system" fn(
    GUID,
    u32,
    *const MFT_REGISTER_TYPE_INFO,
    *const MFT_REGISTER_TYPE_INFO,
    *mut *mut Option<IMFActivate>,
    *mut u32,
) -> HRESULT;

/// Media Foundation, started for as long as this program runs.
pub struct Mf {
    media_type: CreateMediaType,
    sample: CreateSample,
    memory_buffer: CreateMemoryBuffer,
    transforms: EnumTransforms,
}

/// Media Foundation, or what a person can do about it not being there.
pub fn mf() -> Result<&'static Mf> {
    static MF: OnceLock<Option<Mf>> = OnceLock::new();
    MF.get_or_init(|| Mf::load().inspect_err(|err| tracing::warn!("Media Foundation: {err}")).ok()).as_ref().ok_or_else(|| anyhow!(MISSING))
}

impl Mf {
    fn load() -> windows::core::Result<Self> {
        // SAFETY: the types above are the functions' own, from Microsoft's documentation.
        unsafe {
            let library = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let find = |name: PCSTR| -> windows::core::Result<*const c_void> {
                Ok(GetProcAddress(library, name).ok_or_else(windows::core::Error::from_thread)? as *const c_void)
            };
            let startup: Startup = transmute(find(s!("MFStartup"))?);
            startup(MF_VERSION, MFSTARTUP_LITE).ok()?;
            Ok(Self {
                media_type: transmute::<*const c_void, CreateMediaType>(find(s!("MFCreateMediaType"))?),
                sample: transmute::<*const c_void, CreateSample>(find(s!("MFCreateSample"))?),
                memory_buffer: transmute::<*const c_void, CreateMemoryBuffer>(find(s!("MFCreateMemoryBuffer"))?),
                transforms: transmute::<*const c_void, EnumTransforms>(find(s!("MFTEnumEx"))?),
            })
        }
    }

    pub fn media_type(&self) -> windows::core::Result<IMFMediaType> {
        let mut made = None;
        unsafe { (self.media_type)(&mut made) }.ok()?;
        Ok(made.expect("a media type came with success"))
    }

    /// A sample of `size` bytes, empty yet.
    pub fn sample(&self, size: u32) -> windows::core::Result<(IMFSample, IMFMediaBuffer)> {
        let (mut sample, mut buffer) = (None, None);
        unsafe {
            (self.sample)(&mut sample).ok()?;
            (self.memory_buffer)(size, &mut buffer).ok()?;
        }
        let (sample, buffer) = (sample.expect("a sample came with success"), buffer.expect("a buffer came with success"));
        unsafe { sample.AddBuffer(&buffer)? };
        Ok((sample, buffer))
    }

    /// The transforms of `category` that turn `from` into `to`, the best first.
    pub fn transforms(&self, category: GUID, flags: MFT_ENUM_FLAG, from: MFT_REGISTER_TYPE_INFO, to: MFT_REGISTER_TYPE_INFO) -> Vec<IMFActivate> {
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        unsafe {
            if (self.transforms)(category, flags.0 as u32, &from, &to, &mut list, &mut count).is_err() || list.is_null() {
                return Vec::new();
            }
            // SAFETY: Windows gives an array of `count`, which is ours to free with what is in it.
            let found = (0..count as usize).filter_map(|at| list.add(at).read()).collect();
            CoTaskMemFree(Some(list.cast()));
            found
        }
    }
}
