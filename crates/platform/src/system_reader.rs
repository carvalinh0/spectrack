//! The CPU, memory and disks are read on their own thread: walking the process
//! list and reading an MSR on every hardware thread take a few
//! milliseconds, pinning to each thread must not move the drawing, and a
//! drive may take its time to answer.

use crate::amd_sensors::AmdSensors;
use crate::counters::CounterQuery;
use crate::cpuid::cpu_id;
use crate::disks::Disk;
use crate::system_memory::memory_sample;
use spectrack_core::cpu::{AmdRegisters, CpuCounters, CpuId, Sensors};
use spectrack_core::disk::DiskSample;
use spectrack_core::memory::MemorySample;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Instant;

const UTILITY: &str = r"\Processor Information(*)\% Processor Utility";
const PERFORMANCE: &str = r"\Processor Information(*)\% Processor Performance";
const FREQUENCY: &str = r"\Processor Information(*)\Processor Frequency";

pub struct SystemReport {
    pub cpu: CpuId,
    /// `None` where Windows' processor counters could not be read.
    pub counters: Option<CpuCounters>,
    pub sensors: Sensors,
    /// `None` where Windows did not answer.
    pub memory: Option<MemorySample>,
    /// Every disk Windows numbers, in its order.
    pub disks: Vec<DiskSample>,
}

impl Default for SystemReport {
    fn default() -> Self {
        Self {
            cpu: CpuId::default(),
            counters: None,
            sensors: Sensors::Missing(spectrack_core::reading::Support::Unsupported),
            memory: None,
            disks: Vec::new(),
        }
    }
}

pub struct SystemReader {
    requests: Sender<()>,
    reports: Receiver<SystemReport>,
    latest: SystemReport,
}

impl SystemReader {
    /// Waits for the first report, so the CPU's name is known before the
    /// overlay's blocks are laid out.
    pub fn start() -> Self {
        let (requests, wanted) = mpsc::channel();
        let (sender, reports) = mpsc::channel();
        thread::spawn(move || read(&wanted, &sender));
        let latest = reports.recv().unwrap_or_default();
        Self {
            requests,
            reports,
            latest,
        }
    }

    /// Keeps the newest report and asks for the next, so values lag one
    /// update behind instead of blocking it.
    pub fn update(&mut self) {
        if let Some(report) = self.reports.try_iter().last() {
            self.latest = report;
        }
        // The thread only ends when this reader is dropped.
        let _ = self.requests.send(());
    }

    pub fn report(&self) -> &SystemReport {
        &self.latest
    }
}

fn read(wanted: &Receiver<()>, reports: &Sender<SystemReport>) {
    let cpu = cpu_id();
    let amd = AmdSensors::open(&cpu);
    let mut query = CounterQuery::open(&[UTILITY, PERFORMANCE, FREQUENCY]);
    let disks = Disk::all();
    let mut previous: Option<(AmdRegisters, Instant)> = None;
    loop {
        let sensors = match &amd {
            Err(support) => Sensors::Missing(*support),
            Ok(amd) => {
                let (now, at) = (amd.read(), Instant::now());
                let before = previous
                    .replace((now.clone(), at))
                    .map(|(registers, then)| (registers, (at - then).as_secs_f64()));
                Sensors::Read { now, before }
            }
        };
        let counters = query
            .as_mut()
            .and_then(CounterQuery::collect)
            .and_then(|values| {
                let [utility, performance, frequency] = <[_; 3]>::try_from(values).ok()?;
                Some(CpuCounters::from_instances(
                    &utility,
                    &performance,
                    &frequency,
                ))
            });
        let report = SystemReport {
            cpu: cpu.clone(),
            counters,
            sensors,
            memory: memory_sample(),
            disks: disks.iter().map(Disk::read).collect(),
        };
        if reports.send(report).is_err() || wanted.recv().is_err() {
            return;
        }
        // Requests that came in while reading ask for the same report.
        wanted.try_iter().count();
    }
}
