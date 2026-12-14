//! Prints what the system thread reads, raw and decoded, to check it
//! against other tools and to record raw values for `core`'s tests. PawnIO
//! needs administrator rights and `AMDFamily17.bin`, `LpcIO.bin` and
//! `SmbusPIIX4.bin` beside this example's executable; the GPUs, NVML and
//! NVAPI, need neither:
//! `cargo run -p spectrack-platform --example sensors`.

use spectrack_core::battery;
use spectrack_core::board;
use spectrack_core::cpu::{self, CpuInput};
use spectrack_core::dimm;
use spectrack_core::disk;
use spectrack_core::gpu::{self, GpuInput};
use spectrack_core::memory;
use spectrack_core::reading::{Component, Kind, Reading};
use spectrack_core::windows;
use spectrack_platform::{GpuReader, SystemReader};
use std::time::Duration;

/// Reads to take before printing; rates and power need two of them.
const READS: usize = 3;
const INTERVAL: Duration = Duration::from_secs(1);

fn main() {
    let mut reader = SystemReader::start();
    for _ in 0..READS {
        reader.update(None);
        std::thread::sleep(INTERVAL);
    }
    reader.update(None);
    let report = reader.report();
    println!("{:?}", report.cpu);
    println!("family, model: {:x?}", report.cpu.family_model());
    println!("{:x?}", report.sensors);
    println!("{:?}", report.counters);
    let input = CpuInput {
        counters: report.counters.as_ref(),
        sensors: &report.sensors,
    };
    print(cpu::readings(Component::first(Kind::Cpu), &input));
    let ram = Component::first(Kind::Memory);
    print(memory::readings(ram, report.memory.as_ref(), None));
    for (index, sample) in report.disks.iter().enumerate() {
        println!("{sample:?}");
        let component = Component {
            kind: Kind::Disk,
            index: index as u16,
        };
        print(disk::readings(component, sample));
    }
    println!("{:x?}", report.board);
    let board = report.board.as_ref().map_err(|support| *support);
    print(board::readings(Component::first(Kind::Board), board));
    println!("{:x?}", report.dimms);
    let dimms = report.dimms.as_deref().map_err(|support| *support);
    print(vec![dimm::reading(ram, dimms)]);
    print(windows::readings(
        Component::first(Kind::Windows),
        report.windows.as_deref(),
    ));
    for sensor in &report.bridge {
        println!("{sensor:?}");
    }
    let (charges, devices) = battery::readings(&report.batteries);
    println!("{devices:?}");
    print(charges);
    for device in &GpuReader::start().report().devices {
        let sample = &device.sample;
        println!(
            "NVAPI raw: {:?} {:?}",
            sample.thermal_sensors, sample.core_microvolts
        );
        let input = GpuInput {
            sample,
            counters: None,
            luid: None,
            game: None,
        };
        print(gpu::readings(Component::first(Kind::Gpu), &input));
    }
}

fn print(readings: Vec<Reading>) {
    for r in readings {
        println!("{:?}: {:?} {:?}", r.metric, r.support, r.value);
    }
}
