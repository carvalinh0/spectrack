//! GPU readings from what the driver's library (NVML for NVIDIA, ADLX for
//! AMD, IGCL for Intel; the last two not checked on real hardware) and
//! Windows' GPU performance counters report. The platform reads the raw
//! values; this only converts them, so it is tested with recorded ones.

use crate::reading::{Component, Metric, Reading, Support, Value};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// One GPU as its driver library reports it, in the library's own units.
/// `None`, or an empty list, where the GPU or its driver does not offer it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuSample {
    pub name: String,
    pub temperature_c: Option<u32>,
    pub gpu_percent: Option<u32>,
    pub memory_controller_percent: Option<u32>,
    pub encoder_percent: Option<u32>,
    pub decoder_percent: Option<u32>,
    /// NVML samples PCIe traffic in KB/s, each direction apart.
    pub pcie_tx_kb_s: Option<u32>,
    pub pcie_rx_kb_s: Option<u32>,
    pub link: Option<PcieLink>,
    pub pcie_replays: Option<u32>,
    pub core_clock_mhz: Option<u32>,
    pub memory_clock_mhz: Option<u32>,
    pub memory_used_bytes: Option<u64>,
    pub memory_total_bytes: Option<u64>,
    pub power_mw: Option<u32>,
    pub power_limit_mw: Option<u32>,
    pub fan_percent: Vec<u32>,
    pub fan_rpm: Vec<u32>,
    pub limiters: Option<Limiters>,
    pub ecc_errors: Option<u64>,
    /// NVAPI's undocumented thermal sensors in 1/256 °C, as read; which
    /// one is what depends on the GPU's series (`nvapi_temperatures`).
    pub thermal_sensors: Vec<i32>,
    /// NVAPI's undocumented core voltage rail; ADLX gives it too.
    pub core_microvolts: Option<u64>,
    /// The hotspot when the driver's library gives it in °C (ADLX), so no
    /// NVAPI sensor has to be mapped.
    pub hotspot_c: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PcieLink {
    pub generation: u32,
    pub width: u32,
    pub max_generation: u32,
    pub max_width: u32,
}

/// What holds the clocks back right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limiters {
    pub power: bool,
    pub thermal: bool,
    pub idle: bool,
}

/// Bits of NVML's clock event reasons, from `nvml.h`.
const NVML_IDLE: u64 = 0x1;
const NVML_SW_POWER_CAP: u64 = 0x4;
const NVML_SW_THERMAL: u64 = 0x20;
const NVML_HW_THERMAL: u64 = 0x40;
const NVML_HW_POWER_BRAKE: u64 = 0x80;

impl Limiters {
    pub fn from_nvml(reasons: u64) -> Self {
        Self {
            power: reasons & (NVML_SW_POWER_CAP | NVML_HW_POWER_BRAKE) != 0,
            thermal: reasons & (NVML_SW_THERMAL | NVML_HW_THERMAL) != 0,
            idle: reasons & NVML_IDLE != 0,
        }
    }

    fn labels(self) -> Vec<&'static str> {
        let labels: Vec<&'static str> = [
            (self.power, "limiter.power"),
            (self.thermal, "limiter.thermal"),
            (self.idle, "limiter.idle"),
        ]
        .into_iter()
        .filter_map(|(on, label)| on.then_some(label))
        .collect();
        if labels.is_empty() {
            vec!["limiter.none"]
        } else {
            labels
        }
    }
}

/// One instance of a Windows performance counter.
#[derive(Clone, Debug, PartialEq)]
pub struct CounterValue {
    pub instance: String,
    pub value: f64,
}

/// Every instance of Windows' GPU counters. They are read from the system's
/// lists, by process id, without opening the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuCounters {
    /// "GPU Engine\Utilization Percentage", instances such as
    /// `pid_1234_luid_0x00000000_0x0000D1E5_phys_0_eng_0_engtype_3D`.
    pub engines: Vec<CounterValue>,
    /// "GPU Process Memory\Dedicated Usage" in bytes, instances such as
    /// `pid_1234_luid_0x00000000_0x0000D1E5_phys_0`.
    pub dedicated: Vec<CounterValue>,
    /// "GPU Process Memory\Shared Usage" in bytes.
    pub shared: Vec<CounterValue>,
}

