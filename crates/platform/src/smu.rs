//! A Ryzen's SMU metrics table through PawnIO's official `RyzenSMU.bin`
//! module, beside the executable like the others. The module asks callers
//! to hold the PCI lock around each SMU step, as LibreHardwareMonitor does;
//! `core::smu` decodes the table.

use crate::pawnio::{PCI_LOCK, PawnIo, SharedLock};
use spectrack_core::cpu::CpuId;
use spectrack_core::reading::Support;
use spectrack_core::smu::{SmuTable, TABLE_FLOATS};

const MODULE: &str = "RyzenSMU.bin";
/// The module reads the table in 8-byte cells, two floats each.
const CELLS: usize = TABLE_FLOATS.div_ceil(2);

pub struct Smu {
    pawnio: PawnIo,
    lock: SharedLock,
    version: u32,
}

impl Smu {
    /// Asks the SMU where its table is, which also gives its version.
    pub fn open(id: &CpuId) -> Result<Self, Support> {
        if !id.is_amd_zen() {
            return Err(Support::Unsupported);
        }
        let pawnio = PawnIo::open(MODULE)?;
        let lock = SharedLock::open(PCI_LOCK).ok_or(Support::Unsupported)?;
        let [version, _base] = lock
            .hold(|| pawnio.execute::<2>("ioctl_resolve_pm_table", &[]))
            .flatten()
            .ok_or(Support::Unsupported)?;
        Ok(Self {
            pawnio,
            lock,
            version: version as u32,
        })
    }

    /// Asks the SMU to write the table out, then reads it. A failed read
    /// gives no values, which show `—` this time.
    pub fn read(&self) -> SmuTable {
        SmuTable {
            version: self.version,
            values: self.values().unwrap_or_default(),
        }
    }

    fn values(&self) -> Option<Vec<f32>> {
        self.lock
            .hold(|| self.pawnio.execute::<0>("ioctl_update_pm_table", &[]))
            .flatten()?;
        let cells = self
            .lock
            .hold(|| self.pawnio.execute::<CELLS>("ioctl_read_pm_table", &[]))
            .flatten()?;
        Some(floats(&cells))
    }
}

/// Each cell holds two floats, the lower half first.
fn floats(cells: &[u64]) -> Vec<f32> {
    cells
        .iter()
        .flat_map(|cell| [*cell as u32, (cell >> 32) as u32])
        .map(f32::from_bits)
        .take(TABLE_FLOATS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_holds_two_floats_lower_half_first() {
        let cell = u64::from(2.5f32.to_bits()) << 32 | u64::from(88.0f32.to_bits());
        assert_eq!(floats(&[cell]), [88.0, 2.5]);
    }
}
