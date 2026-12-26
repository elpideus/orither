//! Readies GStreamer, which WebKit plays sound and video with, before anything
//! starts it.

use std::{
    env,
    ffi::{OsStr, c_int, c_void},
    fs, io,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr::null_mut,
    thread,
    time::Duration,
};

use gtk::glib;

/// Runs this program only to have GStreamer look through its plugins, see [`ready`].
pub const LOOK: &str = "--look-through-plugins";
/// Where an AppImage keeps GStreamer's plugins.
const PLUGINS: &str = "usr/lib/gstreamer-1.0";
/// The app's own folders go by this, as in tauri.conf.json.
const IDENTIFIER: &str = "dev.orither.desktop";
/// Starting Orither comes first.
const LOOK_AFTER: Duration = Duration::from_secs(3);

/// Runs first, while no other thread can read the environment.
pub fn prepare() {
    // WebKit's GL video sink can leave a video black or green, as it does
    // with NVIDIA's graphics, while the sound plays on. Without it, WebKit
    // draws the frames itself, which works with any graphics.
    if env::var_os("WEBKIT_GST_DISABLE_GL_SINK").is_none() {
        set("WEBKIT_GST_DISABLE_GL_SINK", "1");
    }
    if let Some(bundle) = env::var_os("APPDIR") {
        bundled(&Path::new(&bundle).join(PLUGINS));
    }
}

/// Puts right what the AppImage's launcher gets wrong. It sends GStreamer to
/// the user's QT_PLUGIN_PATH for plugins, and GStreamer loads whatever it
/// finds there: Qt plugins too, which can take a page down with them. The
/// bundle's plugins get a registry apart from the system's, or each would
/// have GStreamer look through every plugin again after the other ran. It
/// would too if their path changed, and an AppImage is mounted somewhere else
/// at every start, so they go by a link that keeps its place.
fn bundled(plugins: &Path) {
    for name in ["GST_PLUGIN_SYSTEM_PATH", "GST_PLUGIN_PATH", "GST_PLUGIN_PATH_1_0", "GST_PLUGIN_SYSTEM_PATH_1_0"] {
        // SAFETY: as for `set`.
        unsafe { env::remove_var(name) };
    }
    if plugins.is_dir() {
        let link = link();
        // One that leads somewhere is the running Orither's, and this may be a second one that ends at once.
        let leads = link.is_dir() || lead(&link, plugins).is_ok();
        set("GST_PLUGIN_SYSTEM_PATH_1_0", if leads { &link } else { plugins });
    }
    set("GST_REGISTRY_1_0", folder().join("gstreamer-registry.bin"));
}

/// Has GStreamer look through its plugins once Orither has started, in a process of its own.
/// The first page to play a sound would do it otherwise, and stand still for seconds. For the
/// one Orither that runs.
pub fn ready() {
    if let Some(plugins) = env::var_os("APPDIR").map(|bundle| Path::new(&bundle).join(PLUGINS)).filter(|plugins| plugins.is_dir())
        && let Err(err) = lead(&link(), &plugins)
    {
        tracing::warn!("GStreamer's plugins keep no path of their own: {err}");
    }
    thread::spawn(|| {
        thread::sleep(LOOK_AFTER);
        let looked = env::current_exe()
            .and_then(|program| Command::new(program).arg(LOOK).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status());
        match looked {
            Ok(status) if status.success() => tracing::debug!("GStreamer knows its plugins"),
            Ok(status) => tracing::warn!("GStreamer looking through its plugins: {status}"),
            Err(err) => tracing::warn!("GStreamer looking through its plugins: {err}"),
        }
    });
}

/// What the process started by [`ready`] does. GStreamer keeps what it finds in its registry.
pub fn look() -> i32 {
    // SAFETY: this process has one thread, and gst_init_check takes no arguments where these are null.
    unsafe {
        libc::nice(10);
        init().map_or(1, |init| i32::from(init(null_mut(), null_mut(), null_mut()) == 0))
    }
}

type Init = unsafe extern "C" fn(*mut c_int, *mut c_void, *mut c_void) -> c_int;

/// GStreamer's own start, from the library WebKit plays with.
fn init() -> Option<Init> {
    // SAFETY: the library is the one WebKit loads too, and has the function under this type since 1.0.
    unsafe {
        let library = libc::dlopen(c"libgstreamer-1.0.so.0".as_ptr(), libc::RTLD_NOW);
        let init = (!library.is_null()).then(|| libc::dlsym(library, c"gst_init_check".as_ptr()))?;
        (!init.is_null()).then(|| std::mem::transmute::<*mut c_void, Init>(init))
    }
}

fn folder() -> PathBuf {
    glib::user_cache_dir().join(IDENTIFIER)
}

fn link() -> PathBuf {
    folder().join("gstreamer-plugins")
}

/// Makes the link lead to the plugins, in one step, whatever was there.
fn lead(link: &Path, plugins: &Path) -> io::Result<()> {
    let new = link.with_extension("new");
    fs::create_dir_all(link.parent().unwrap_or(link))?;
    let _ = fs::remove_file(&new);
    symlink(plugins, &new)?;
    fs::rename(&new, link)
}

fn set(name: &str, value: impl AsRef<OsStr>) {
    // SAFETY: only `prepare` calls this, before there are other threads.
    unsafe { env::set_var(name, value) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plugins_keep_their_path_wherever_the_bundle_is() {
        let folder = env::temp_dir().join(format!("orither-gst-link-{}", std::process::id()));
        let link = folder.join("cache/plugins");
        for mount in ["first", "second"] {
            let plugins = folder.join(mount);
            fs::create_dir_all(&plugins).unwrap();
            fs::write(plugins.join("libgstogg.so"), mount).unwrap();
            lead(&link, &plugins).unwrap();
            assert_eq!(fs::read_to_string(link.join("libgstogg.so")).unwrap(), mount);
        }
        // After the bundle is gone it leads nowhere, which the next start sees.
        fs::remove_dir_all(folder.join("second")).unwrap();
        assert!(!link.is_dir());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn webkits_gstreamer_is_found() {
        assert!(init().is_some());
    }
}