/// What to read for one GPU.
pub struct GpuInput<'a> {
    pub sample: &'a GpuSample,
    pub counters: Option<&'a GpuCounters>,
    /// The adapter's LUID as counter instances spell it,
    /// `0x00000000_0x0000D1E5`; `None` when no adapter matched the GPU.
    pub luid: Option<&'a str>,
    /// The process id of the program in focus.
    pub game: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Engine {
    ThreeD,
    Compute,
    Copy,
    Decode,
    Encode,
}

const ENGINES: [(Engine, Metric, Metric); 5] = [
    (Engine::ThreeD, Metric::Engine3d, Metric::GameEngine3d),
    (
        Engine::Compute,
        Metric::EngineCompute,
        Metric::GameEngineCompute,
    ),
    (Engine::Copy, Metric::EngineCopy, Metric::GameEngineCopy),
    (
        Engine::Decode,
        Metric::EngineDecode,
        Metric::GameEngineDecode,
    ),
    (
        Engine::Encode,
        Metric::EngineEncode,
        Metric::GameEngineEncode,
    ),
];

/// Data rate of one PCIe lane in one direction, in GB/s, by generation:
/// the transfer rate after line encoding (8b/10b up to Gen 2, 128b/130b
/// for Gen 3 to 5, FLIT for Gen 6), per the PCI-SIG specifications.
const LANE_GB_S: [f64; 6] = [0.25, 0.5, 0.985, 1.969, 3.938, 7.563];

/// What Intel's IGCL counts up between reads, in its own units: a
/// timestamp, the energy the GPU used and the time it was busy, all from
/// some start. Not checked on real hardware.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IgclCounters {
    pub seconds: Option<f64>,
    pub energy_joules: Option<f64>,
    pub busy_seconds: Option<f64>,
}

/// One IGCL telemetry value: a union of 8 bytes whose type comes apart,
/// as `ctl_data_type_t` numbers it (signed and unsigned 8 to 64 bits, then
/// float and double). Unsupported, text and unknown types give nothing.
pub fn igcl_value(supported: bool, data_type: u32, raw: u64) -> Option<f64> {
    if !supported {
        return None;
    }
    let value = match data_type {
        0 => f64::from(raw as u8 as i8),
        1 => f64::from(raw as u8),
        2 => f64::from(raw as u16 as i16),
        3 => f64::from(raw as u16),
        4 => f64::from(raw as u32 as i32),
        5 => f64::from(raw as u32),
        6 => raw as i64 as f64,
        7 => raw as f64,
        8 => f64::from(f32::from_bits(raw as u32)),
        9 => f64::from_bits(raw),
        _ => return None,
    };
    Some(value)
}

/// Power in mW and usage in percent between two reads: each counter's
/// delta over the timestamp's, as `igcl_api.h` documents. A counter that
/// went back gives nothing.
pub fn igcl_rates(before: &IgclCounters, now: &IgclCounters) -> (Option<u32>, Option<u32>) {
    let elapsed = now
        .seconds
        .zip(before.seconds)
        .map(|(now, before)| now - before)
        .filter(|&seconds| seconds > 0.0);
    let rate = |now: Option<f64>, before: Option<f64>| {
        Some((now? - before?) / elapsed?).filter(|&rate| rate >= 0.0)
    };
    let watts = rate(now.energy_joules, before.energy_joules);
    let busy = rate(now.busy_seconds, before.busy_seconds);
    (
        watts.map(|w| (w * 1000.0).round() as u32),
        busy.map(|b| (b * 100.0).round().min(100.0) as u32),
    )
}

/// The name to show; NVML prefixes every GeForce with the maker.
pub fn display_name(name: &str) -> String {
    name.strip_prefix("NVIDIA ").unwrap_or(name).to_string()
}

pub fn readings(component: Component, input: &GpuInput) -> Vec<Reading> {
    let mut readings = device_readings(component, input.sample, input.game_memory());
    readings.extend(link_readings(component, input.sample));
    readings.extend(counter_readings(component, input));
    readings
}

impl GpuInput<'_> {
    fn counters_here(&self) -> Option<(&GpuCounters, &str)> {
        Some((self.counters?, self.luid?))
    }

    /// The game's dedicated VRAM in GB, for the share of the VRAM bar.
    fn game_memory(&self) -> Option<f32> {
        let (counters, luid) = self.counters_here()?;
        process_memory(&counters.dedicated, luid, self.game?)
    }
}

