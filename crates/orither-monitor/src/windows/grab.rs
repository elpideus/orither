//! A monitor's picture by Windows Graphics Capture, with the pointer in it. It copes with
//! laptops that have two graphics cards, where desktop duplication fails on the wrong one.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use anyhow::{Context as _, Result, anyhow};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::{
                D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
                D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
            },
            Dxgi::IDXGIDevice,
            Gdi::HMONITOR,
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
    },
    core::{IInspectable, Interface, factory},
};

use super::event::Event;

/// Windows draws straight into one while the other waits to be read.
const POOL: i32 = 2;
const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

/// Whether this Windows can show a monitor to a program: from version 1903 of Windows 10.
pub fn supported() -> bool {
    GraphicsCaptureSession::IsSupported().unwrap_or(false) && factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().is_ok()
}

/// A capture that runs until it is dropped.
pub struct Grab {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    shared: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    /// The picture's copy in memory the processor reads.
    copy: ID3D11Texture2D,
    /// Signalled when there is a new picture, and when the monitor goes.
    pub arrived: Arc<Event>,
    gone: Arc<AtomicBool>,
}

impl Grab {
    pub fn start(monitor: HMONITOR) -> Result<Self> {
        let (device, context) = graphics()?;
        let item: GraphicsCaptureItem =
            unsafe { factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForMonitor(monitor) }.context("that screen is gone")?;
        let shared: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)? }.cast()?;
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&shared, FORMAT, POOL, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        // Windows draws a yellow border round a captured screen, which stays: whoever sits at the
        // computer sees by it that somebody else sees the screen.
        let (arrived, gone) = (Arc::new(Event::new()?), Arc::new(AtomicBool::new(false)));
        let tell = arrived.clone();
        pool.FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |_, _| {
            tell.signal();
            Ok(())
        }))?;
        let (tell, over) = (arrived.clone(), gone.clone());
        item.Closed(&TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| {
            over.store(true, Ordering::Release);
            tell.signal();
            Ok(())
        }))?;
        session.StartCapture()?;
        let copy = readable(&device, size)?;
        Ok(Self { device, context, shared, pool, session, size, copy, arrived, gone })
    }

    /// Hands the newest picture to `read` (blue, green, red and unused bytes, how far apart its
    /// rows are, and its size), when there is one since the last.
    pub fn newest(&mut self, read: impl FnOnce(&[u8], usize, (u32, u32)) -> Result<()>) -> Result<bool> {
        if self.gone.load(Ordering::Acquire) {
            return Err(anyhow!("the screen was unplugged or turned off"));
        }
        // An error stands for none, as Windows' own bindings return a null for it.
        let mut newest = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            newest = Some(frame);
        }
        let Some(frame) = newest else { return Ok(false) };
        let size = frame.ContentSize()?;
        if size != self.size {
            drop(frame);
            self.size = size;
            self.copy = readable(&self.device, size)?;
            self.pool.Recreate(&self.shared, FORMAT, POOL, size)?;
            // The next picture comes at the new size.
            return Ok(false);
        }
        unsafe {
            let picture: ID3D11Texture2D = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
            self.context.CopyResource(&self.copy, &picture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&self.copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).context("reading the screen's picture")?;
            let stride = mapped.RowPitch as usize;
            // SAFETY: Windows mapped this many rows of this length, until `Unmap`.
            let bytes = std::slice::from_raw_parts(mapped.pData.cast::<u8>(), stride * size.Height as usize);
            let done = read(bytes, stride, (size.Width as u32, size.Height as u32));
            self.context.Unmap(&self.copy, 0);
            done.map(|()| true)
        }
    }
}

impl Drop for Grab {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// The graphics card, or Windows' own drawing on the processor where there is none.
fn graphics() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let open = |kind: D3D_DRIVER_TYPE| -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        Ok((device.expect("a device came with success"), context.expect("a context came with success")))
    };
    open(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| open(D3D_DRIVER_TYPE_WARP)).context("Windows' graphics do not start")
}

fn readable(device: &ID3D11Device, size: SizeInt32) -> Result<ID3D11Texture2D> {
    let mut description = D3D11_TEXTURE2D_DESC {
        Width: size.Width as u32,
        Height: size.Height as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Usage: D3D11_USAGE_STAGING,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        ..Default::default()
    };
    description.SampleDesc.Count = 1;
    let mut texture = None;
    unsafe { device.CreateTexture2D(&description, None, Some(&mut texture))? };
    Ok(texture.expect("a texture came with success"))
}
