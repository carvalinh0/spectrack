//! HWiNFO's and AIDA64's shared memory, opened read-only on every read so
//! a source started or closed later is noticed. Each is there only while
//! the program runs with its shared memory turned on: in HWiNFO's
//! settings, "Shared Memory Support"; in AIDA64's, "External
//! Applications".

use spectrack_core::bridge::{self, BridgeSensor};
use std::mem::{size_of, zeroed};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Memory::{
    FILE_MAP_READ, MEMORY_BASIC_INFORMATION, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile,
    VirtualQuery,
};

const HWINFO: &str = r"Global\HWiNFO_SENS_SM2";
const AIDA64: &str = "AIDA64_SensorValues";

/// Every sensor of the sources that are open, HWiNFO's first.
pub fn read() -> Vec<BridgeSensor> {
    let hwinfo = copy(HWINFO).and_then(|bytes| bridge::parse_hwinfo(&bytes));
    let aida64 = copy(AIDA64).map(|bytes| {
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        bridge::parse_aida64(&String::from_utf8_lossy(&bytes[..end]))
    });
    hwinfo.into_iter().chain(aida64).flatten().collect()
}

/// The whole mapping's bytes, `None` when no program shares it.
fn copy(name: &str) -> Option<Vec<u8>> {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: `name` is null-terminated and outlives the call.
    let mapping = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr()) };
    if mapping.is_null() {
        return None;
    }
    // SAFETY: a size of 0 maps the whole object, read-only.
    let view = unsafe { MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0) };
    let bytes = (!view.Value.is_null()).then(|| {
        // SAFETY: `region` is plain data, filled by the call.
        let mut region: MEMORY_BASIC_INFORMATION = unsafe { zeroed() };
        // SAFETY: the view is mapped; the size read is that of the
        // view's pages, all readable.
        let size = unsafe {
            VirtualQuery(
                view.Value,
                &mut region,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        let length = if size == 0 { 0 } else { region.RegionSize };
        // SAFETY: `length` bytes from the view's start are mapped. The
        // source may write meanwhile; a torn value lasts one read.
        unsafe { std::slice::from_raw_parts(view.Value.cast::<u8>(), length) }.to_vec()
    });
    // SAFETY: unmapped and closed once, and not used after this.
    unsafe {
        if !view.Value.is_null() {
            UnmapViewOfFile(view);
        }
        CloseHandle(mapping);
    }
    bytes
}
