//! Memory modules' SPD hubs on the chipset's SMBus, through PawnIO's
//! official SmbusPIIX4 module (AMD chipsets). Only "read byte data" at the
//! SPD addresses, on the port the module starts on: switching ports could
//! break other software using the bus. Every transfer holds the SMBus lock
//! other monitors use.

use crate::pawnio::{PawnIo, SMBUS_LOCK, SMBUS_MODULE, SharedLock};
use spectrack_core::dimm::{self, SPD_ADDRESSES, TEMPERATURE_REGISTERS, TYPE_REGISTERS};
use spectrack_core::reading::Support;

const READ: u64 = 1;
/// SMBus protocol "byte data": one command byte, one data byte.
const BYTE_DATA: u64 = 2;

pub struct Dimms {
    pawnio: PawnIo,
    lock: SharedLock,
    hubs: Vec<u8>,
}

impl Dimms {
    /// Finds the modules with an SPD hub. The module itself refuses to load
    /// on chipsets it does not know.
    pub fn open() -> Result<Self, Support> {
        let pawnio = PawnIo::open(SMBUS_MODULE)?;
        let lock = SharedLock::open(SMBUS_LOCK).ok_or(Support::Unsupported)?;
        let mut dimms = Self {
            pawnio,
            lock,
            hubs: Vec::new(),
        };
        let hubs = dimms.lock.hold(|| {
            SPD_ADDRESSES
                .filter(|&address| {
                    let device_type = dimms.read_pair(address, TYPE_REGISTERS);
                    device_type.is_some_and(dimm::is_spd_hub)
                })
                .collect()
        });
        dimms.hubs = hubs.unwrap_or_default();
        Ok(dimms)
    }

    /// Each hub's temperature registers, in slot order.
    pub fn read(&self) -> Vec<Option<[u8; 2]>> {
        let read = || {
            self.hubs
                .iter()
                .map(|&address| self.read_pair(address, TEMPERATURE_REGISTERS))
                .collect()
        };
        self.lock
            .hold(read)
            .unwrap_or_else(|| vec![None; self.hubs.len()])
    }

    fn read_pair(&self, address: u8, registers: [u8; 2]) -> Option<[u8; 2]> {
        let [first, second] = registers.map(|register| self.read_byte(address, register));
        Some([first?, second?])
    }

    fn read_byte(&self, address: u8, register: u8) -> Option<u8> {
        let inputs = [u64::from(address), READ, u64::from(register), BYTE_DATA];
        let [value] = self.pawnio.execute::<1>("ioctl_smbus_xfer", &inputs)?;
        Some(value as u8)
    }
}