fn reading(component: Component, metric: Metric, value: Option<Value>) -> Reading {
    Reading {
        component,
        metric,
        support: if value.is_some() {
            Support::Yes
        } else {
            Support::Unsupported
        },
        value,
        history: Vec::new(),
    }
}

fn number(component: Component, metric: Metric, value: Option<f64>) -> Reading {
    reading(component, metric, value.map(|v| Value::Number(v as f32)))
}

fn list(component: Component, metric: Metric, values: &[u32]) -> Reading {
    let value =
        (!values.is_empty()).then(|| Value::List(values.iter().map(|&v| v as f32).collect()));
    reading(component, metric, value)
}

fn device_readings(component: Component, s: &GpuSample, game_gb: Option<f32>) -> Vec<Reading> {
    let n = |metric, value: Option<u32>| number(component, metric, value.map(f64::from));
    let (nvapi_hotspot, junction) = nvapi_temperatures(&s.name, &s.thermal_sensors);
    let hotspot = s.hotspot_c.or(nvapi_hotspot);
    let memory = s
        .memory_used_bytes
        .zip(s.memory_total_bytes)
        .map(|(used, total)| Value::Ratio {
            used: (used as f64 / GIB) as f32,
            total: (total as f64 / GIB) as f32,
            part: game_gb,
        });
    let power = s.power_mw.map(|mw| f64::from(mw) / 1000.0);
    let limit = s
        .power_mw
        .zip(s.power_limit_mw.filter(|&limit| limit > 0))
        .map(|(mw, limit)| f64::from(mw) * 100.0 / f64::from(limit));
    vec![
        n(Metric::Usage, s.gpu_percent),
        n(Metric::Temperature, s.temperature_c),
        reading(component, Metric::Memory, memory),
        n(Metric::MemoryControllerUsage, s.memory_controller_percent),
        n(Metric::EncoderUsage, s.encoder_percent),
        n(Metric::DecoderUsage, s.decoder_percent),
        n(Metric::CoreClock, s.core_clock_mhz),
        n(Metric::MemoryClock, s.memory_clock_mhz),
        number(component, Metric::Power, power),
        number(component, Metric::PowerLimit, limit),
        list(component, Metric::FanSpeed, &s.fan_percent),
        list(component, Metric::FanRpm, &s.fan_rpm),
        reading(
            component,
            Metric::Limiters,
            s.limiters.map(|l| Value::Labels(l.labels())),
        ),
        number(component, Metric::EccErrors, s.ecc_errors.map(|e| e as f64)),
        celsius(component, Metric::Hotspot, hotspot),
        celsius(component, Metric::MemoryJunction, junction),
        number(
            component,
            Metric::CoreVoltage,
            s.core_microvolts
                .filter(|&uv| uv > 0)
                .map(|uv| uv as f64 / 1e6),
        ),
    ]
}

fn celsius(component: Component, metric: Metric, value: Option<f32>) -> Reading {
    reading(component, metric, value.map(Value::Number))
}

/// The hotspot and the memory junction in °C, from NVAPI's thermal sensors
/// as LibreHardwareMonitor maps them: the hotspot is sensor 1, except on the
/// RTX 50 series, whose driver no longer reports it; the memory junction is
/// sensor 2 on the RTX 50, 7 on the RTX 40 and 9 before. Unverified beyond
/// the RTX 4070 SUPER; a sensor that reads 0 or less is missing.
pub fn nvapi_temperatures(name: &str, sensors: &[i32]) -> (Option<f32>, Option<f32>) {
    let rtx_50 = name.contains("Blackwell") || geforce_series(name, 5000);
    let junction = match () {
        _ if rtx_50 => 2,
        _ if name.contains("Ada") || geforce_series(name, 4000) => 7,
        _ => 9,
    };
    let at = |index: usize| {
        let raw = *sensors.get(index)?;
        (raw > 0).then(|| raw as f32 / 256.0)
    };
    ((!rtx_50).then(|| at(1)).flatten(), at(junction))
}

/// A GeForce model of the series whose numbers start at `thousand`, such as
/// 4050 to 4090: "Quadro RTX 4000" is a Turing card of the same digits.
fn geforce_series(name: &str, thousand: u32) -> bool {
    let model = name.find("RTX ").and_then(|at| {
        let digits = name[at + 4..]
            .split(|ch: char| !ch.is_ascii_digit())
            .next()?;
        digits.parse::<u32>().ok()
    });
    model.is_some_and(|model| (thousand + 50..thousand + 100).contains(&model))
}

