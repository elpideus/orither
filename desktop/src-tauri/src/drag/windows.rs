//! The shell carries it out, with the same data and the same picture that Explorer gives for a file.

use std::{
    cell::RefCell,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};

use anyhow::{Result, ensure};
use tauri::{Runtime, WebviewWindow};
use tokio::sync::oneshot::Sender;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        System::{
            Com::IDataObject,
            Ole::{DROPEFFECT_COPY, DROPEFFECT_NONE, IDropSource},
        },
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON},
            Shell::{BHID_DataObject, Common::ITEMIDLIST, ILCreateFromPathW, ILFree, SHCreateShellItemArrayFromIDLists, SHDoDragDrop},
            WindowsAndMessaging::{GetCursorPos, KillTimer, PostMessageW, SetCursorPos, SetTimer, WM_KEYDOWN},
        },
    },
    core::HSTRING,
};

thread_local! {
    /// The drag that is about to begin.
    static NEXT: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}

/// Begins it a moment later. This is called from the event loop's handler, and while that runs, the loop
/// keeps everything back: for as long as the drag went on, the page would hear nothing, neither what
/// the pointer is over nor that somebody calls. A timer's call comes from outside the handler.
pub fn begin<R: Runtime>(window: &WebviewWindow<R>, files: Vec<PathBuf>, done: Sender<Result<bool>>) {
    let window = window.clone();
    NEXT.set(Some(Box::new(move || {
        let _ = done.send(drag(&window, &files));
    })));
    // SAFETY: This is the window's thread, whose messages call `now`.
    if unsafe { SetTimer(None, 0, 0, Some(now)) } == 0 {
        go();
    }
}

fn go() {
    if let Some(drag) = NEXT.take() {
        drag();
    }
}

unsafe extern "system" fn now(_: HWND, _: u32, timer: usize, _: u32) {
    // SAFETY: It is the timer that called. The drag handles messages, and would be called again.
    let _ = unsafe { KillTimer(None, timer) };
    go();
}

/// So often, and so far apart, the pointer is moved to where it is once a drag begins.
const STIRS: usize = 20;
const APART: Duration = Duration::from_millis(50);

/// Windows begins with the pointer's next move. Whoever holds it still, waiting for a file to come from the
/// phone, would see nothing happen, and nothing would take the file. So it moves to where it is, more than
/// once, as nothing tells when Windows listens. Another thread does it: until then Windows calls no timer.
/// It ends early once what this gives is dropped.
fn stir() -> mpsc::Sender<()> {
    let (over, ends) = mpsc::channel();
    thread::spawn(move || {
        for _ in 0..STIRS {
            if ends.recv_timeout(APART) != Err(RecvTimeoutError::Timeout) {
                return;
            }
            let mut at = POINT::default();
            // SAFETY: `at` is filled before it is read.
            let _ = unsafe { GetCursorPos(&mut at).and_then(|()| SetCursorPos(at.x, at.y)) };
        }
    });
    over
}

/// Whether something is dragged now.
static DRAGS: AtomicBool = AtomicBool::new(false);

/// Hands Escape on to the drag, which hears only the keys of the window's own thread.
pub fn stop<R: Runtime>(window: &WebviewWindow<R>) {
    if DRAGS.load(Ordering::Relaxed)
        && let Ok(window) = window.hwnd()
    {
        // SAFETY: A message to our own window, without a pointer in it.
        let _ = unsafe { PostMessageW(Some(window), WM_KEYDOWN, WPARAM(VK_ESCAPE.0.into()), LPARAM(0)) };
    }
}

/// What the shell knows a file by.
struct Known(*mut ITEMIDLIST);

impl Drop for Known {
    fn drop(&mut self) {
        // SAFETY: It was made by `ILCreateFromPathW`, and nothing else frees it.
        unsafe { ILFree(Some(self.0)) }
    }
}

/// It returns when the drag is over. Windows goes on handling the window's messages meanwhile.
fn drag<R: Runtime>(window: &WebviewWindow<R>, files: &[PathBuf]) -> Result<bool> {
    // SAFETY: This is the window's thread, where Tauri has started OLE. The lists live until the end.
    unsafe {
        ensure!(GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0, "the button is not held any more");
        let known: Vec<_> = files.iter().map(|file| Known(ILCreateFromPathW(&HSTRING::from(file.as_path())))).collect();
        ensure!(known.iter().all(|known| !known.0.is_null()), "Windows does not find the files");
        let lists: Vec<_> = known.iter().map(|known| known.0.cast_const()).collect();
        let data: IDataObject = SHCreateShellItemArrayFromIDLists(&lists)?.BindToHandler(None, &BHID_DataObject)?;
        let _stirred = stir();
        // Without a source of ours the shell has its own, which draws the picture under the pointer.
        let window = window.hwnd()?;
        DRAGS.store(true, Ordering::Relaxed);
        let done = SHDoDragDrop(Some(window), &data, None::<&IDropSource>, DROPEFFECT_COPY);
        DRAGS.store(false, Ordering::Relaxed);
        Ok(done? != DROPEFFECT_NONE)
    }
}
