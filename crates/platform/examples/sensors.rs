//! Prints what the CPU, memory and disk thread reads, raw and decoded, to check it
//! against other tools and to record raw values for `core`'s tests. PawnIO
//! needs administrator rights and `AMDFamily17.bin` beside this example's
//! executable: `cargo run -p spectrack-platform --example sensors`.

use spectrack_core::cpu::{self, CpuInput};
use spectrack_core::disk;
use spectrack_core::memory;
use spectrack_core::reading::{Component, Kind, Reading};
use spectrack_platform::SystemReader;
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
}

fn print(readings: Vec<Reading>) {
    for r in readings {
        println!("{:?}: {:?} {:?}", r.metric, r.support, r.value);
    }
}
