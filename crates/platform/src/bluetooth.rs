//! Paired Bluetooth devices that report their charge. Windows keeps it in
//! a device property that its Bluetooth stack fills from the Battery
//! Service (Bluetooth LE) or from a headset's hands-free messages: the
//! value Settings > Bluetooth shows. Read through the Configuration
//! Manager rather than WinRT, so no crate is added (2026-12-14). Devices
//! are found once, at start: one paired later shows after a restart.

use spectrack_core::battery::BatterySample;
use std::ptr::null_mut;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GETIDLIST_FILTER_ENUMERATOR, CM_Get_DevNode_PropertyW, CM_Get_Device_ID_List_SizeW,
    CM_Get_Device_ID_ListW, CM_LOCATE_DEVNODE_FLAGS, CM_LOCATE_DEVNODE_NORMAL,
    CM_LOCATE_DEVNODE_PHANTOM, CM_Locate_DevNodeW, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_ContainerId, DEVPKEY_NAME, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_GUID,
    DEVPROP_TYPE_STRING, DEVPROPTYPE,
};
use windows_sys::Win32::Foundation::DEVPROPKEY;
use windows_sys::core::GUID;

/// Bluetooth LE devices, and classic ones such as headsets.
const ENUMERATORS: [&str; 2] = ["BTHLE", "BTHENUM"];
/// Not in the SDK's headers; the key Windows' Bluetooth stack writes the
/// charge under, a byte in percent.
const BATTERY_LEVEL: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104e_a319_6ee2_4701_bd47_8ddb_f425_bbe5),
    pid: 2,
};

pub struct Batteries {
    /// Each device's instance ID, null-terminated, and its name.
    devices: Vec<(Vec<u16>, String)>,
}

struct Node {
    id: Vec<u16>,
    node: u32,
    /// What Windows groups a physical device's nodes by.
    container: Option<[u8; 16]>,
}

impl Batteries {
    /// Every paired device with a charge, once: a headset has a node per
    /// profile, and the charge may sit on a profile's node, such as
    /// "realme Buds Air6 Pro Hands-Free AG", while the device's own node
    /// has its plain name.
    pub fn find() -> Self {
        let nodes: Vec<Node> = ENUMERATORS
            .into_iter()
            .flat_map(device_ids)
            .filter_map(|id| {
                let node = locate(&id, CM_LOCATE_DEVNODE_PHANTOM)?;
                let container = container(node);
                Some(Node {
                    id,
                    node,
                    container,
                })
            })
            .collect();
        let mut devices = Vec::new();
        let mut found: Vec<Option<[u8; 16]>> = Vec::new();
        for charged in nodes.iter().filter(|n| level(n.node).is_some()) {
            if charged.container.is_some() && found.contains(&charged.container) {
                continue;
            }
            found.push(charged.container);
            let device = nodes
                .iter()
                .find(|n| n.container == charged.container && is_device(&n.id))
                .unwrap_or(charged);
            if let Some(name) = name(device.node) {
                devices.push((charged.id.clone(), name));
            }
        }
        Self { devices }
    }

    /// A device that is not connected has no charge.
    pub fn read(&self) -> Vec<BatterySample> {
        self.devices
            .iter()
            .map(|(id, name)| BatterySample {
                name: name.clone(),
                percent: locate(id, CM_LOCATE_DEVNODE_NORMAL).and_then(level),
            })
            .collect()
    }
}

/// The instance IDs of an enumerator's devices, present or not.
fn device_ids(enumerator: &str) -> Vec<Vec<u16>> {
    let filter: Vec<u16> = enumerator.encode_utf16().chain([0]).collect();
    let mut length = 0;
    // SAFETY: `filter` is null-terminated; `length` outlives the call.
    let status = unsafe {
        CM_Get_Device_ID_List_SizeW(&mut length, filter.as_ptr(), CM_GETIDLIST_FILTER_ENUMERATOR)
    };
    if status != CR_SUCCESS {
        return Vec::new();
    }
    let mut list = vec![0u16; length as usize];
    // SAFETY: `list` holds the `length` characters asked for.
    let status = unsafe {
        CM_Get_Device_ID_ListW(
            filter.as_ptr(),
            list.as_mut_ptr(),
            length,
            CM_GETIDLIST_FILTER_ENUMERATOR,
        )
    };
    if status != CR_SUCCESS {
        return Vec::new();
    }
    list.split(|&c| c == 0)
        .filter(|id| !id.is_empty())
        .map(|id| id.iter().copied().chain([0]).collect())
        .collect()
}

/// A phantom node is a paired device that is not connected now.
fn locate(id: &[u16], flags: CM_LOCATE_DEVNODE_FLAGS) -> Option<u32> {
    let mut node = 0;
    // SAFETY: `id` is null-terminated; `node` outlives the call.
    (unsafe { CM_Locate_DevNodeW(&mut node, id.as_ptr(), flags) } == CR_SUCCESS).then_some(node)
}

fn level(node: u32) -> Option<u8> {
    let (mut kind, mut percent, mut size): (DEVPROPTYPE, u8, u32) = (0, 0, 1);
    // SAFETY: the buffer is the one byte `size` says.
    let status = unsafe {
        CM_Get_DevNode_PropertyW(node, &BATTERY_LEVEL, &mut kind, &mut percent, &mut size, 0)
    };
    (status == CR_SUCCESS && kind == DEVPROP_TYPE_BYTE).then_some(percent)
}

fn name(node: u32) -> Option<String> {
    let (mut kind, mut size): (DEVPROPTYPE, u32) = (0, 0);
    // SAFETY: with no buffer the call only reports the size it needs.
    let status = unsafe {
        CM_Get_DevNode_PropertyW(node, &DEVPKEY_NAME, &mut kind, null_mut(), &mut size, 0)
    };
    if status != CR_BUFFER_SMALL || kind != DEVPROP_TYPE_STRING {
        return None;
    }
    let mut text = vec![0u16; (size as usize).div_ceil(2)];
    // SAFETY: `text` holds the `size` bytes asked for.
    let status = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_NAME,
            &mut kind,
            text.as_mut_ptr().cast(),
            &mut size,
            0,
        )
    };
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    (status == CR_SUCCESS).then(|| String::from_utf16_lossy(&text[..end]))
}

/// A device's own node, as opposed to the node of one of its profiles
/// or services. Windows writes it "BTHENUM\Dev_…".
fn is_device(id: &[u16]) -> bool {
    let id = String::from_utf16_lossy(id).to_ascii_uppercase();
    id.starts_with(r"BTHENUM\DEV_") || id.starts_with(r"BTHLE\DEV_")
}

fn container(node: u32) -> Option<[u8; 16]> {
    let (mut kind, mut id, mut size): (DEVPROPTYPE, [u8; 16], u32) = (0, [0; 16], 16);
    // SAFETY: the buffer is the 16 bytes `size` says.
    let status = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_ContainerId,
            &mut kind,
            id.as_mut_ptr(),
            &mut size,
            0,
        )
    };
    (status == CR_SUCCESS && kind == DEVPROP_TYPE_GUID).then_some(id)
}
