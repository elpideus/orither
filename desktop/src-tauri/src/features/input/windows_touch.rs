//! Two fingers on the screen for a pinch: programs zoom with it as on a touch screen, smoothly,
//! where Windows lets nobody zoom the whole screen smoothly. Like the mouse, it reaches no
//! program that runs with more rights than Orither.

use std::{
    ffi::c_void,
    mem::{transmute, zeroed},
    sync::OnceLock,
    time::Duration,
};

use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
    UI::{
        Controls::{POINTER_FEEDBACK_MODE, POINTER_FEEDBACK_NONE, POINTER_TYPE_INFO, POINTER_TYPE_INFO_0},
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Input::Pointer::{
            POINTER_FLAG_DOWN, POINTER_FLAG_INCONTACT, POINTER_FLAG_INRANGE, POINTER_FLAG_UP, POINTER_FLAG_UPDATE, POINTER_INFO,
            POINTER_TOUCH_INFO,
        },
        WindowsAndMessaging::{POINTER_INPUT_TYPE, PT_TOUCH, TOUCH_MASK_CONTACTAREA},
    },
};
use windows_sys::{core::BOOL, w};

use super::windows_pinch::{Pinch, Point, Screen, Touch};

/// Windows takes a finger it hears nothing of for gone after a tenth of a second.
pub const AGAIN_AFTER: Duration = Duration::from_millis(40);
/// Half the width of a fingertip, in pixels.
const FINGERTIP: i32 = 2;

type Create = unsafe extern "system" fn(POINTER_INPUT_TYPE, u32, POINTER_FEEDBACK_MODE) -> *mut c_void;
type Inject = unsafe extern "system" fn(*mut c_void, *const POINTER_TYPE_INFO, u32) -> BOOL;

/// Windows' functions for touch, which it has from version 1809 of Windows 10: older ones would
/// not start a program linked to them.
struct Functions {
    create: Create,
    inject: Inject,
}

fn functions() -> Option<&'static Functions> {
    static FUNCTIONS: OnceLock<Option<Functions>> = OnceLock::new();
    FUNCTIONS
        .get_or_init(|| {
            // SAFETY: user32 is loaded in every program with a window, and the types are the
            // functions' own, from Microsoft's documentation.
            unsafe {
                let user32 = GetModuleHandleW(w!("user32.dll"));
                Some(Functions {
                    create: transmute::<unsafe extern "system" fn() -> isize, Create>(GetProcAddress(user32, c"CreateSyntheticPointerDevice".as_ptr().cast())?),
                    inject: transmute::<unsafe extern "system" fn() -> isize, Inject>(GetProcAddress(user32, c"InjectSyntheticPointerInput".as_ptr().cast())?),
                })
            }
        })
        .as_ref()
}

pub fn available() -> bool {
    functions().is_some()
}

/// The screen a point is on, or the nearest to it.
pub fn screen_at((x, y): Point) -> Screen {
    // SAFETY: both only read, into what is given to them.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..zeroed() };
        GetMonitorInfoW(monitor, &mut info);
        let (mut dpi, mut same) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        let RECT { left, top, right, bottom } = info.rcMonitor;
        Screen { left, top, right, bottom, scale: f64::from(dpi) / 96.0 }
    }
}

/// A touch screen of Orither's own, and the pinch on it.
#[derive(Default)]
pub struct Fingers {
    /// Kept once made, until Orither quits.
    device: Option<*mut c_void>,
    pinch: Option<Pinch>,
}

impl Fingers {
    pub fn down(&self) -> bool {
        self.pinch.is_some()
    }

    /// The phone's fingers are `scale` times as far apart as when they landed.
    pub fn pinch(&mut self, scale: f64, pointer: Point) {
        if self.pinch.is_none() {
            let (pinch, touch) = Pinch::start(pointer, screen_at(pointer));
            self.pinch = Some(pinch);
            self.touch(touch);
        }
        let touches = self.pinch.as_mut().map(|pinch| pinch.to(scale));
        touches.into_iter().flatten().for_each(|touch| self.touch(touch));
    }

    /// Says again where the resting fingers are.
    pub fn rest(&mut self) {
        if let Some(fingers) = self.pinch.as_ref().map(Pinch::fingers) {
            self.touch(Touch::Move(fingers));
        }
    }

    pub fn lift(&mut self) {
        if let Some(pinch) = self.pinch.take() {
            self.touch(Touch::Up(pinch.fingers()));
        }
    }

    fn touch(&mut self, touch: Touch) {
        let Some(functions) = functions() else { return };
        // SAFETY: Windows makes the device, for two fingers.
        let device = *self.device.get_or_insert_with(|| unsafe { (functions.create)(PT_TOUCH, 2, POINTER_FEEDBACK_NONE) });
        let (fingers, flags) = match touch {
            Touch::Down(fingers) => (fingers, POINTER_FLAG_DOWN | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT),
            Touch::Move(fingers) => (fingers, POINTER_FLAG_UPDATE | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT),
            Touch::Up(fingers) => (fingers, POINTER_FLAG_UP),
        };
        let contacts = [0, 1].map(|finger| {
            let (x, y) = fingers[finger];
            let touch = POINTER_TOUCH_INFO {
                pointerInfo: POINTER_INFO {
                    pointerType: PT_TOUCH,
                    pointerId: finger as u32,
                    pointerFlags: flags,
                    ptPixelLocation: POINT { x, y },
                    ..Default::default()
                },
                touchMask: TOUCH_MASK_CONTACTAREA,
                rcContact: RECT { left: x - FINGERTIP, top: y - FINGERTIP, right: x + FINGERTIP, bottom: y + FINGERTIP },
                ..Default::default()
            };
            POINTER_TYPE_INFO { r#type: PT_TOUCH, Anonymous: POINTER_TYPE_INFO_0 { touchInfo: touch } }
        });
        // SAFETY: both contacts are filled in.
        if unsafe { (functions.inject)(device, contacts.as_ptr(), 2) } == 0 {
            tracing::debug!("Windows refused {touch:?}: {}", std::io::Error::last_os_error());
        }
    }
}
