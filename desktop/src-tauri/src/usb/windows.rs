//! USB on Windows: its list of device nodes, and its word on each one that comes, starts or goes.
//! Reading it needs no administrator, and opens no device.

use std::{
    ffi::c_void,
    io,
    sync::mpsc::{Receiver, Sender, channel},
    time::Duration,
};

use windows::{
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_PropertyW, CM_Get_Device_ID_List_SizeW,
                CM_Get_Device_ID_ListW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CM_NOTIFY_ACTION, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
                CM_NOTIFY_FILTER_FLAG_ALL_DEVICE_INSTANCES, CM_NOTIFY_FILTER_TYPE_DEVICEINSTANCE, CM_Register_Notification, CR_SUCCESS, HCMNOTIFICATION,
            },
            Properties::{
                DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_CompatibleIds, DEVPKEY_Device_Parent, DEVPKEY_Device_ProblemCode, DEVPROPTYPE,
            },
        },
        Foundation::{DEVPROPKEY, ERROR_SUCCESS},
    },
    core::{HSTRING, w},
};

use super::{Device, nodes::{self, Node}};

pub(super) fn devices() -> Vec<Device> {
    #[cfg(feature = "test-usb")]
    if let Some(tree) = super::tree::test_tree() {
        return super::tree::read(std::path::Path::new(&tree));
    }
    let nodes: Vec<Node> = ids().into_iter().filter_map(node).collect();
    nodes::devices(&nodes)
}

/// The ids of everything on USB now.
fn ids() -> Vec<String> {
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut size = 0;
    // SAFETY: the calls write into `size` and into a buffer of the size they are told.
    unsafe {
        if CM_Get_Device_ID_List_SizeW(&raw mut size, w!("USB"), flags) != CR_SUCCESS {
            return Vec::new();
        }
        // Something may be plugged in between the two calls.
        let mut list = vec![0u16; size as usize + 1024];
        if CM_Get_Device_ID_ListW(w!("USB"), &mut list, flags) != CR_SUCCESS {
            return Vec::new();
        }
        texts(&list)
    }
}

/// A list of texts, each ended by a zero.
fn texts(list: &[u16]) -> Vec<String> {
    list.split(|unit| *unit == 0).filter(|text| !text.is_empty()).map(String::from_utf16_lossy).collect()
}

fn node(id: String) -> Option<Node> {
    let mut found = 0;
    // SAFETY: writes the node's handle, which is a plain number, into `found`.
    if unsafe { CM_Locate_DevNodeW(&raw mut found, &HSTRING::from(&id), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
        return None;
    }
    let all = |key| texts(&property(found, key));
    let one = |key| all(key).into_iter().next().unwrap_or_default();
    // A number of 32 bits, read here as two halves.
    let problem = property(found, &DEVPKEY_Device_ProblemCode);
    Some(Node {
        parent: one(&DEVPKEY_Device_Parent),
        name: one(&DEVPKEY_Device_BusReportedDeviceDesc),
        kinds: all(&DEVPKEY_Device_CompatibleIds),
        problem: problem.iter().rev().fold(0, |number, half| number << 16 | u32::from(*half)),
        id,
    })
}

/// What a node says under `key`, empty for nothing.
fn property(node: u32, key: &DEVPROPKEY) -> Vec<u16> {
    let (mut kind, mut size) = (DEVPROPTYPE::default(), 0);
    // SAFETY: the first call only says the size, the second writes no more than it into a buffer of it.
    unsafe {
        let _ = CM_Get_DevNode_PropertyW(node, key, &raw mut kind, None, &raw mut size, 0);
        let mut value = vec![0u16; size.div_ceil(2) as usize];
        if size == 0 || CM_Get_DevNode_PropertyW(node, key, &raw mut kind, Some(value.as_mut_ptr().cast()), &raw mut size, 0) != CR_SUCCESS {
            return Vec::new();
        }
        value
    }
}

/// Windows' word on every device node that changes.
pub(super) struct Changes(Receiver<()>);

impl Changes {
    pub(super) fn listen() -> io::Result<Self> {
        #[cfg(feature = "test-usb")]
        if super::tree::test_tree().is_some() {
            return Err(io::Error::other("a stand-in's folder is looked at every few seconds"));
        }
        let (tell, changes) = channel::<()>();
        // Kept for as long as the program runs, as the listening is.
        let tell: *mut Sender<()> = Box::into_raw(Box::new(tell));
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            Flags: CM_NOTIFY_FILTER_FLAG_ALL_DEVICE_INSTANCES,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINSTANCE,
            ..Default::default()
        };
        let mut listening = HCMNOTIFICATION::default();
        // SAFETY: `told` gets the sender above, which nothing frees while Windows may call it.
        let said = unsafe { CM_Register_Notification(&raw const filter, Some(tell.cast()), Some(told), &raw mut listening) };
        if said != CR_SUCCESS {
            // SAFETY: Windows did not take it, so nothing else uses it.
            drop(unsafe { Box::from_raw(tell) });
            return Err(io::Error::other(format!("CM_Register_Notification: {}", said.0)));
        }
        Ok(Self(changes))
    }

    /// Waits for something to change, and then until nothing has for `settles`.
    pub(super) fn wait(&mut self, settles: Duration) {
        if self.0.recv().is_ok() {
            while self.0.recv_timeout(settles).is_ok() {}
        }
    }
}

unsafe extern "system" fn told(_: HCMNOTIFICATION, tell: *const c_void, _: CM_NOTIFY_ACTION, _: *const CM_NOTIFY_EVENT_DATA, _: u32) -> u32 {
    // SAFETY: the sender `Changes::listen` gave away, on a thread of Windows' own.
    let _ = unsafe { &*tell.cast::<Sender<()>>() }.send(());
    ERROR_SUCCESS.0
}
