//! A drag that leaves the window, for the desktop, a file manager or a chat. The page follows the
//! pointer until the files are on this computer (`features/drag.rs`), and then the system takes over
//! what the person is in the middle of.

use std::path::PathBuf;

use anyhow::{Context, Result};
use tauri::{Runtime, WebviewWindow};
use tokio::sync::oneshot;

#[cfg_attr(target_os = "linux", path = "drag/linux.rs")]
#[cfg_attr(windows, path = "drag/windows.rs")]
mod system;

/// Goes on with the drag, now with these files. It is over when the button is let go or Escape is
/// pressed, and says whether something took them.
pub async fn out<R: Runtime>(window: &WebviewWindow<R>, files: Vec<PathBuf>) -> Result<bool> {
    let (done, over) = oneshot::channel();
    let from = window.clone();
    window.run_on_main_thread(move || system::begin(&from, files, done))?;
    over.await.context("the drag did not begin")?
}

/// Ends the drag, if there is one, when the page hears Escape. On Windows WebView2 has the keyboard, and the
/// drag does not hear it. On Linux the system does.
pub fn stop<R: Runtime>(window: &WebviewWindow<R>) {
    #[cfg(windows)]
    system::stop(window);
    #[cfg(not(windows))]
    let _ = window;
}
