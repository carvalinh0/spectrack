//! The raw registers of an Intel CPU through PawnIO's official
//! `IntelMSR.bin` module: TjMax and the package's thermal status, package
//! energy and each thread's APERF and MPERF. The module only allows reads of
//! the MSRs it lists, all of these among them. `core::cpu` decodes them.
//! Not checked on real hardware: no Intel CPU here.

use crate::amd_sensors::{CpuSensors, on_each_thread};
use crate::pawnio::{INTEL_MODULE, PawnIo};
use spectrack_core::cpu::{
    CpuId, CpuRegisters, INTEL_MSR_APERF, INTEL_MSR_MPERF, INTEL_MSR_PACKAGE_ENERGY,
    INTEL_MSR_PACKAGE_THERM_STATUS, INTEL_MSR_POWER_UNIT, INTEL_MSR_TEMPERATURE_TARGET, Thermal,
};
use spectrack_core::reading::Support;

pub struct IntelSensors {
    pawnio: PawnIo,
}

impl IntelSensors {
    pub fn open(id: &CpuId) -> Result<Self, Support> {
        if !id.is_intel() {
            return Err(Support::Unsupported);
        }
        Ok(Self {
            pawnio: PawnIo::open(INTEL_MODULE)?,
        })
    }
}

impl CpuSensors for IntelSensors {
    /// MSRs need no lock: unlike SMN, they do not go through a bus other
    /// monitors share.
    fn read(&self) -> CpuRegisters {
        let msr = |register| self.pawnio.read_msr(register);
        CpuRegisters {
            thermal: Thermal::Intel {
                target: msr(INTEL_MSR_TEMPERATURE_TARGET),
                package: msr(INTEL_MSR_PACKAGE_THERM_STATUS),
            },
            energy: msr(INTEL_MSR_POWER_UNIT).zip(msr(INTEL_MSR_PACKAGE_ENERGY)),
            clocks: on_each_thread(|| msr(INTEL_MSR_APERF).zip(msr(INTEL_MSR_MPERF))),
        }
    }
}
