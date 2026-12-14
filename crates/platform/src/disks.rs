//! Storage drives through Windows' storage property queries: the model once,
//! the temperatures on every read. The drives' own drivers answer (NVMe and
//! SMART alike), so no command is sent to a drive by us.

use spectrack_core::disk::{self, DiskSample};
use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    IOCTL_STORAGE_QUERY_PROPERTY, NVMeDataTypeLogPage, PropertyStandardQuery, ProtocolTypeNvme,
    STORAGE_PROPERTY_ID, STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
    StorageDeviceProtocolSpecificProperty, StorageDeviceTemperatureProperty,
};

/// Disk numbers tried. Windows numbers disks from 0 and may leave gaps when
/// one is removed, so a missing number does not end the search.
const DISK_NUMBERS: u32 = 32;
/// Room for a descriptor with its strings, or for 64 temperature sensors.
const DESCRIPTOR_BYTES: usize = 1024;

pub struct Disk {
    handle: HANDLE,
    number: u32,
    name: String,
    /// Whether the NVMe log answered, once one of the two queries did: a
    /// SATA drive is then not asked for an NVMe log at every update.
    nvme: Cell<Option<bool>>,
}

impl Disk {
    /// Every disk Windows numbers. Opened with no access rights: property
    /// queries need none, and no handle that could write is ever held.
    pub fn all() -> Vec<Self> {
        (0..DISK_NUMBERS).filter_map(Self::open).collect()
    }

    fn open(number: u32) -> Option<Self> {
        let path: Vec<u16> = format!(r"\\.\PhysicalDrive{number}")
            .encode_utf16()
            .chain([0])
            .collect();
        // SAFETY: `path` is null-terminated and outlives the call.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut disk = Self {
            handle,
            number,
            name: String::new(),
            nvme: Cell::new(None),
        };
        disk.name = disk
            .query(StorageDeviceProperty)
            .map(|bytes| disk::model_from_descriptor(&bytes))
            .unwrap_or_default();
        Some(disk)
    }

    /// NVMe drives' own log first, then the generic query, which SATA
    /// drives answer from SMART.
    pub fn read(&self) -> DiskSample {
        let temperatures = match self.nvme.get() {
            Some(true) => self.nvme_temperatures(),
            Some(false) => self.generic_temperatures(),
            None => {
                let nvme = self.nvme_temperatures();
                let found = nvme.is_some();
                let temperatures = nvme.or_else(|| self.generic_temperatures());
                if temperatures.is_some() {
                    self.nvme.set(Some(found));
                }
                temperatures
            }
        };
        DiskSample {
            name: self.name.clone(),
            number: self.number,
            temperatures,
        }
    }

    fn nvme_temperatures(&self) -> Option<Vec<i16>> {
        self.control(&nvme_log_query(), NVME_LOG_QUERY_BYTES)
            .map(|bytes| disk::temperatures_from_nvme_log(&bytes))
    }

    fn generic_temperatures(&self) -> Option<Vec<i16>> {
        self.query(StorageDeviceTemperatureProperty)
            .map(|bytes| disk::temperatures_from_descriptor(&bytes))
    }

    fn query(&self, property: STORAGE_PROPERTY_ID) -> Option<Vec<u8>> {
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: property,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        // SAFETY: `STORAGE_PROPERTY_QUERY` is plain data, read as bytes
        // while `query` lives.
        let input = unsafe {
            std::slice::from_raw_parts(
                (&raw const query).cast::<u8>(),
                size_of::<STORAGE_PROPERTY_QUERY>(),
            )
        };
        self.control(input, DESCRIPTOR_BYTES)
    }

    fn control(&self, input: &[u8], output_bytes: usize) -> Option<Vec<u8>> {
        let mut bytes = vec![0u8; output_bytes];
        let mut returned = 0;
        // SAFETY: both buffers outlive the call and their lengths are
        // theirs; the call is synchronous, so no overlapped structure.
        let ok = unsafe {
            DeviceIoControl(
                self.handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                input.as_ptr().cast(),
                input.len() as u32,
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
                &mut returned,
                null_mut(),
            ) != 0
        };
        bytes.truncate(returned as usize);
        ok.then_some(bytes)
    }
}

/// The NVMe SMART / Health log page, 512 bytes.
const NVME_SMART_LOG: u32 = 2;
const NVME_LOG_BYTES: u32 = 512;
/// A `STORAGE_PROPERTY_QUERY` whose parameters, from byte 8, are a
/// `STORAGE_PROTOCOL_SPECIFIC_DATA` (40 bytes) followed by room for the log,
/// as in Microsoft's "Working with NVMe drives".
const PROTOCOL_DATA_BYTES: u32 = 40;
const NVME_LOG_QUERY_BYTES: usize = 8 + (PROTOCOL_DATA_BYTES + NVME_LOG_BYTES) as usize;

fn nvme_log_query() -> Vec<u8> {
    let fields: [u32; 8] = [
        StorageDeviceProtocolSpecificProperty as u32,
        PropertyStandardQuery as u32,
        ProtocolTypeNvme as u32,
        NVMeDataTypeLogPage as u32,
        NVME_SMART_LOG,
        0,
        PROTOCOL_DATA_BYTES,
        NVME_LOG_BYTES,
    ];
    let mut query: Vec<u8> = fields.iter().flat_map(|f| f.to_le_bytes()).collect();
    query.resize(NVME_LOG_QUERY_BYTES, 0);
    query
}

impl Drop for Disk {
    fn drop(&mut self) {
        // SAFETY: opened in `open` and not used after this.
        unsafe { CloseHandle(self.handle) };
    }
}
