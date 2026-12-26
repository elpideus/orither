//! GTK carries it out, on X11 and Wayland alike.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

use anyhow::{Context, Result, ensure};
use gtk::{
    TargetList,
    gdk::{self, DragAction, EventType, ModifierType},
    gdk_pixbuf::Pixbuf,
    gio::File,
    glib::{
        Propagation, SignalHandlerId,
        translate::{ToGlibPtr as _, ToGlibPtrMut as _},
    },
    prelude::*,
};
use tauri::{Runtime, WebviewWindow};
use tokio::sync::oneshot::Sender;
use webkit2gtk::WebView;

/// GTK's number for the left button.
const LEFT: u32 = 1;
/// How large the picture under the pointer is, and how large a file one is made of.
const PICTURE: i32 = 96;
const LARGEST: u64 = 30 << 20;

pub fn begin<R: Runtime>(window: &WebviewWindow<R>, files: Vec<PathBuf>, done: Sender<Result<bool>>) {
    let done = Rc::new(Cell::new(Some(done)));
    let over = {
        let (done, window) = (done.clone(), window.clone());
        move |taken| {
            let _ = window.with_webview(|webview| let_go(&webview.inner()));
            if let Some(done) = done.take() {
                let _ = done.send(Ok(taken));
            }
        }
    };
    let began = window.gtk_window().map_err(anyhow::Error::from).and_then(|window| drag(&window, &files, over));
    if let Err(err) = began
        && let Some(done) = done.take()
    {
        let _ = done.send(Err(err));
    }
}

/// `over` hears whether something took them.
fn drag(window: &gtk::ApplicationWindow, files: &[PathBuf], over: impl Fn(bool) + 'static) -> Result<()> {
    let surface = window.window().context("the window is not shown")?;
    let pointer = window.display().default_seat().and_then(|seat| seat.pointer()).context("there is no pointer")?;
    // GTK would begin all the same, and have the files hang on the pointer until the next click.
    ensure!(surface.device_position(&pointer).3.contains(ModifierType::BUTTON1_MASK), "the button is not held any more");

    let targets = TargetList::new(&[]);
    targets.add_uri_targets(0);
    let context = window
        .drag_begin_with_coordinates(&targets, DragAction::COPY, LEFT as i32, None, -1, -1)
        .context("the desktop did not take the files")?;
    if let Some(picture) = files.first().and_then(|file| picture_of(file)) {
        context.drag_set_icon_pixbuf(&picture, 8, 8);
    }

    // The page has a drag of its own to answer for, so this one is the window's.
    let handlers = Rc::<RefCell<Vec<SignalHandlerId>>>::default();
    let taken = Rc::new(Cell::new(true));
    let addresses: Vec<_> = files.iter().map(|file| File::for_path(file).uri()).collect();
    let given = window.connect_drag_data_get(move |_, _, data, _, _| {
        data.set_uris(&addresses.iter().map(|address| address.as_str()).collect::<Vec<_>>());
    });
    let nowhere = window.connect_drag_failed({
        let taken = taken.clone();
        move |_, _, _| {
            taken.set(false);
            // GTK would have the picture fly to where this drag began for it, which is anywhere.
            Propagation::Stop
        }
    });
    let ended = window.connect_drag_end({
        let handlers = handlers.clone();
        move |window, _| {
            handlers.take().into_iter().for_each(|handler| window.disconnect(handler));
            over(taken.get());
        }
    });
    handlers.borrow_mut().extend([given, nowhere, ended]);
    Ok(())
}

fn picture_of(file: &Path) -> Option<Pixbuf> {
    let small_enough = file.metadata().is_ok_and(|file| file.len() <= LARGEST);
    small_enough.then(|| Pixbuf::from_file_at_scale(file, PICTURE, PICTURE, true).ok()).flatten()
}

/// Tells the page that the button went up, which only the desktop has seen. WebKit would take the next
/// press for a part of this one.
fn let_go(webview: &WebView) {
    let Some(surface) = webview.window() else { return };
    let mut event = gdk::Event::new(EventType::ButtonRelease);
    event.set_device(webview.display().default_seat().and_then(|seat| seat.pointer()).as_ref());
    // SAFETY: An event of this type is a `GdkEventButton`. It lets go of the window when it is freed.
    unsafe {
        let raw: *mut gdk::ffi::GdkEvent = event.to_glib_none_mut().0;
        let button = &mut *raw.cast::<gdk::ffi::GdkEventButton>();
        button.window = surface.to_glib_full();
        button.send_event = 1;
        (button.x, button.y) = (-1.0, -1.0);
        button.button = LEFT;
        button.state = ModifierType::BUTTON1_MASK.bits();
    }
    webview.event(&event);
}
