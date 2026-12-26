//! Copies that ask not to be recorded, as password managers' do. Orither neither sends them to
//! the phone nor keeps them in its history, and gives what the phone marks as sensitive that mark.

/// Whether what is on the clipboard asks for that. The formats say so by being there, or by
/// holding zero.
#[cfg(windows)]
pub fn marked() -> bool {
    use std::num::NonZeroU32;

    const THERE: [&str; 2] = ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"];
    const ZERO: [&str; 2] = ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"];
    let present = |name: &&str| {
        let format = clipboard_win::raw::register_format(name).map(NonZeroU32::get)?;
        clipboard_win::raw::is_format_avail(format).then_some(format)
    };
    let holds_something = |format| {
        let _open = clipboard_win::Clipboard::new_attempts(10).ok()?;
        let mut value = Vec::new();
        clipboard_win::raw::get_vec(format, &mut value).ok()?;
        Some(value.iter().any(|byte| *byte != 0))
    };
    // One that cannot be read counts as a no.
    THERE.iter().any(|name| present(name).is_some()) || ZERO.iter().filter_map(present).any(|format| holds_something(format) != Some(true))
}

/// The mark KDE's password managers give their copies, which KeePassXC and others set.
#[cfg(target_os = "linux")]
const HINT: &str = "x-kde-passwordManagerHint";

/// Has the copy that is about to be made ask for that.
#[cfg(windows)]
pub fn mark(copy: arboard::Set<'_>) -> arboard::Set<'_> {
    use arboard::SetExtWindows;

    copy.exclude_from_monitoring().exclude_from_history()
}

#[cfg(target_os = "linux")]
pub fn mark(copy: arboard::Set<'_>) -> arboard::Set<'_> {
    use arboard::SetExtLinux;

    copy.exclude_from_history()
}

#[cfg(target_os = "linux")]
pub fn marked() -> bool {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        use wl_clipboard_rs::paste::{ClipboardType, Error, Seat, get_mime_types};
        match get_mime_types(ClipboardType::Regular, Seat::Unspecified) {
            Ok(types) => return types.contains(HINT),
            Err(Error::NoSeats | Error::ClipboardEmpty | Error::NoMimeType) => return false,
            // A compositor that cannot be asked, as GNOME's: XWayland has a copy of the clipboard.
            Err(_) => {}
        }
    }
    x11::offers(HINT).unwrap_or_else(|err| {
        tracing::debug!("asking what is on the clipboard: {err:#}");
        false
    })
}

#[cfg(target_os = "linux")]
mod x11 {
    use std::time::{Duration, Instant};

    use anyhow::Result;
    use x11rb::{
        connection::Connection,
        protocol::{
            Event,
            xproto::{AtomEnum, ConnectionExt, CreateWindowAux, WindowClass},
        },
    };

    /// How long the program that holds the clipboard may take to say what it offers.
    const ANSWERS_WITHIN: Duration = Duration::from_millis(500);

    /// Whether the clipboard's owner offers `format`.
    pub fn offers(format: &str) -> Result<bool> {
        let (connection, screen) = x11rb::connect(None)?;
        let window = connection.generate_id()?;
        let root = connection.setup().roots[screen].root;
        connection.create_window(0, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new())?;
        let atom = |name: &str| -> Result<u32> { Ok(connection.intern_atom(false, name.as_bytes())?.reply()?.atom) };
        let (clipboard, targets, property, wanted) = (atom("CLIPBOARD")?, atom("TARGETS")?, atom("ORITHER_TARGETS")?, atom(format)?);
        connection.convert_selection(window, clipboard, targets, property, x11rb::CURRENT_TIME)?;
        connection.flush()?;

        let until = Instant::now() + ANSWERS_WITHIN;
        while Instant::now() < until {
            match connection.poll_for_event()? {
                // A clipboard nothing holds answers with no property.
                Some(Event::SelectionNotify(told)) if told.property == x11rb::NONE => return Ok(false),
                Some(Event::SelectionNotify(_)) => {
                    let offered = connection.get_property(true, window, property, AtomEnum::ANY, 0, 1024)?.reply()?;
                    return Ok(offered.value32().is_some_and(|mut atoms| atoms.any(|atom| atom == wanted)));
                }
                Some(_) => {}
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Takes the clipboard, so it only runs where asked to: in a display of its own, such as
    /// `Xvfb :106` with `DISPLAY=:106` and no `WAYLAND_DISPLAY`, or a nested compositor.
    #[test]
    #[ignore = "takes the clipboard"]
    fn a_password_managers_copy_is_told_apart() {
        let mut clipboard = arboard::Clipboard::new().unwrap();
        mark(clipboard.set()).text("hunter2").unwrap();
        assert!(marked(), "a marked copy");
        mark(clipboard.set()).file_list(&[std::env::current_exe().unwrap()]).unwrap();
        assert!(marked(), "a marked file");
        clipboard.set_text("nothing secret").unwrap();
        assert!(!marked(), "a plain copy");
    }
}