fn link_readings(component: Component, s: &GpuSample) -> Vec<Reading> {
    let traffic = s.pcie_tx_kb_s.zip(s.pcie_rx_kb_s);
    let usage = traffic.zip(s.link).and_then(|((tx, rx), link)| {
        let lane = LANE_GB_S.get(link.max_generation.checked_sub(1)? as usize)?;
        let capacity_kb_s = lane * f64::from(link.max_width) * 1e6;
        (capacity_kb_s > 0.0).then(|| f64::from(tx.max(rx)) * 100.0 / capacity_kb_s)
    });
    let link = s.link.map(|l| {
        Value::Text(format!(
            "Gen{}x{} / Gen{}x{}",
            l.generation, l.width, l.max_generation, l.max_width
        ))
    });
    vec![
        number(component, Metric::BusUsage, usage),
        number(
            component,
            Metric::BusThroughput,
            traffic.map(|(tx, rx)| (f64::from(tx) + f64::from(rx)) / 1000.0),
        ),
        reading(component, Metric::PcieLink, link),
        number(
            component,
            Metric::PcieReplays,
            s.pcie_replays.map(f64::from),
        ),
    ]
}

/// Engine usage, total and of the game, and the game's spill to system
/// memory. Without a game in focus those are supported but empty.
fn counter_readings(component: Component, input: &GpuInput) -> Vec<Reading> {
    let here = input.counters_here();
    let unsupported = |metric| Reading {
        support: Support::Unsupported,
        ..reading(component, metric, None)
    };
    let game_value = |metric, value: Option<f64>| Reading {
        support: Support::Yes,
        ..number(component, metric, value)
    };
    let mut readings = Vec::new();
    for (engine, total, game) in ENGINES {
        readings.push(match here {
            Some((counters, luid)) => number(
                component,
                total,
                Some(engine_usage(&counters.engines, luid, engine, None)),
            ),
            None => unsupported(total),
        });
        readings.push(match here {
            Some((counters, luid)) => game_value(
                game,
                input
                    .game
                    .map(|pid| engine_usage(&counters.engines, luid, engine, Some(pid))),
            ),
            None => unsupported(game),
        });
    }
    let shared = here.and_then(|(counters, luid)| {
        input
            .game
            .map(|pid| process_memory(&counters.shared, luid, pid).unwrap_or(0.0))
    });
    readings.push(match here {
        Some(_) => game_value(Metric::GameSharedMemory, shared.map(f64::from)),
        None => unsupported(Metric::GameSharedMemory),
    });
    readings
}

/// What a counter instance name says.
struct Instance<'a> {
    pid: u32,
    luid: &'a str,
    /// `_phys_0_eng_3` and the engine type, for engine instances.
    engine: Option<(&'a str, &'a str)>,
}

/// `0x00000000_0x0000D1E5`: two 32-bit halves in fixed-width hex.
const LUID_LENGTH: usize = 21;

fn parse(instance: &str) -> Option<Instance<'_>> {
    let (pid, rest) = instance.strip_prefix("pid_")?.split_once("_luid_")?;
    let luid = rest.get(..LUID_LENGTH)?;
    Some(Instance {
        pid: pid.parse().ok()?,
        luid,
        engine: rest[LUID_LENGTH..].split_once("_engtype_"),
    })
}

/// NVIDIA's driver names some compute engines `Compute_0`, `Compute_1`.
fn engine_of(engine_type: &str) -> Option<Engine> {
    match engine_type {
        "3D" => Some(Engine::ThreeD),
        "Copy" => Some(Engine::Copy),
        "VideoDecode" => Some(Engine::Decode),
        "VideoEncode" => Some(Engine::Encode),
        other if other.starts_with("Compute") => Some(Engine::Compute),
        _ => None,
    }
}

