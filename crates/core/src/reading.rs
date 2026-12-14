//! One reading of every metric, as the sensors deliver it. A metric the
//! machine cannot provide says why, so the menu can disable it instead of
//! showing an empty row.

/// What a component is; `index` tells apart several of the same kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Frames,
    Cpu,
    Gpu,
    Memory,
    /// A storage drive, one per disk Windows numbers.
    Disk,
    /// The game's network traffic and its TCP connection.
    Network,
    /// What the kernel's trace tells about drivers.
    Kernel,
    /// The motherboard's Super I/O chip.
    Board,
    /// A fixed set of Windows' own performance counters.
    Windows,
    /// A wireless device that reports its charge over Bluetooth.
    Battery,
    /// A sensor HWiNFO or AIDA64 reads; `index` is its place in
    /// `Layout::bridge`.
    Bridge,
    /// The program in focus; its detected name is the block's name.
    Program,
    /// Spectrack itself.
    Spectrack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Component {
    pub kind: Kind,
    pub index: u16,
}

impl Component {
    pub const fn first(kind: Kind) -> Self {
        Self { kind, index: 0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Metric {
    Fps,
    /// Frames shown per second with frame generation, generated ones
    /// included. Shown apart because generated frames do not make the game
    /// respond faster.
    FrameGeneration,
    FrameTime,
    Low1,
    Low01,
    /// From the start of a frame on the CPU until it is on the screen.
    DisplayLatency,
    /// From a mouse click until the frame that answers it is on the screen.
    ClickLatency,
    /// NVIDIA Reflex's own measure, only in games that send its markers.
    PcLatency,
    /// How long the GPU worked on each frame.
    GpuBusy,
    /// How frames reach the screen, such as "Hardware: Independent Flip",
    /// as `Value::Text`.
    PresentMode,
    /// Frames that never reached the screen in the lows' window.
    DroppedFrames,
    Usage,
    Temperature,
    /// Used and total memory; for a GPU, `part` is the game's share.
    Memory,
    /// Usage of each hardware thread in percent, as `Value::List`.
    ThreadUsage,
    /// The file name of the program's executable, as `Value::Text`.
    Executable,
    /// The version in the executable's file, read without opening the
    /// process, as `Value::Text`.
    FileVersion,
    /// Such as "D3D12", as `Value::Text`.
    GraphicsApi,
    /// How busy the memory controller is, in percent ("FB" in Afterburner).
    MemoryControllerUsage,
    EncoderUsage,
    DecoderUsage,
    /// PCIe traffic in the busier direction over what the link carries at
    /// its maximum generation and width, in percent.
    BusUsage,
    /// PCIe traffic both ways, in MB/s.
    BusThroughput,
    /// In MHz.
    CoreClock,
    /// In MHz, as the driver reports it.
    MemoryClock,
    /// Board power in watts.
    Power,
    /// Board power over the enforced limit, in percent.
    PowerLimit,
    /// Each fan in percent, as `Value::List`.
    FanSpeed,
    /// Each fan in RPM, as `Value::List`.
    FanRpm,
    /// What holds the clocks back, as `Value::Labels`.
    Limiters,
    /// Current and maximum generation and width, as `Value::Text`.
    PcieLink,
    /// PCIe packets sent again since the driver started.
    PcieReplays,
    /// Memory errors since the driver started; GeForce cards report none.
    EccErrors,
    /// The hottest point of the GPU die, in °C (NVAPI, undocumented).
    Hotspot,
    /// The hottest point of the VRAM, in °C (NVAPI, undocumented).
    MemoryJunction,
    /// The GPU core's voltage, in volts (NVAPI, undocumented).
    CoreVoltage,
    /// A Ryzen's package power tracking, in watts (SMU table).
    Ppt,
    /// A Ryzen's thermal design current, in amperes (SMU table).
    Tdc,
    /// A Ryzen's electrical design current, in amperes (SMU table).
    Edc,
    /// The Infinity Fabric's clock (FCLK), in MHz (SMU table).
    FabricClock,
    /// The memory controller's clock (UCLK), in MHz (SMU table).
    UncoreClock,
    /// Busiest engine of each type, every process summed, in percent.
    Engine3d,
    EngineCompute,
    EngineCopy,
    EngineDecode,
    EngineEncode,
    /// The same, only the program in focus.
    GameEngine3d,
    GameEngineCompute,
    GameEngineCopy,
    GameEngineDecode,
    GameEngineEncode,
    /// System memory the program in focus uses as video memory, in GB:
    /// what no longer fit in VRAM.
    GameSharedMemory,
    /// Each CCD's temperature, as `Value::List`; one die per CCD.
    CcdTemperature,
    /// Memory promised to processes over what RAM and the paging file can
    /// hold, in GB, as `Value::Ratio`.
    CommitCharge,
    /// Memory committed to the program in focus alone, in GB.
    GameMemory,
    /// Page faults of the program in focus that had to read the disk, per
    /// second.
    GameHardFaults,
    /// The program in focus's reads and writes on a disk, in MB/s.
    GameDiskRead,
    GameDiskWrite,
    /// A disk's mean time to complete a transfer, every program's, in ms.
    DiskResponse,
    /// The program in focus's network traffic, in KB/s.
    GameSent,
    GameReceived,
    /// Round trip of the game's busiest TCP connection, in ms.
    Ping,
    /// How much that round trip varies, in ms.
    Jitter,
    /// Segments that connection sent again, in percent of those sent.
    PacketLoss,
    /// The longest deferred procedure call of the interval, in µs.
    DpcLatency,
    /// The driver it belongs to, as `Value::Text`.
    DpcDriver,
    /// The longest interrupt routine of the interval, in µs.
    IsrLatency,
    IsrDriver,
    /// Each connected probe of the motherboard, in °C, as `Value::List`.
    BoardTemperatures,
    /// Each DDR5 module's SPD hub, in °C, as `Value::List`.
    DimmTemperatures,
    /// Thread switches per second, every processor.
    ContextSwitches,
    /// Threads ready to run that wait for a processor.
    ProcessorQueue,
    /// Processor time in deferred procedure calls, in percent.
    DpcTime,
    /// Processor time in interrupt routines, in percent.
    InterruptTime,
    /// Pages read from or written to disk per second, every program's.
    PagingRate,
    /// Memory cached on the standby lists, in GB: what the system can
    /// hand to a game without paging.
    StandbyMemory,
    /// A wireless device's charge, in percent.
    Battery,
    /// What a bridged sensor shows, with the unit its source gives, as
    /// `Value::Text`.
    Bridge,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f32),
    Ratio {
        used: f32,
        total: f32,
        part: Option<f32>,
    },
    /// One value per part of a component, such as each CPU thread.
    List(Vec<f32>),
    Text(String),
    /// Locale keys the screen translates, such as `limiter.power`.
    Labels(Vec<&'static str>),
}

/// Whether a metric can be read here, and if not, what is missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    Yes,
    /// The hardware or its driver does not offer it.
    Unsupported,
    NeedsAdmin,
    /// Needs administrator rights and the PawnIO driver.
    NeedsPawnIo,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub component: Component,
    pub metric: Metric,
    pub support: Support,
    /// `None` when a supported sensor failed this time: shown as `—`.
    pub value: Option<Value>,
    /// Recent values, oldest first, for graphs.
    pub history: Vec<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// Detected names, such as "GeForce RTX 4070 SUPER".
    pub names: Vec<(Component, String)>,
    pub readings: Vec<Reading>,
}

impl Snapshot {
    /// A metric with no reading is unsupported: the platform did not find it.
    pub fn reading(&self, component: Component, metric: Metric) -> Option<&Reading> {
        self.readings
            .iter()
            .find(|r| r.component == component && r.metric == metric)
    }

    pub fn support(&self, component: Component, metric: Metric) -> Support {
        self.reading(component, metric)
            .map_or(Support::Unsupported, |r| r.support)
    }

    /// Each component with a reading, once, in the order first read.
    pub fn components(&self) -> Vec<Component> {
        let mut components: Vec<Component> = Vec::new();
        for reading in &self.readings {
            if !components.contains(&reading.component) {
                components.push(reading.component);
            }
        }
        components
    }

    pub fn name(&self, component: Component) -> Option<&str> {
        self.names
            .iter()
            .find(|(c, _)| *c == component)
            .map(|(_, name)| name.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GPU: Component = Component::first(Kind::Gpu);

    fn reading(metric: Metric, support: Support) -> Reading {
        Reading {
            component: GPU,
            metric,
            support,
            value: None,
            history: Vec::new(),
        }
    }

    #[test]
    fn a_metric_without_reading_is_unsupported() {
        let snapshot = Snapshot {
            names: vec![(GPU, "GeForce RTX 4070 SUPER".into())],
            readings: vec![
                reading(Metric::Usage, Support::Yes),
                reading(Metric::Temperature, Support::NeedsAdmin),
            ],
        };
        assert_eq!(snapshot.support(GPU, Metric::Usage), Support::Yes);
        assert_eq!(
            snapshot.support(GPU, Metric::Temperature),
            Support::NeedsAdmin
        );
        assert_eq!(snapshot.support(GPU, Metric::Memory), Support::Unsupported);
        let cpu = Component::first(Kind::Cpu);
        assert_eq!(snapshot.support(cpu, Metric::Usage), Support::Unsupported);
        assert_eq!(snapshot.name(GPU), Some("GeForce RTX 4070 SUPER"));
        assert_eq!(snapshot.name(cpu), None);
    }

    #[test]
    fn components_are_listed_once_in_reading_order() {
        let second = Component {
            kind: Kind::Gpu,
            index: 1,
        };
        let on = |component| Reading {
            component,
            ..reading(Metric::Usage, Support::Yes)
        };
        let snapshot = Snapshot {
            names: Vec::new(),
            readings: vec![on(GPU), on(second), on(GPU)],
        };
        assert_eq!(snapshot.components(), [GPU, second]);
    }
}
