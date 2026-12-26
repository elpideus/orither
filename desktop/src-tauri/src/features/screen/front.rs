//! Brings the window of another of Orither's processes in front of the others. Windows lets the
//! program do so that the person just clicked in, or whose toast they clicked; from any other it
//! makes the window's button on the taskbar flash instead.

use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{
            EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
            SW_RESTORE, SetForegroundWindow, ShowWindow, WS_EX_TOOLWINDOW,
        },
    },
    core::BOOL,
};

struct Looked {
    process: u32,
    window: HWND,
}

/// Looks at one of the desktop's windows, and ends at the process's own. winit has a second one, which
/// counts as visible though nobody sees it, and is in front of the real one once that is minimised.
unsafe extern "system" fn look(window: HWND, looked: LPARAM) -> BOOL {
    // SAFETY: `raise` passes a `Looked` that outlives the enumeration, and the rest only reads.
    unsafe {
        let looked = &mut *(looked as *mut Looked);
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        let hidden = IsWindowVisible(window) == 0 || GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0;
        if process != looked.process || hidden || !GetWindow(window, GW_OWNER).is_null() {
            return 1;
        }
        looked.window = window;
        0
    }
}

pub fn raise(process: u32) {
    let mut looked = Looked { process, window: std::ptr::null_mut() };
    // SAFETY: `look` gets the pointer it expects, and a window that closed meanwhile only fails.
    unsafe {
        EnumWindows(Some(look), &raw mut looked as LPARAM);
        if looked.window.is_null() {
            return;
        }
        if IsIconic(looked.window) != 0 {
            ShowWindow(looked.window, SW_RESTORE);
        }
        SetForegroundWindow(looked.window);
    }
}
