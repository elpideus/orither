//! The computer's own monitors, for a phone to look at. Windows lets any program capture
//! them and asks nobody, so asking the person first is the caller's part.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use windows::{
    Win32::{
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW},
        UI::WindowsAndMessaging::SetCursorPos,
    },
    core::BOOL,
};

use crate::video::{Picture, Video};

/// One of the computer's monitors.
#[derive(Clone, Debug, Default)]
pub struct Screen {
    /// What Windows calls it, such as `DISPLAY1`.
    pub name: Option<String>,
    /// Where it is on the desk, in pixels.
    pub position: Option<(i32, i32)>,
    pub size: Option<(i32, i32)>,
}

/// The monitors as they were when it was opened. Dropping it ends their pictures.
pub struct Screens {
    /// Left to right, then top to bottom.
    pub screens: Vec<Screen>,
    /// Their handles, which Windows takes from any thread.
    monitors: Vec<isize>,
    open: Arc<()>,
}

impl Screens {
    pub fn open() -> Result<Self> {
        let mut found = monitors()?;
        found.sort_by_key(|(_, screen)| screen.position);
        let (monitors, screens) = found.into_iter().unzip();
        Ok(Self { screens, monitors, open: Arc::default() })
    }

    /// Puts the pointer in the middle of screen `index` (from 0), so that the trackpad moves it
    /// where the phone looks.
    pub fn point_at(&self, index: usize) {
        let Some(screen) = self.screens.get(index) else { return };
        let ((x, y), (width, height)) = (screen.position.unwrap_or_default(), screen.size.unwrap_or_default());
        if let Err(err) = unsafe { SetCursorPos(x + width / 2, y + height / 2) } {
            tracing::debug!("moving the pointer to screen {}: {err}", index + 1);
        }
    }

    /// Starts the pictures of screen `index` (from 0), at its own size.
    pub fn video(&self, index: usize, picture: Picture) -> Result<Video> {
        let monitor = *self.monitors.get(index).with_context(|| format!("there is no screen {}", index + 1))?;
        crate::windows::start(monitor, picture, Arc::downgrade(&self.open))
    }
}

fn monitors() -> Result<Vec<(isize, Screen)>> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> BOOL {
        // SAFETY: Windows hands back the list below, during the call it was given to.
        unsafe { &mut *(found.0 as *mut Vec<HMONITOR>) }.push(monitor);
        true.into()
    }
    let mut found: Vec<HMONITOR> = Vec::new();
    unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut found as isize)) }.ok().context("Windows lists no screens")?;
    Ok(found.into_iter().filter_map(|monitor| Some((monitor.0 as isize, describe(monitor)?))).collect())
}

fn describe(monitor: HMONITOR) -> Option<Screen> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) }.as_bool().then(|| {
        let RECT { left, top, right, bottom } = info.monitorInfo.rcMonitor;
        let device = String::from_utf16_lossy(&info.szDevice);
        Screen {
            name: Some(device.trim_end_matches('\0').trim_start_matches(r"\\.\").to_owned()),
            position: Some((left, top)),
            size: Some((right - left, bottom - top)),
        }
    })
}
