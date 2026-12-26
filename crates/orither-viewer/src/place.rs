//! Where a window opens: whole inside the part of its screen that windows may use, however small
//! the screen or large its scale. The desktop picks the place, which here only moves as far as it
//! has to.

/// A part of the desktop, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    /// What is left for a window's inside, whose title bar and borders take `frame`.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn inside(self, frame: (u32, u32)) -> (u32, u32) {
        (self.width.saturating_sub(frame.0).max(1), self.height.saturating_sub(frame.1).max(1))
    }

    /// The corner for a window this large, frame included, that opened at `at`.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn hold(self, at: (i32, i32), (width, height): (u32, u32)) -> (i32, i32) {
        // The upper left corner stays in even if the window is too large, so that it can be moved.
        let along = |at: i32, start: i32, room: u32, size: u32| at.min(start + room.saturating_sub(size) as i32).max(start);
        (along(at.0, self.x, self.width, width), along(at.1, self.y, self.height, height))
    }
}

/// The largest size of this shape within `room`, no larger than wanted.
pub fn shaped((width, height): (f64, f64), room: (u32, u32)) -> (u32, u32) {
    let scale = (f64::from(room.0) / width).min(f64::from(room.1) / height).min(1.0);
    ((width * scale) as u32, (height * scale) as u32)
}

/// The wanted size, with each side cut to `room`.
pub fn cut((width, height): (f64, f64), room: (u32, u32)) -> (u32, u32) {
    ((width as u32).min(room.0), (height as u32).min(room.1))
}

/// The part of `screen` that the taskbar and the like leave to windows.
#[cfg(windows)]
pub fn work_area(screen: &winit::monitor::MonitorHandle) -> Option<Area> {
    use winit::platform::windows::MonitorHandleExtWindows;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};

    // SAFETY: a structure of plain numbers, which GetMonitorInfoW fills.
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..unsafe { std::mem::zeroed() } };
    let known = unsafe { GetMonitorInfoW(screen.hmonitor() as HMONITOR, &mut info) } != 0;
    let work = info.rcWork;
    let side = |from: i32, to: i32| u32::try_from(to - from).unwrap_or(0);
    known.then(|| Area { x: work.left, y: work.top, width: side(work.left, work.right), height: side(work.top, work.bottom) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window's frame on Windows 11 at this scale: borders, and a title bar.
    fn frame(scale: f64) -> (u32, u32) {
        ((16.0 * scale) as u32, (39.0 * scale) as u32)
    }

    /// Screens with a taskbar of 48 pixels, at the scales people use them at.
    fn screens() -> Vec<(Area, f64)> {
        let screen = |x, y, width, height, scale: f64| {
            let taskbar = (48.0 * scale) as u32;
            (Area { x, y, width, height: height - taskbar }, scale)
        };
        vec![
            screen(0, 0, 1920, 1080, 1.0),
            screen(0, 0, 1366, 768, 1.0),
            screen(0, 0, 1366, 768, 1.25),
            screen(0, 0, 1920, 1080, 1.5),
            screen(0, 0, 3840, 2160, 2.5),
            // Beside the main screen, on its left, above it, and one that stands.
            screen(1920, 0, 1920, 1080, 1.0),
            screen(-2560, 120, 2560, 1440, 1.25),
            screen(0, -1080, 1920, 1080, 1.0),
            screen(1920, -400, 1080, 1920, 1.0),
        ]
    }

    fn holds(area: Area, (x, y): (i32, i32), (width, height): (u32, u32)) -> bool {
        x >= area.x && y >= area.y && x + width as i32 <= area.x + area.width as i32 && y + height as i32 <= area.y + area.height as i32
    }

    #[test]
    fn a_phone_and_an_app_open_whole_on_every_screen() {
        for (area, scale) in screens() {
            let frame = frame(scale);
            let room = area.inside(frame);
            let share = f64::from(area.height) * 0.9;
            let phone = shaped((share * 1080.0 / 2400.0, share), room);
            let tablet = shaped((share * 2560.0 / 1600.0, share), room);
            let app = cut((1100.0 * scale, 720.0 * scale), room);
            for inner in [phone, tablet, app] {
                let outer = (inner.0 + frame.0, inner.1 + frame.1);
                // The cascade goes on to the lower right with each window.
                for step in 0..12 {
                    let opened = (area.x + step * 78, area.y + step * 78);
                    let at = area.hold(opened, outer);
                    assert!(holds(area, at, outer), "{inner:?} from {opened:?} to {at:?} in {area:?}");
                    assert!(at == opened || !holds(area, opened, outer), "moved without need");
                }
            }
        }
    }

    #[test]
    fn a_window_keeps_its_shape_and_its_size_where_there_is_room() {
        assert_eq!(shaped((413.0, 918.0), (1904, 993)), (413, 918));
        assert_eq!(shaped((400.0, 800.0), (1000, 400)), (200, 400));
        assert_eq!(cut((1100.0, 720.0), (1904, 993)), (1100, 720));
        assert_eq!(cut((1100.0, 720.0), (1350, 681)), (1100, 681));
    }

    #[test]
    fn one_too_large_for_the_screen_keeps_its_title_bar_in_reach() {
        let area = Area { x: 100, y: 50, width: 600, height: 400 };
        assert_eq!(area.hold((300, 300), (800, 500)), (100, 50));
        assert_eq!(area.inside((700, 500)), (1, 1));
    }
}
