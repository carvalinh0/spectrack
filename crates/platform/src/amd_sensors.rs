//! The raw registers of a Zen CPU through PawnIO: Tctl and the CCD
//! temperatures by SMN, package energy and each thread's APERF and MPERF
//! by MSR. `core::cpu` decodes them.

use crate::pawnio::{AMD_MODULE, PCI_LOCK, PawnIo, SharedLock};
use spectrack_core::cpu::{
    self, CpuId, CpuRegisters, MSR_APERF, MSR_MPERF, MSR_PACKAGE_ENERGY, MSR_POWER_UNIT,
    TCTL_REGISTER, Thermal,
};
use spectrack_core::reading::Support;
use windows_sys::Win32::System::SystemInformation::GROUP_AFFINITY;
use windows_sys::Win32::System::Threading::{
    GetActiveProcessorCount, GetActiveProcessorGroupCount, GetCurrentThread,
    GetThreadGroupAffinity, SetThreadGroupAffinity,
};

pub struct AmdSensors {
    pawnio: PawnIo,
    /// `None` when the lock could not be opened: SMN reads are then
    /// skipped rather than risked against another monitor's.
    lock: Option<SharedLock>,
    ccds: Vec<u32>,
}

impl AmdSensors {
    pub fn open(id: &CpuId) -> Result<Self, Support> {
        if !id.is_amd_zen() {
            return Err(Support::Unsupported);
        }
        Ok(Self {
            pawnio: PawnIo::open(AMD_MODULE)?,
            lock: SharedLock::open(PCI_LOCK),
            ccds: cpu::ccd_registers(id),
        })
    }
}

/// A source of the CPU's raw registers; the system reader picks one by the
/// CPU's maker.
pub trait CpuSensors {
    fn read(&self) -> CpuRegisters;
}

impl CpuSensors for AmdSensors {
    fn read(&self) -> CpuRegisters {
        let smn = |address| self.pawnio.read_smn(address);
        let temperatures = self.lock.as_ref().and_then(|lock| {
            lock.hold(|| {
                (
                    smn(TCTL_REGISTER),
                    self.ccds.iter().map(|&a| smn(a)).collect(),
                )
            })
        });
        let (tctl, ccds) = temperatures.unwrap_or_else(|| (None, vec![None; self.ccds.len()]));
        let msr = |register| self.pawnio.read_msr(register);
        CpuRegisters {
            thermal: Thermal::Amd { tctl, ccds },
            energy: msr(MSR_POWER_UNIT).zip(msr(MSR_PACKAGE_ENERGY)),
            clocks: on_each_thread(|| msr(MSR_APERF).zip(msr(MSR_MPERF))),
        }
    }
}

/// Runs `read` on every hardware thread in turn, in the order of processor
/// group and number, as Windows' counters list them: an MSR belongs to the
/// thread that reads it. The thread's affinity is restored after; when it
/// cannot be read first, nothing is read, so the thread is never left pinned.
pub(crate) fn on_each_thread<T>(mut read: impl FnMut() -> Option<T>) -> Vec<Option<T>> {
    // SAFETY: a pseudo handle to this thread; it needs no closing.
    let thread = unsafe { GetCurrentThread() };
    let mut original = GROUP_AFFINITY::default();
    // SAFETY: `original` outlives the call.
    if unsafe { GetThreadGroupAffinity(thread, &mut original) } == 0 {
        return Vec::new();
    }
    let mut values = Vec::new();
    // SAFETY: no arguments; reads the system's topology.
    let groups = unsafe { GetActiveProcessorGroupCount() };
    for group in 0..groups {
        // SAFETY: `group` is below the active group count.
        let count = unsafe { GetActiveProcessorCount(group) };
        for number in 0..count {
            let affinity = GROUP_AFFINITY {
                Mask: 1 << number,
                Group: group,
                Reserved: [0; 3],
            };
            // SAFETY: `affinity` outlives the call. Windows moves the
            // thread before returning when its current processor is
            // outside the new mask.
            let pinned =
                unsafe { SetThreadGroupAffinity(thread, &affinity, std::ptr::null_mut()) } != 0;
            values.push(if pinned { read() } else { None });
        }
    }
    // SAFETY: as above; `original` was read before any change.
    unsafe { SetThreadGroupAffinity(thread, &original, std::ptr::null_mut()) };
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    fn affinity() -> (usize, u16) {
        let mut affinity = GROUP_AFFINITY::default();
        // SAFETY: a pseudo handle to this thread and a local the call fills.
        unsafe { GetThreadGroupAffinity(GetCurrentThread(), &mut affinity) };
        (affinity.Mask, affinity.Group)
    }

    #[test]
    fn every_thread_is_read_and_the_affinity_comes_back() {
        let before = affinity();
        let values = on_each_thread(|| Some(()));
        // SAFETY: plain call; 0xFFFF is ALL_PROCESSOR_GROUPS.
        let threads = unsafe { GetActiveProcessorCount(0xFFFF) } as usize;
        assert_eq!(values.len(), threads);
        assert!(values.iter().all(Option::is_some));
        assert_eq!(affinity(), before);
    }
}
