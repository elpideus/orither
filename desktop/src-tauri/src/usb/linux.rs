//! USB on Linux: the kernel's own list of devices, and its word on each one that comes or goes.

use std::{
    io,
    mem::{size_of, zeroed},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::PathBuf,
    thread,
    time::Duration,
};

use super::{
    Device,
    tree::{read, test_tree},
};

/// Where the kernel lists USB devices: a folder for each, and one for each thing it offers.
const TREE: &str = "/sys/bus/usb/devices";
/// How often a stand-in's folder is looked at: only the kernel says when its own changes.
const TEST_LOOK: Duration = Duration::from_millis(200);

pub(super) fn devices() -> Vec<Device> {
    read(&test_tree().map_or_else(|| TREE.into(), PathBuf::from))
}

/// The kernel's messages about devices, which any program may listen to.
pub(super) enum Changes {
    Kernel(OwnedFd),
    Test,
}

impl Changes {
    pub(super) fn listen() -> io::Result<Self> {
        if test_tree().is_some() {
            return Ok(Self::Test);
        }
        // SAFETY: opens a socket and binds it to the kernel's own messages, group 1, with an address
        // of the size given. The descriptor is owned from the moment it exists.
        unsafe {
            let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, libc::NETLINK_KOBJECT_UEVENT);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let socket = OwnedFd::from_raw_fd(fd);
            let mut address: libc::sockaddr_nl = zeroed();
            address.nl_family = libc::AF_NETLINK as libc::sa_family_t;
            address.nl_groups = 1;
            let size = size_of::<libc::sockaddr_nl>() as libc::socklen_t;
            if libc::bind(fd, (&raw const address).cast(), size) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self::Kernel(socket))
        }
    }

    /// Waits for something on USB to change, and then until nothing has for `settles`.
    pub(super) fn wait(&mut self, settles: Duration) {
        let Self::Kernel(socket) = self else { return thread::sleep(TEST_LOOK) };
        let mut changed = false;
        loop {
            let mut ready = libc::pollfd { fd: socket.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            let within = if changed { settles.as_millis() as libc::c_int } else { -1 };
            // SAFETY: waits on the one descriptor this owns.
            match unsafe { libc::poll(&raw mut ready, 1, within) } {
                0 => return,
                1.. => {}
                _ if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted => continue,
                // Not to be listened to any more: looked at again in a while.
                _ => return thread::sleep(super::LOOK_EVERY),
            }
            let mut message = [0u8; 8192];
            // SAFETY: reads no more than the buffer holds.
            let read = unsafe { libc::recv(socket.as_raw_fd(), message.as_mut_ptr().cast(), message.len(), 0) };
            match usize::try_from(read) {
                Ok(read) => changed |= about_usb(&message[..read]),
                // More came at once than the kernel keeps: something of it may have been a phone.
                Err(_) if io::Error::last_os_error().raw_os_error() == Some(libc::ENOBUFS) => changed = true,
                Err(_) => return thread::sleep(super::LOOK_EVERY),
            }
        }
    }
}

/// Whether one of the kernel's messages, a list of `NAME=value` parted by zeros, is about USB.
fn about_usb(message: &[u8]) -> bool {
    message.split(|byte| *byte == 0).any(|part| part == b"SUBSYSTEM=usb")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::usb::{Brand, DEBUGGING};

    #[test]
    fn reads_a_phone_from_the_kernels_list() {
        let tree = std::env::temp_dir().join(format!("orither-usb-test-{}", std::process::id()));
        let write = |folder: &str, files: &[(&str, &str)]| {
            fs::create_dir_all(tree.join(folder)).unwrap();
            for (file, text) in files {
                fs::write(tree.join(folder).join(file), format!("{text}\n")).unwrap();
            }
        };
        write("usb1", &[("idVendor", "1d6b"), ("product", "xHCI Host Controller")]);
        write("1-9", &[("idVendor", "2717"), ("manufacturer", "Xiaomi"), ("product", "POCO F7"), ("serial", "8f1c2d3e")]);
        write("1-9:1.0", &[("bInterfaceClass", "ff"), ("bInterfaceSubClass", "ff"), ("bInterfaceProtocol", "00"), ("interface", "MTP")]);
        write("1-9:1.1", &[("bInterfaceClass", "ff"), ("bInterfaceSubClass", "42"), ("bInterfaceProtocol", "01")]);
        // A hub's port, which must not lend its phone's parts to port 1-9's.
        write("1-9.2", &[("idVendor", "046d"), ("product", "Mouse")]);
        write("1-9.2:1.0", &[("bInterfaceClass", "03")]);
        let mut found = read(&tree);
        fs::remove_dir_all(&tree).unwrap();
        assert_eq!(found.len(), 3);
        found.retain(|device| device.port == "1-9");
        assert_eq!(found[0].interfaces.len(), 2);
        assert!(found[0].interfaces.iter().any(|interface| interface.kind == DEBUGGING));
        let phone = found.remove(0).phone().unwrap();
        assert_eq!((phone.port.as_str(), phone.serial.as_deref(), phone.brand), ("1-9", Some("8f1c2d3e"), Brand::Xiaomi));
    }

    #[test]
    fn only_messages_about_usb_count() {
        assert!(about_usb(b"add@/devices/pci0000:00/usb1/1-9\0ACTION=add\0SUBSYSTEM=usb\0DEVTYPE=usb_device\0"));
        assert!(!about_usb(b"change@/devices/virtual/thermal\0ACTION=change\0SUBSYSTEM=thermal\0"));
        assert!(!about_usb(b""));
    }
}
