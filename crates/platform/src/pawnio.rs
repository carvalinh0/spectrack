//! PawnIO: the signed driver that runs small, vetted modules in the kernel.
//! We ship no driver of our own; the official AMDFamily17 module, beside
//! the executable, reads MSRs and SMN registers on Zen CPUs. The driver's
//! device admits only administrators and SYSTEM.
//!
//! The interface is the driver's device control: load one module per
//! handle, then call its functions by name with 64-bit arguments.

use spectrack_core::reading::Support;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_ABANDONED,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, MUTEX_MODIFY_STATE, OpenMutexW, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE,
    WaitForSingleObject,
};

const DEVICE: &str = r"\\?\GLOBALROOT\Device\PawnIO";
/// Device control codes from PawnIOLib.
const IOCTL_LOAD: u32 = 0xA1B2_2084;
const IOCTL_EXECUTE: u32 = 0xA1B2_2104;
/// A call starts with the function's name in a 32-byte, null-padded field.
const FUNCTION_NAME_BYTES: usize = 32;
/// The module for AMD's families 0x17 to 0x1A, from PawnIO.Modules.
pub const AMD_MODULE: &str = "AMDFamily17.bin";

pub struct PawnIo {
    device: HANDLE,
}

impl PawnIo {
    /// Opens the driver and loads `module`, read from beside the
    /// executable. Without the driver or administrator rights that says
    /// PawnIO is needed; without the module the sensors are unsupported.
    pub fn open(module: &str) -> Result<Self, Support> {
        let path: Vec<u16> = DEVICE.encode_utf16().chain([0]).collect();
        // SAFETY: `path` is null-terminated and outlives the call.
        let device = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            )
        };
        if device == INVALID_HANDLE_VALUE {
            return Err(Support::NeedsPawnIo);
        }
        let pawnio = Self { device };
        let blob = std::env::current_exe()
            .and_then(|exe| std::fs::read(exe.with_file_name(module)))
            .map_err(|_| Support::Unsupported)?;
        if pawnio.control(IOCTL_LOAD, &blob, &mut []) {
            Ok(pawnio)
        } else {
            Err(Support::Unsupported)
        }
    }

    pub fn read_msr(&self, msr: u32) -> Option<u64> {
        self.call("ioctl_read_msr", u64::from(msr))
    }

    /// The caller holds the PCI lock: SMN reads go through the PCI
    /// configuration space other monitors use too.
    pub fn read_smn(&self, address: u32) -> Option<u32> {
        self.call("ioctl_read_smn", u64::from(address))
            .map(|value| value as u32)
    }

    fn call(&self, function: &str, input: u64) -> Option<u64> {
        let mut request = [0u8; FUNCTION_NAME_BYTES + 8];
        request[..function.len()].copy_from_slice(function.as_bytes());
        request[FUNCTION_NAME_BYTES..].copy_from_slice(&input.to_le_bytes());
        let mut output = [0u8; 8];
        self.control(IOCTL_EXECUTE, &request, &mut output)
            .then(|| u64::from_le_bytes(output))
    }

    fn control(&self, code: u32, input: &[u8], output: &mut [u8]) -> bool {
        let mut returned = 0;
        // SAFETY: both buffers outlive the call and their lengths are
        // theirs; the call is synchronous, so no overlapped structure.
        unsafe {
            DeviceIoControl(
                self.device,
                code,
                input.as_ptr().cast(),
                input.len() as u32,
                output.as_mut_ptr().cast(),
                output.len() as u32,
                &mut returned,
                null_mut(),
            ) != 0
        }
    }
}

impl Drop for PawnIo {
    fn drop(&mut self) {
        // SAFETY: opened in `open` and not used after this.
        unsafe { CloseHandle(self.device) };
    }
}

/// The lock monitors share around PCI configuration reads, by the name
/// LibreHardwareMonitor, HWiNFO and others use, so two programs never
/// interleave the two steps of an SMN read.
pub struct PciLock(HANDLE);

const PCI_LOCK: &str = r"Global\Access_PCI";
/// How long to wait for another program's reads, as LibreHardwareMonitor
/// does; past it this update skips the SMN reads.
const PCI_LOCK_WAIT_MS: u32 = 10;

impl PciLock {
    pub fn open() -> Option<Self> {
        let name: Vec<u16> = PCI_LOCK.encode_utf16().chain([0]).collect();
        // SAFETY: `name` is null-terminated and outlives both calls.
        let mut handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
        if handle.is_null() {
            // Another program made it with less than full access for us.
            // SAFETY: as above.
            handle = unsafe {
                OpenMutexW(
                    SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE,
                    0,
                    name.as_ptr(),
                )
            };
        }
        (!handle.is_null()).then_some(Self(handle))
    }

    /// Runs `read` holding the lock; `None` when it stayed taken.
    pub fn hold<T>(&self, read: impl FnOnce() -> T) -> Option<T> {
        // SAFETY: the handle is open until `drop`.
        let status = unsafe { WaitForSingleObject(self.0, PCI_LOCK_WAIT_MS) };
        // An abandoned lock is ours now: its owner ended while holding it.
        if status != WAIT_OBJECT_0 && status != WAIT_ABANDONED {
            return None;
        }
        let value = read();
        // SAFETY: this thread owns the mutex since the wait above.
        unsafe { ReleaseMutex(self.0) };
        Some(value)
    }
}

impl Drop for PciLock {
    fn drop(&mut self) {
        // SAFETY: opened in `open` and not used after this.
        unsafe { CloseHandle(self.0) };
    }
}
