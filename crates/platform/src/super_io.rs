//! The motherboard's Super I/O chip through PawnIO's official LpcIO
//! module. Its configuration ports only say which chip it is and where its
//! environment controller sits; the controller's registers are then read
//! through its address and data ports. Every step holds the bus lock other
//! monitors use. Only the chip at port 0x2E is read: on Gigabyte boards a
//! second chip at 0x4E shares its bus with the board's own firmware.

use crate::pawnio::{ISA_LOCK, LPC_MODULE, PawnIo, SharedLock};
use spectrack_core::board::{
    self, BoardSample, FAN_REGISTERS, ITE_ENVIRONMENT_DEVICE, TEMPERATURE_REGISTERS,
};
use spectrack_core::reading::Support;

/// The first configuration slot: ports 0x2E (index) and 0x2F (data).
const SLOT: u64 = 0;
const CONFIG_PORT: u64 = 0x2E;
/// ITE's sequence to enter configuration mode at port 0x2E.
const ITE_ENTER: [u64; 4] = [0x87, 0x01, 0x55, 0x55];
/// Writing 0x02 to configuration register 0x02 leaves configuration mode.
const CONFIG_CONTROL: u64 = 0x02;
const CHIP_ID: u64 = 0x20;
const DEVICE_SELECT: u64 = 0x07;
const BASE_ADDRESS: u64 = 0x60;
/// The controller's index and data ports, after its base address.
const ADDRESS_OFFSET: u64 = 0x05;
const DATA_OFFSET: u64 = 0x06;

pub struct SuperIo {
    pawnio: PawnIo,
    lock: SharedLock,
    chip: u16,
    base: u64,
}

impl SuperIo {
    pub fn open() -> Result<Self, Support> {
        let pawnio = PawnIo::open(LPC_MODULE)?;
        let lock = SharedLock::open(ISA_LOCK).ok_or(Support::Unsupported)?;
        let found = lock.hold(|| find_controller(&pawnio)).flatten();
        let (chip, base) = found.ok_or(Support::Unsupported)?;
        Ok(Self {
            pawnio,
            lock,
            chip,
            base,
        })
    }

    pub fn read(&self) -> BoardSample {
        let read = |register: u8| self.register(register);
        let registers = self.lock.hold(|| {
            let temperatures = TEMPERATURE_REGISTERS.map(read).to_vec();
            let fans = FAN_REGISTERS
                .map(|(low, high)| read(low).zip(read(high)))
                .to_vec();
            (temperatures, fans)
        });
        let (temperatures, fans) = registers.unwrap_or_default();
        BoardSample {
            chip: self.chip,
            temperatures,
            fans,
        }
    }

    fn register(&self, register: u8) -> Option<u8> {
        let port = |offset| self.base + offset;
        self.pawnio.execute::<0>(
            "ioctl_pio_outb",
            &[port(ADDRESS_OFFSET), u64::from(register)],
        )?;
        let [value] = self
            .pawnio
            .execute::<1>("ioctl_pio_inb", &[port(DATA_OFFSET)])?;
        Some(value as u8)
    }
}

/// The chip's ID and its environment controller's base port, if it is an
/// ITE chip. Configuration mode is left whatever was found.
fn find_controller(pawnio: &PawnIo) -> Option<(u16, u64)> {
    let call = |function: &str, inputs: &[u64]| pawnio.execute::<0>(function, inputs);
    let read_word = |register: u64| {
        pawnio
            .execute::<1>("ioctl_superio_inw", &[register])
            .map(|[value]| value as u16)
    };
    call("ioctl_select_slot", &[SLOT])?;
    for byte in ITE_ENTER {
        call("ioctl_pio_outb", &[CONFIG_PORT, byte])?;
    }
    let chip = read_word(CHIP_ID).filter(|&chip| board::is_ite(chip));
    let base = chip.and_then(|_| {
        // Lets the module reach the controller's ports.
        call("ioctl_find_bars", &[])?;
        call(
            "ioctl_superio_outb",
            &[DEVICE_SELECT, u64::from(ITE_ENVIRONMENT_DEVICE)],
        )?;
        read_word(BASE_ADDRESS).filter(|&base| base != 0 && base != u16::MAX)
    });
    call("ioctl_superio_outb", &[CONFIG_CONTROL, 0x02]);
    Some((chip?, u64::from(base?)))
}
