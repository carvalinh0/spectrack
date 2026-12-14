//! The CPU, memory and disks are read on their own thread: walking the process
//! list and reading an MSR on every hardware thread take a few
//! milliseconds, pinning to each thread must not move the drawing, and a
//! drive may take its time to answer. Windows' own counters and the sensors
//! HWiNFO or AIDA64 share and Bluetooth charges are read here too, at the
//! same pace. Each request names the program in focus, for its TCP
//! connections.

use crate::amd_sensors::{AmdSensors, CpuSensors};
use crate::bluetooth::Batteries;
use crate::bridge;
use crate::counters::CounterQuery;
use crate::cpuid::cpu_id;
use crate::disks::Disk;
use crate::intel_sensors::IntelSensors;
use crate::smbus::Dimms;
use crate::smu::Smu;
use crate::super_io::SuperIo;
use crate::system_memory::memory_sample;
use crate::tcp_stats::TcpStats;
use spectrack_core::battery::BatterySample;
use spectrack_core::board::BoardSample;
use spectrack_core::bridge::BridgeSensor;
use spectrack_core::cpu::{CpuCounters, CpuId, CpuRegisters, Sensors};
use spectrack_core::disk::DiskSample;
use spectrack_core::gpu::CounterValue;
use spectrack_core::memory::MemorySample;
use spectrack_core::reading::Support;
use spectrack_core::smu::SmuTable;
use spectrack_core::tcp::TcpConnection;
use spectrack_core::windows;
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
    /// The game's TCP connections now, or why they cannot be read.
    pub tcp: Result<Vec<TcpConnection>, Support>,
    /// The same at the report before, for what changed since.
    pub tcp_before: Vec<TcpConnection>,
    /// The motherboard's Super I/O chip, or why it cannot be read.
    pub board: Result<BoardSample, Support>,
    /// A Ryzen's SMU metrics table, or why it cannot be read.
    pub smu: Result<SmuTable, Support>,
    /// Each memory module's SPD hub temperature registers, or why none
    /// can be read.
    pub dimms: Result<Vec<Option<[u8; 2]>>, Support>,
    /// Each of `windows::PATHS`' instances, `None` where Windows'
    /// counters could not be read.
    pub windows: Option<Vec<Vec<CounterValue>>>,
    /// Every sensor HWiNFO and AIDA64 share, none when neither runs.
    pub bridge: Vec<BridgeSensor>,
    /// Each paired Bluetooth device that reports its charge.
    pub batteries: Vec<BatterySample>,
}

impl Default for SystemReport {
    fn default() -> Self {
        Self {
            cpu: CpuId::default(),
            counters: None,
            sensors: Sensors::Missing(Support::Unsupported),
            memory: None,
            disks: Vec::new(),
            tcp: Ok(Vec::new()),
            tcp_before: Vec::new(),
            board: Err(Support::Unsupported),
            smu: Err(Support::Unsupported),
            dimms: Err(Support::Unsupported),
            windows: None,
            bridge: Vec::new(),
            batteries: Vec::new(),
        }
    }
}

pub struct SystemReader {
    requests: Sender<Option<u32>>,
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
    /// update behind instead of blocking it. `game` is the program in focus.
    pub fn update(&mut self, game: Option<u32>) {
        if let Some(report) = self.reports.try_iter().last() {
            self.latest = report;
        }
        // The thread only ends when this reader is dropped.
        let _ = self.requests.send(game);
    }

    pub fn report(&self) -> &SystemReport {
        &self.latest
    }
}

fn read(wanted: &Receiver<Option<u32>>, reports: &Sender<SystemReport>) {
    let cpu = cpu_id();
    let cpu_sensors = open_cpu_sensors(&cpu);
    let smu = Smu::open(&cpu);
    let mut query = CounterQuery::open(&[UTILITY, PERFORMANCE, FREQUENCY]);
    let mut windows_counters = CounterQuery::open(&windows::PATHS);
    let disks = Disk::all();
    let board = SuperIo::open();
    let dimms = Dimms::open();
    let batteries = Batteries::find();
    let mut previous: Option<(CpuRegisters, Instant)> = None;
    let (mut tcp, mut tcp_before, mut game) = (TcpStats::default(), Vec::new(), None);
    let mut process_list = Vec::new();
    loop {
        let sensors = match &cpu_sensors {
            Err(support) => Sensors::Missing(*support),
            Ok(source) => {
                let (now, at) = (source.read(), Instant::now());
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
        let tcp_now = game.map_or(Ok(Vec::new()), |game| tcp.read(game));
        let report = SystemReport {
            cpu: cpu.clone(),
            counters,
            sensors,
            memory: memory_sample(&mut process_list),
            disks: disks.iter().map(Disk::read).collect(),
            tcp_before: std::mem::replace(&mut tcp_before, tcp_now.clone().unwrap_or_default()),
            tcp: tcp_now,
            board: board
                .as_ref()
                .map(SuperIo::read)
                .map_err(|support| *support),
            dimms: dimms.as_ref().map(Dimms::read).map_err(|support| *support),
            smu: smu.as_ref().map(Smu::read).map_err(|support| *support),
            windows: windows_counters.as_mut().and_then(CounterQuery::collect),
            bridge: bridge::read(),
            batteries: batteries.read(),
        };
        if reports.send(report).is_err() {
            return;
        }
        let Ok(focus) = wanted.recv() else {
            return;
        };
        // Requests that came in while reading ask for the same report.
        game = wanted.try_iter().last().unwrap_or(focus);
    }
}

/// The maker's PawnIO module, or why there is none: the AMD module's answer
/// when neither maker matches.
fn open_cpu_sensors(cpu: &CpuId) -> Result<Box<dyn CpuSensors>, Support> {
    if cpu.is_intel() {
        return IntelSensors::open(cpu).map(|s| Box::new(s) as Box<dyn CpuSensors>);
    }
    AmdSensors::open(cpu).map(|s| Box::new(s) as Box<dyn CpuSensors>)
}
