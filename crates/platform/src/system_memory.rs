//! System memory as Windows reports it, and each process's private bytes
//! from the system's process list: read by process id, without opening any
//! process.

use spectrack_core::memory::{MemorySample, ProcessMemory};
use windows_sys::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessInformation,
};
use windows_sys::Win32::Foundation::STATUS_INFO_LENGTH_MISMATCH;
use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESS_INFORMATION;

/// Room for processes started between asking the list's size and reading it.
const PROCESS_LIST_SLACK_BYTES: usize = 64 * 1024;

/// `list` is the process list's buffer, kept by the caller between reads:
/// the list is 0.5 to 2 MB, and a buffer that already fits takes one call
/// instead of two.
pub fn memory_sample(list: &mut Vec<u64>) -> Option<MemorySample> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `status` carries its size and outlives the call.
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return None;
    }
    let mut performance = PERFORMANCE_INFORMATION::default();
    let size = size_of::<PERFORMANCE_INFORMATION>() as u32;
    // SAFETY: `performance` is `size` bytes and outlives the call.
    if unsafe { GetPerformanceInfo(&mut performance, size) } == 0 {
        return None;
    }
    // Commit figures come in pages.
    let page = performance.PageSize as u64;
    Some(MemorySample {
        total_bytes: status.ullTotalPhys,
        available_bytes: status.ullAvailPhys,
        commit_bytes: performance.CommitTotal as u64 * page,
        commit_limit_bytes: performance.CommitLimit as u64 * page,
        processes: processes(list),
    })
}

/// Empty when the list could not be read.
fn processes(buffer: &mut Vec<u64>) -> Vec<ProcessMemory> {
    let mut needed = 0u32;
    loop {
        let bytes = buffer.len() * 8;
        // SAFETY: `buffer` holds `bytes` bytes, 8-byte aligned as the
        // entries need; `needed` outlives the call.
        let status = unsafe {
            NtQuerySystemInformation(
                SystemProcessInformation,
                buffer.as_mut_ptr().cast(),
                bytes as u32,
                &mut needed,
            )
        };
        match status {
            0 => break,
            STATUS_INFO_LENGTH_MISMATCH => {
                let bytes = needed as usize + PROCESS_LIST_SLACK_BYTES;
                *buffer = vec![0; bytes.div_ceil(8)];
            }
            _ => return Vec::new(),
        }
    }
    let mut list = Vec::new();
    let mut offset = 0usize;
    loop {
        // SAFETY: the system wrote a chain of entries into `buffer`, each
        // aligned, the next one `NextEntryOffset` bytes on, 0 at the end.
        let entry = unsafe {
            &*buffer
                .as_ptr()
                .cast::<u8>()
                .add(offset)
                .cast::<SYSTEM_PROCESS_INFORMATION>()
        };
        list.push(ProcessMemory {
            pid: entry.UniqueProcessId as usize as u32,
            // Despite its name, the field counts bytes.
            private_bytes: entry.PrivatePageCount as u64,
        });
        if entry.NextEntryOffset == 0 {
            return list;
        }
        offset += entry.NextEntryOffset as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_process_list_buffer_is_kept_for_the_next_read() {
        let mut buffer = Vec::new();
        let own = std::process::id();
        assert!(processes(&mut buffer).iter().any(|p| p.pid == own));
        let kept = buffer.as_ptr();
        assert!(processes(&mut buffer).iter().any(|p| p.pid == own));
        assert_eq!(buffer.as_ptr(), kept);
    }
}