/// Like Task Manager: each engine's usage summed over the processes, then
/// the busiest engine of the type. `pid` keeps one process only.
fn engine_usage(counters: &[CounterValue], luid: &str, engine: Engine, pid: Option<u32>) -> f64 {
    let mut per_engine: Vec<(&str, f64)> = Vec::new();
    let matching = counters.iter().filter_map(|counter| {
        let instance = parse(&counter.instance)?;
        let (key, kind) = instance.engine?;
        let wanted = instance.luid == luid
            && pid.is_none_or(|pid| pid == instance.pid)
            && engine_of(kind) == Some(engine);
        wanted.then_some((key, counter.value))
    });
    for (key, value) in matching {
        match per_engine.iter_mut().find(|(k, _)| *k == key) {
            Some((_, sum)) => *sum += value,
            None => per_engine.push((key, value)),
        }
    }
    per_engine
        .iter()
        .map(|&(_, sum)| sum)
        .fold(0.0, f64::max)
        .min(100.0)
}

/// A process's memory on one adapter in GB, or `None` when it has none.
fn process_memory(counters: &[CounterValue], luid: &str, pid: u32) -> Option<f32> {
    let bytes: Vec<f64> = counters
        .iter()
        .filter(|counter| {
            parse(&counter.instance)
                .is_some_and(|i| i.luid == luid && i.pid == pid && i.engine.is_none())
        })
        .map(|counter| counter.value)
        .collect();
    (!bytes.is_empty()).then(|| (bytes.iter().sum::<f64>() / GIB) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GPU: Component = Component::first(crate::reading::Kind::Gpu);
    const LUID: &str = "0x00000000_0x0000D1E5";
    const OTHER_LUID: &str = "0x00000000_0x0000A001";
    const GAME: u32 = 4242;

    /// Values as NVML gave them for the RTX 4070 SUPER under load.
    fn sample() -> GpuSample {
        GpuSample {
            name: "NVIDIA GeForce RTX 4070 SUPER".into(),
            temperature_c: Some(64),
            gpu_percent: Some(97),
            memory_controller_percent: Some(58),
            encoder_percent: Some(0),
            decoder_percent: Some(3),
            pcie_tx_kb_s: Some(1_575_000),
            pcie_rx_kb_s: Some(420_000),
            link: Some(PcieLink {
                generation: 4,
                width: 16,
                max_generation: 4,
                max_width: 16,
            }),
            pcie_replays: Some(0),
            core_clock_mhz: Some(2745),
            memory_clock_mhz: Some(10501),
            memory_used_bytes: Some(9 * 1024 * 1024 * 1024),
            memory_total_bytes: Some(12 * 1024 * 1024 * 1024),
            power_mw: Some(198_500),
            power_limit_mw: Some(220_000),
            fan_percent: vec![55, 56],
            fan_rpm: vec![1480, 1510],
            limiters: Some(Limiters::from_nvml(NVML_SW_POWER_CAP)),
            ecc_errors: None,
            // Recorded on the RTX 4070 SUPER at idle, 2026-12-14.
            thermal_sensors: vec![12967, 15592, 14352, 13944, 13800, 15592, 13312, 14848],
            core_microvolts: Some(925_000),
            hotspot_c: None,
        }
    }

    fn engine(pid: u32, luid: &str, eng: u32, kind: &str, value: f64) -> CounterValue {
        CounterValue {
            instance: format!("pid_{pid}_luid_{luid}_phys_0_eng_{eng}_engtype_{kind}"),
            value,
        }
    }

    fn memory(pid: u32, luid: &str, gib: f64) -> CounterValue {
        CounterValue {
            instance: format!("pid_{pid}_luid_{luid}_phys_0"),
            value: gib * GIB,
        }
    }

    fn counters() -> GpuCounters {
        GpuCounters {
            engines: vec![
                engine(GAME, LUID, 0, "3D", 70.0),
                engine(1000, LUID, 0, "3D", 15.0),
                // A second 3D engine, less busy: the busiest one counts.
                engine(GAME, LUID, 5, "3D", 30.0),
                // Another adapter and another engine type are left out.
                engine(GAME, OTHER_LUID, 0, "3D", 99.0),
                engine(GAME, LUID, 1, "Copy", 12.0),
                engine(1000, LUID, 2, "Compute_0", 8.0),
                engine(GAME, LUID, 3, "VideoDecode", 4.0),
            ],
            dedicated: vec![
                memory(GAME, LUID, 6.5),
                memory(1000, LUID, 1.0),
                memory(GAME, OTHER_LUID, 3.0),
            ],
            shared: vec![memory(GAME, LUID, 0.75), memory(GAME, OTHER_LUID, 2.0)],
        }
    }

    fn value_of(readings: &[Reading], metric: Metric) -> Option<Value> {
        readings
            .iter()
            .find(|r| r.metric == metric)
            .unwrap_or_else(|| panic!("no {metric:?}"))
            .value
            .clone()
    }

    fn number_of(readings: &[Reading], metric: Metric) -> f32 {
        match value_of(readings, metric) {
            Some(Value::Number(n)) => n,
            other => panic!("{metric:?} is {other:?}"),
        }
    }

    fn all() -> Vec<Reading> {
        let (sample, counters) = (sample(), counters());
        readings(
            GPU,
            &GpuInput {
                sample: &sample,
                counters: Some(&counters),
                luid: Some(LUID),
                game: Some(GAME),
            },
        )
    }

    #[test]
    fn converts_nvml_units() {
        let r = all();
        assert_eq!(number_of(&r, Metric::Usage), 97.0);
        assert_eq!(number_of(&r, Metric::Power), 198.5);
        assert!((number_of(&r, Metric::PowerLimit) - 90.227).abs() < 0.01);
        assert_eq!(number_of(&r, Metric::BusThroughput), 1995.0);
        // 1575 MB/s of 31.5 GB/s, Gen 4 x16 in one direction.
        assert!((number_of(&r, Metric::BusUsage) - 5.0).abs() < 0.01);
        assert_eq!(
            value_of(&r, Metric::PcieLink),
            Some(Value::Text("Gen4x16 / Gen4x16".into()))
        );
        assert_eq!(
            value_of(&r, Metric::FanRpm),
            Some(Value::List(vec![1480.0, 1510.0]))
        );
        assert_eq!(
            value_of(&r, Metric::Limiters),
            Some(Value::Labels(vec!["limiter.power"]))
        );
    }

    #[test]
    fn converts_nvapi_units() {
        let r = all();
        assert_eq!(number_of(&r, Metric::Hotspot), 60.906_25);
        assert_eq!(number_of(&r, Metric::MemoryJunction), 58.0);
        assert!((number_of(&r, Metric::CoreVoltage) - 0.925).abs() < 1e-6);
    }

    #[test]
    fn igcl_power_and_usage_come_from_counter_deltas() {
        let before = IgclCounters {
            seconds: Some(10.0),
            energy_joules: Some(100.0),
            busy_seconds: Some(2.0),
        };
        let now = IgclCounters {
            seconds: Some(10.5),
            energy_joules: Some(150.0),
            busy_seconds: Some(2.25),
        };
        assert_eq!(igcl_rates(&before, &now), (Some(100_000), Some(50)));
        // A counter that went back, such as after a driver reset, and a
        // repeated timestamp give nothing.
        let reset = IgclCounters {
            energy_joules: Some(1.0),
            ..now
        };
        assert_eq!(igcl_rates(&before, &reset), (None, Some(50)));
        assert_eq!(igcl_rates(&now, &now), (None, None));
    }

    #[test]
    fn igcl_values_follow_their_data_type() {
        assert_eq!(igcl_value(true, 9, 61.5f64.to_bits()), Some(61.5));
        assert_eq!(igcl_value(true, 8, u64::from(2.5f32.to_bits())), Some(2.5));
        assert_eq!(igcl_value(true, 5, 0xFFFF_FFFF_0000_0BB8), Some(3000.0));
        assert_eq!(igcl_value(true, 4, 0xFFFF_FFFF), Some(-1.0));
        assert_eq!(igcl_value(true, 1, 0x1FF), Some(255.0));
        assert_eq!(igcl_value(false, 9, 61.5f64.to_bits()), None);
        // Text and unknown types are not numbers.
        assert_eq!(igcl_value(true, 10, 0), None);
    }

    /// ADLX gives the hotspot in °C itself; not checked on real hardware.
    #[test]
    fn a_library_hotspot_needs_no_nvapi_sensors() {
        let s = GpuSample {
            name: "AMD Radeon RX 7800 XT".into(),
            hotspot_c: Some(71.5),
            thermal_sensors: Vec::new(),
            ..sample()
        };
        let r = readings(
            GPU,
            &GpuInput {
                sample: &s,
                counters: None,
                luid: None,
                game: None,
            },
        );
        assert_eq!(number_of(&r, Metric::Hotspot), 71.5);
        assert_eq!(value_of(&r, Metric::MemoryJunction), None);
    }

    #[test]
    fn the_memory_junction_sensor_depends_on_the_series() {
        let mut sensors = vec![0; 10];
        sensors[1] = 80 * 256;
        sensors[2] = 60 * 256;
        sensors[7] = 70 * 256;
        sensors[9] = 90 * 256;
        let of = |name: &str| nvapi_temperatures(name, &sensors);
        assert_eq!(
            of("NVIDIA GeForce RTX 4070 SUPER"),
            (Some(80.0), Some(70.0))
        );
        assert_eq!(of("NVIDIA GeForce RTX 3080"), (Some(80.0), Some(90.0)));
        // The RTX 50 series reports no hotspot.
        assert_eq!(of("NVIDIA GeForce RTX 5080"), (None, Some(60.0)));
        // Workstation names: Turing "RTX 5000" and "RTX 4000" are not the
        // RTX 50 or RTX 40; the Ada and Blackwell ones say so.
        assert_eq!(of("Quadro RTX 5000"), (Some(80.0), Some(90.0)));
        assert_eq!(of("Quadro RTX 4000"), (Some(80.0), Some(90.0)));
        assert_eq!(
            of("NVIDIA RTX 4000 Ada Generation"),
            (Some(80.0), Some(70.0))
        );
        assert_eq!(of("NVIDIA RTX PRO 6000 Blackwell"), (None, Some(60.0)));
        assert_eq!(
            nvapi_temperatures("NVIDIA GeForce RTX 3080", &[]),
            (None, None)
        );
    }

    #[test]
    fn vram_is_in_gib_with_the_game_share_from_its_adapter() {
        assert_eq!(
            value_of(&all(), Metric::Memory),
            Some(Value::Ratio {
                used: 9.0,
                total: 12.0,
                part: Some(6.5)
            })
        );
    }

    #[test]
    fn what_nvml_lacks_is_unsupported() {
        let r = all();
        let ecc = r.iter().find(|r| r.metric == Metric::EccErrors).unwrap();
        assert_eq!((ecc.support, &ecc.value), (Support::Unsupported, &None));
        let empty = GpuSample::default();
        let r = readings(
            GPU,
            &GpuInput {
                sample: &empty,
                counters: None,
                luid: None,
                game: None,
            },
        );
        assert!(r.iter().all(|r| r.support == Support::Unsupported));
    }

    #[test]
    fn engines_take_the_busiest_engine_of_the_adapter() {
        let r = all();
        assert_eq!(number_of(&r, Metric::Engine3d), 85.0);
        assert_eq!(number_of(&r, Metric::GameEngine3d), 70.0);
        assert_eq!(number_of(&r, Metric::EngineCompute), 8.0);
        assert_eq!(number_of(&r, Metric::GameEngineCompute), 0.0);
        assert_eq!(number_of(&r, Metric::EngineCopy), 12.0);
        assert_eq!(number_of(&r, Metric::EngineDecode), 4.0);
        assert_eq!(number_of(&r, Metric::EngineEncode), 0.0);
        assert_eq!(number_of(&r, Metric::GameSharedMemory), 0.75);
    }

    #[test]
    fn without_a_game_its_metrics_stay_supported_but_empty() {
        let (sample, counters) = (sample(), counters());
        let r = readings(
            GPU,
            &GpuInput {
                sample: &sample,
                counters: Some(&counters),
                luid: Some(LUID),
                game: None,
            },
        );
        let game = r.iter().find(|r| r.metric == Metric::GameEngine3d).unwrap();
        assert_eq!((game.support, &game.value), (Support::Yes, &None));
        assert_eq!(number_of(&r, Metric::Engine3d), 85.0);
    }

    #[test]
    fn limiters_follow_nvml_reasons() {
        assert_eq!(Limiters::from_nvml(0).labels(), ["limiter.none"]);
        assert_eq!(
            Limiters::from_nvml(NVML_IDLE | NVML_HW_THERMAL | NVML_HW_POWER_BRAKE).labels(),
            ["limiter.power", "limiter.thermal", "limiter.idle"]
        );
        // Sync boost and the like are not shown.
        assert_eq!(Limiters::from_nvml(0x10).labels(), ["limiter.none"]);
    }

    #[test]
    fn the_maker_prefix_is_dropped() {
        assert_eq!(
            display_name("NVIDIA GeForce RTX 4070 SUPER"),
            "GeForce RTX 4070 SUPER"
        );
        assert_eq!(display_name("Quadro"), "Quadro");
    }
}
