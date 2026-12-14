//! CPU readings. Windows' processor counters give usage and an estimate of
//! each thread's clock; PawnIO's official AMDFamily17 and IntelMSR modules
//! give the raw registers for temperatures, package power and effective
//! clocks (Intel not checked on real hardware). The
//! platform reads the raw values; this only decodes them, so it is tested
//! with recorded ones.
//!
//! The register layouts follow Linux's `k10temp` driver and
//! LibreHardwareMonitor's `Amd17Cpu.cs`, which agree on them (checked
//! 2026-12-14).

use crate::gpu::CounterValue;
use crate::reading::{Component, Metric, Reading, Support, Value};

/// SMN address of the reported temperature control (Tctl), every Zen.
pub const TCTL_REGISTER: u32 = 0x0005_9800;
/// RAPL energy unit, package energy counter, and the read-only copies of
/// MPERF and APERF, from AMD's Processor Programming Reference.
pub const MSR_POWER_UNIT: u32 = 0xC001_0299;
pub const MSR_PACKAGE_ENERGY: u32 = 0xC001_029B;
pub const MSR_MPERF: u32 = 0xC000_00E7;
pub const MSR_APERF: u32 = 0xC000_00E8;

/// The same on Intel, read through PawnIO's IntelMSR module, which allows
/// these addresses (Intel SDM, volume 4).
pub const INTEL_MSR_MPERF: u32 = 0xE7;
pub const INTEL_MSR_APERF: u32 = 0xE8;
pub const INTEL_MSR_TEMPERATURE_TARGET: u32 = 0x1A2;
pub const INTEL_MSR_PACKAGE_THERM_STATUS: u32 = 0x1B1;
pub const INTEL_MSR_POWER_UNIT: u32 = 0x606;
pub const INTEL_MSR_PACKAGE_ENERGY: u32 = 0x611;
/// TjMax in bits 23:16 of the target; the readout below it in bits 22:16
/// of the status.
const INTEL_TJ_MAX_SHIFT: u32 = 16;
const INTEL_TJ_MAX_MASK: u64 = 0xFF;
const INTEL_READOUT_SHIFT: u32 = 16;
const INTEL_READOUT_MASK: u64 = 0x7F;

/// Families AMDFamily17 accepts: Zen to Zen 5.
const ZEN_FAMILIES: std::ops::RangeInclusive<u32> = 0x17..=0x1A;

/// Tctl's value sits in bits 31:21, in steps of 0.125 °C.
const TCTL_SHIFT: u32 = 21;
/// Either flag means Tctl reads 49 °C high (k10temp's `temp_adjust_mask`
/// and `ZEN_CUR_TEMP_TJ_SEL_MASK`).
const TCTL_RANGE_SELECT: u32 = 1 << 19;
const TCTL_TJ_SELECT: u32 = 0b11 << 16;
const TCTL_RANGE_OFFSET_C: f32 = 49.0;
/// A CCD's temperature: bits 10:0 in steps of 0.125 °C, with bit 11 set
/// only for a CCD that exists.
const CCD_VALID: u32 = 1 << 11;
const CCD_MASK: u32 = 0x7FF;
const DEGREES_PER_STEP: f32 = 0.125;
/// The energy status unit sits in bits 12:8 of the power unit register.
const ENERGY_UNIT_SHIFT: u64 = 8;
const ENERGY_UNIT_MASK: u64 = 0x1F;
/// AMD defines the package energy counter's low 32 bits, which wrap in
/// minutes; the 9800X3D reads wider. Deltas of the low 32 bits hold for
/// both.
const ENERGY_COUNTER_SPAN: u64 = 1 << 32;

/// The CPU as CPUID describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CpuId {
    /// Such as "AuthenticAMD".
    pub vendor: String,
    /// The brand string, such as "AMD Ryzen 7 9800X3D 8-Core Processor".
    pub brand: String,
    /// EAX of leaf 1: stepping, model and family with their extensions.
    pub signature: u32,
}

impl CpuId {
    /// The display family and model, extensions added as AMD and Intel
    /// define them.
    pub fn family_model(&self) -> (u32, u32) {
        let s = self.signature;
        let base_family = (s >> 8) & 0xF;
        let base_model = (s >> 4) & 0xF;
        let family = match base_family {
            0xF => base_family + ((s >> 20) & 0xFF),
            _ => base_family,
        };
        let model = match base_family {
            0x6 | 0xF => base_model | (((s >> 16) & 0xF) << 4),
            _ => base_model,
        };
        (family, model)
    }

    /// Whether PawnIO's AMDFamily17 module reads this CPU.
    pub fn is_amd_zen(&self) -> bool {
        self.vendor == "AuthenticAMD" && ZEN_FAMILIES.contains(&self.family_model().0)
    }

    /// Whether PawnIO's IntelMSR module loads on this CPU.
    pub fn is_intel(&self) -> bool {
        self.vendor == "GenuineIntel"
    }
}

/// SMN addresses of every CCD temperature the model may have, from
/// k10temp's probe table; CCDs a part lacks read without the valid bit.
/// Empty for a model k10temp does not list.
pub fn ccd_registers(id: &CpuId) -> Vec<u32> {
    let (offset, count) = match id.family_model() {
        (0x17, 0x01 | 0x08 | 0x11 | 0x18) => (0x154, 4),
        (0x17, 0x31 | 0x47 | 0x60 | 0x68 | 0x71) => (0x154, 8),
        (0x17, 0xA0..=0xAF) => (0x300, 8),
        (0x19, 0x00..=0x01 | 0x08 | 0x21 | 0x50..=0x5F) => (0x154, 8),
        (0x19, 0x40..=0x4F) => (0x300, 8),
        (0x19, 0x60..=0x7F) => (0x308, 8),
        (0x19, 0x10..=0x1F | 0xA0..=0xAF) => (0x300, 12),
        (0x1A, 0x00..=0x1F) => (0x1F0, 16),
        (0x1A, 0x40..=0x4F) => (0x308, 8),
        _ => return Vec::new(),
    };
    (0..count).map(|i| TCTL_REGISTER + offset + i * 4).collect()
}

/// The name to show, without the maker and the core count:
/// "AMD Ryzen 7 9800X3D 8-Core Processor" is "Ryzen 7 9800X3D".
pub fn display_name(brand: &str) -> String {
    let name = brand.trim();
    let name = name.strip_prefix("AMD ").unwrap_or(name);
    let name = match name.find("-Core Processor") {
        Some(end) => name[..end].rsplit_once(' ').map_or(name, |(head, _)| head),
        None => name,
    };
    name.trim().to_string()
}

/// Windows' "Processor Information" counters: one value per hardware
/// thread, in the order of processor group and number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CpuCounters {
    /// "% Processor Utility" of `_Total`, as Task Manager shows it.
    pub usage: Option<f64>,
    pub thread_usage: Vec<f64>,
    /// "% Processor Performance": each thread's clock over the base clock.
    pub thread_performance: Vec<f64>,
    /// "Processor Frequency" of `_Total`: the base clock in MHz.
    pub base_mhz: Option<f64>,
}

impl CpuCounters {
    /// From every instance of the three counters. A thread's instance is
    /// "group,number", such as "0,12"; "_Total" sums all, and "0,_Total"
    /// one group. Utility goes past 100 % above the base clock, and Task
    /// Manager stops it at 100 %.
    pub fn from_instances(
        utility: &[CounterValue],
        performance: &[CounterValue],
        frequency: &[CounterValue],
    ) -> Self {
        let total = |values: &[CounterValue]| {
            values
                .iter()
                .find(|v| v.instance == "_Total")
                .map(|v| v.value)
        };
        Self {
            usage: total(utility).map(|u| u.min(100.0)),
            thread_usage: per_thread(utility)
                .into_iter()
                .map(|u| u.min(100.0))
                .collect(),
            thread_performance: per_thread(performance),
            base_mhz: total(frequency),
        }
    }
}

fn per_thread(values: &[CounterValue]) -> Vec<f64> {
    let mut threads: Vec<((u32, u32), f64)> = values
        .iter()
        .filter_map(|v| {
            let (group, number) = v.instance.split_once(',')?;
            Some(((group.parse().ok()?, number.parse().ok()?), v.value))
        })
        .collect();
    threads.sort_by_key(|&(thread, _)| thread);
    threads.into_iter().map(|(_, value)| value).collect()
}

/// One read of the registers through PawnIO; `None` where a read failed,
/// such as when another program held the PCI lock too long.
#[derive(Clone, Debug, PartialEq)]
pub struct CpuRegisters {
    pub thermal: Thermal,
    /// The power unit register and the package energy counter; AMD and
    /// Intel lay out RAPL the same way.
    pub energy: Option<(u64, u64)>,
    /// APERF and MPERF of each hardware thread.
    pub clocks: Vec<Option<(u64, u64)>>,
}

/// The temperature registers, which each maker keeps its own way.
#[derive(Clone, Debug, PartialEq)]
pub enum Thermal {
    Amd {
        tctl: Option<u32>,
        /// One per address of `ccd_registers`.
        ccds: Vec<Option<u32>>,
    },
    /// Not checked on real hardware.
    Intel {
        /// `MSR_TEMPERATURE_TARGET`, which holds TjMax.
        target: Option<u64>,
        /// `IA32_PACKAGE_THERM_STATUS`.
        package: Option<u64>,
    },
}

/// What PawnIO gave, or why it gave nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum Sensors {
    Missing(Support),
    Read {
        now: CpuRegisters,
        /// The read before and the seconds since, for power and clocks;
        /// `None` on the first read.
        before: Option<(CpuRegisters, f64)>,
    },
}

pub struct CpuInput<'a> {
    /// `None` when Windows' counters could not be opened.
    pub counters: Option<&'a CpuCounters>,
    pub sensors: &'a Sensors,
}

pub fn readings(component: Component, input: &CpuInput) -> Vec<Reading> {
    let counters = input.counters;
    let read = |metric, value: Option<Value>| Reading {
        component,
        metric,
        support: if value.is_some() {
            Support::Yes
        } else {
            Support::Unsupported
        },
        value,
        history: Vec::new(),
    };
    let usage = counters
        .and_then(|c| c.usage)
        .map(|u| Value::Number(u as f32));
    let threads: Vec<f32> = counters.map_or_else(Vec::new, |c| {
        c.thread_usage.iter().map(|&u| u as f32).collect()
    });
    let threads = (!threads.is_empty()).then_some(Value::List(threads));
    let clock = clock_mhz(input).map(|mhz| Value::Number(mhz as f32));
    let mut readings = vec![
        read(Metric::Usage, usage),
        read(Metric::ThreadUsage, threads),
        read(Metric::CoreClock, clock),
    ];
    readings.extend(sensor_readings(component, input.sensors));
    readings
}

/// Temperatures and power need PawnIO; without it they say what is missing.
/// A read that failed this time shows `—`.
fn sensor_readings(component: Component, sensors: &Sensors) -> Vec<Reading> {
    let reading = |metric, support, value| Reading {
        component,
        metric,
        support,
        value,
        history: Vec::new(),
    };
    let (now, before) = match sensors {
        Sensors::Missing(support) => {
            return [Metric::Temperature, Metric::CcdTemperature, Metric::Power]
                .map(|metric| reading(metric, *support, None))
                .into();
        }
        Sensors::Read { now, before } => (now, before),
    };
    let (temperature, ccd_support, ccds) = temperatures(&now.thermal);
    let power = before
        .as_ref()
        .and_then(|(before, seconds)| package_watts(before.energy?, now.energy?, *seconds));
    let number = |value: Option<f64>| value.map(|v| Value::Number(v as f32));
    vec![
        reading(Metric::Temperature, Support::Yes, number(temperature)),
        reading(Metric::CcdTemperature, ccd_support, ccds),
        reading(Metric::Power, Support::Yes, number(power)),
    ]
}

/// The package temperature, and the CCDs' when the part has them.
fn temperatures(thermal: &Thermal) -> (Option<f64>, Support, Option<Value>) {
    match thermal {
        Thermal::Amd { tctl, ccds } => {
            let celsius: Vec<f32> = ccds
                .iter()
                .flatten()
                .filter_map(|&raw| ccd_celsius(raw))
                .collect();
            let support = if ccds.is_empty() {
                Support::Unsupported
            } else {
                Support::Yes
            };
            let list = (!celsius.is_empty()).then_some(Value::List(celsius));
            (tctl.map(tctl_celsius), support, list)
        }
        Thermal::Intel { target, package } => (
            target.zip(*package).and_then(|(t, p)| intel_celsius(t, p)),
            Support::Unsupported,
            None,
        ),
    }
}

/// Intel reports how far below TjMax the package is. TjMax 0 means the
/// register is not filled in, as in some virtual machines.
fn intel_celsius(target: u64, status: u64) -> Option<f64> {
    let tj_max = (target >> INTEL_TJ_MAX_SHIFT) & INTEL_TJ_MAX_MASK;
    let below = (status >> INTEL_READOUT_SHIFT) & INTEL_READOUT_MASK;
    (tj_max > 0).then_some(tj_max as f64 - below as f64)
}

fn tctl_celsius(raw: u32) -> f64 {
    let celsius = f64::from(raw >> TCTL_SHIFT) * f64::from(DEGREES_PER_STEP);
    let high = raw & TCTL_RANGE_SELECT != 0 || raw & TCTL_TJ_SELECT == TCTL_TJ_SELECT;
    if high {
        celsius - f64::from(TCTL_RANGE_OFFSET_C)
    } else {
        celsius
    }
}

fn ccd_celsius(raw: u32) -> Option<f32> {
    (raw & CCD_VALID != 0)
        .then_some((raw & CCD_MASK) as f32 * DEGREES_PER_STEP - TCTL_RANGE_OFFSET_C)
}

fn energy_unit_joules(power_unit: u64) -> f64 {
    0.5f64.powi(((power_unit >> ENERGY_UNIT_SHIFT) & ENERGY_UNIT_MASK) as i32)
}

/// Each pair is the power unit register and the energy counter.
fn package_watts(before: (u64, u64), now: (u64, u64), seconds: f64) -> Option<f64> {
    if seconds <= 0.0 {
        return None;
    }
    let span = ENERGY_COUNTER_SPAN;
    let (from, to) = (before.1 % span, now.1 % span);
    let steps = (to + span - from) % span;
    Some(steps as f64 * energy_unit_joules(now.0) / seconds)
}

/// The busiest core's clock, as Afterburner shows the CPU clock: from
/// APERF over MPERF when PawnIO reads them, both counting only while the
/// thread runs, else from Windows' estimate. MPERF counts at the base clock.
fn clock_mhz(input: &CpuInput) -> Option<f64> {
    let counters = input.counters?;
    let base = counters.base_mhz?;
    let effective = match input.sensors {
        Sensors::Read {
            now,
            before: Some((before, _)),
        } => effective_clocks(before, now, base),
        _ => Vec::new(),
    };
    let clocks = if effective.is_empty() {
        counters
            .thread_performance
            .iter()
            .map(|percent| base * percent / 100.0)
            .collect()
    } else {
        effective
    };
    clocks.into_iter().reduce(f64::max)
}

/// Threads that slept the whole interval have no MPERF ticks and no clock.
fn effective_clocks(before: &CpuRegisters, now: &CpuRegisters, base_mhz: f64) -> Vec<f64> {
    before
        .clocks
        .iter()
        .zip(&now.clocks)
        .filter_map(|(before, now)| {
            let ((aperf_0, mperf_0), (aperf_1, mperf_1)) = ((*before)?, (*now)?);
            let (aperf, mperf) = (aperf_1.wrapping_sub(aperf_0), mperf_1.wrapping_sub(mperf_0));
            (mperf > 0).then(|| base_mhz * aperf as f64 / mperf as f64)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::Kind;

    const CPU: Component = Component::first(Kind::Cpu);

    /// What CPUID gives on the Ryzen 7 9800X3D: family 0x1A, model 0x44.
    fn ryzen_9800x3d() -> CpuId {
        CpuId {
            vendor: "AuthenticAMD".into(),
            brand: "AMD Ryzen 7 9800X3D 8-Core Processor           ".into(),
            signature: 0x00B4_0F40,
        }
    }

    fn id(vendor: &str, signature: u32) -> CpuId {
        CpuId {
            vendor: vendor.into(),
            brand: String::new(),
            signature,
        }
    }

    /// Leaf 1's EAX from a display family and model.
    fn amd(family: u32, model: u32) -> CpuId {
        let signature =
            (0xF << 8) | ((family - 0xF) << 20) | ((model & 0xF) << 4) | ((model >> 4) << 16);
        id("AuthenticAMD", signature)
    }

    #[test]
    fn family_and_model_add_their_extensions() {
        assert_eq!(ryzen_9800x3d().family_model(), (0x1A, 0x44));
        // An Intel Core i7-13700K: family 6, model 0xB7.
        assert_eq!(id("GenuineIntel", 0x000B_0671).family_model(), (6, 0xB7));
        assert!(ryzen_9800x3d().is_amd_zen());
        assert!(!id("GenuineIntel", 0x000B_0671).is_amd_zen());
        // Family 0x16 (Jaguar) predates Zen.
        assert!(!amd(0x16, 0x30).is_amd_zen());
    }

    #[test]
    fn ccd_registers_follow_k10temp() {
        let at = |base: u32, count: u32| -> Vec<u32> { (0..count).map(|i| base + i * 4).collect() };
        assert_eq!(ccd_registers(&ryzen_9800x3d()), at(0x59B08, 8));
        assert_eq!(ccd_registers(&amd(0x1A, 0x02)), at(0x599F0, 16));
        assert_eq!(ccd_registers(&amd(0x19, 0x61)), at(0x59B08, 8));
        assert_eq!(ccd_registers(&amd(0x19, 0x21)), at(0x59954, 8));
        assert_eq!(ccd_registers(&amd(0x19, 0x11)), at(0x59B00, 12));
        assert_eq!(ccd_registers(&amd(0x17, 0x08)), at(0x59954, 4));
        assert_eq!(ccd_registers(&amd(0x17, 0x71)), at(0x59954, 8));
        // Models k10temp does not list, such as Strix Point, read no CCD.
        assert_eq!(ccd_registers(&amd(0x1A, 0x24)), Vec::<u32>::new());
    }

    #[test]
    fn the_name_drops_the_maker_and_core_count() {
        assert_eq!(display_name(&ryzen_9800x3d().brand), "Ryzen 7 9800X3D");
        assert_eq!(
            display_name("AMD Ryzen 9 7950X 16-Core Processor"),
            "Ryzen 9 7950X"
        );
        assert_eq!(
            display_name("13th Gen Intel(R) Core(TM) i7-13700K"),
            "13th Gen Intel(R) Core(TM) i7-13700K"
        );
    }

    fn counter(instance: &str, value: f64) -> CounterValue {
        CounterValue {
            instance: instance.into(),
            value,
        }
    }

    #[test]
    fn counters_go_in_thread_order_without_the_totals() {
        let utility = [
            counter("0,10", 3.0),
            counter("_Total", 41.0),
            counter("0,2", 130.0),
            counter("0,_Total", 41.0),
            counter("0,9", 7.0),
        ];
        let frequency = [counter("0,2", 4700.0), counter("_Total", 4700.0)];
        let counters = CpuCounters::from_instances(&utility, &utility, &frequency);
        // Above the base clock utility passes 100 %; Task Manager stops there.
        assert_eq!(counters.thread_usage, [100.0, 7.0, 3.0]);
        assert_eq!(counters.thread_performance, [130.0, 7.0, 3.0]);
        assert_eq!(counters.usage, Some(41.0));
        assert_eq!(counters.base_mhz, Some(4700.0));
    }

    #[test]
    fn tctl_takes_off_49_degrees_when_either_flag_says_so() {
        assert_eq!(tctl_celsius(500 << 21), 62.5);
        assert_eq!(tctl_celsius((892 << 21) | TCTL_RANGE_SELECT), 62.5);
        assert_eq!(tctl_celsius((892 << 21) | TCTL_TJ_SELECT), 62.5);
        // One TJ bit alone is not the flag.
        assert_eq!(tctl_celsius((500 << 21) | (1 << 16)), 62.5);
    }

    #[test]
    fn a_ccd_counts_only_with_its_valid_bit() {
        assert_eq!(ccd_celsius(0xB68), Some(60.0));
        assert_eq!(ccd_celsius(0x368), None);
    }

    /// Energy status unit 16, 1/65536 J: AMD's usual power unit value.
    const POWER_UNIT: u64 = 0x000A_1003;

    #[test]
    fn package_power_handles_the_32_bit_wrap() {
        // 65536 steps of 1/65536 J over half a second, across the wrap.
        let (before, now) = ((POWER_UNIT, 0xFFFF_FF00), (POWER_UNIT, 0x1_0000_FF00));
        assert_eq!(package_watts(before, now, 0.5), Some(2.0));
        assert_eq!(package_watts(before, now, 0.0), None);
    }

    fn registers(energy: u64, clocks: Vec<Option<(u64, u64)>>) -> CpuRegisters {
        CpuRegisters {
            thermal: Thermal::Amd {
                tctl: Some(500 << 21),
                // A CCD the part has, one it lacks, and a read that failed.
                ccds: vec![Some(0xB68), Some(0x368), None],
            },
            energy: Some((POWER_UNIT, energy)),
            clocks,
        }
    }

    fn counters() -> CpuCounters {
        CpuCounters {
            usage: Some(37.0),
            thread_usage: vec![88.0, 5.0],
            thread_performance: vec![110.0, 90.0],
            base_mhz: Some(4700.0),
        }
    }

    fn value_of(readings: &[Reading], metric: Metric) -> (Support, Option<Value>) {
        let reading = readings.iter().find(|r| r.metric == metric).unwrap();
        (reading.support, reading.value.clone())
    }

    #[test]
    fn with_pawnio_the_registers_give_temperatures_power_and_clocks() {
        let before = registers(1000, vec![Some((0, 0)), Some((0, 0)), Some((7, 9)), None]);
        // The second thread slept, so it has no MPERF ticks; the fourth
        // failed to read. Neither has a clock.
        let now = registers(
            1000 + 65536,
            vec![Some((1_100, 1_000)), Some((0, 0)), None, Some((5, 5))],
        );
        let sensors = Sensors::Read {
            now,
            before: Some((before, 1.0)),
        };
        let counters = counters();
        let r = readings(
            CPU,
            &CpuInput {
                counters: Some(&counters),
                sensors: &sensors,
            },
        );
        let yes = |n: f32| (Support::Yes, Some(Value::Number(n)));
        assert_eq!(value_of(&r, Metric::Usage), yes(37.0));
        assert_eq!(value_of(&r, Metric::Temperature), yes(62.5));
        assert_eq!(value_of(&r, Metric::Power), yes(1.0));
        assert_eq!(value_of(&r, Metric::CoreClock), yes(5170.0));
        assert_eq!(
            value_of(&r, Metric::CcdTemperature),
            (Support::Yes, Some(Value::List(vec![60.0])))
        );
        assert_eq!(
            value_of(&r, Metric::ThreadUsage),
            (Support::Yes, Some(Value::List(vec![88.0, 5.0])))
        );
    }

    /// What PawnIO read on the Ryzen 7 9800X3D at light load, one second
    /// apart (2026-12-14); its one CCD first, then one it lacks.
    #[test]
    fn recorded_9800x3d_registers() {
        let read = |ccd, energy, clock| CpuRegisters {
            thermal: Thermal::Amd {
                tctl: Some(0x5F3B_0000),
                ccds: vec![Some(ccd), Some(0)],
            },
            energy: Some((0xA_1000, energy)),
            clocks: vec![Some(clock)],
        };
        let before = read(0xABC, 0x60_8240_11CB, (0x8A50_76B7_2CD6, 0x80FB_C87F_D4E1));
        let now = read(0xAB8, 0x60_826B_C695, (0x8A50_BA2B_038D, 0x80FC_07BE_4A4D));
        let sensors = Sensors::Read {
            now,
            before: Some((before, 1.000_112)),
        };
        let counters = counters();
        let r = readings(
            CPU,
            &CpuInput {
                counters: Some(&counters),
                sensors: &sensors,
            },
        );
        let number = |metric| match value_of(&r, metric) {
            (Support::Yes, Some(Value::Number(n))) => n,
            other => panic!("{metric:?} is {other:?}"),
        };
        // Tctl has both TJ bits set, so it reads 49 °C high.
        assert_eq!(number(Metric::Temperature), 46.125);
        assert_eq!(
            value_of(&r, Metric::CcdTemperature).1,
            Some(Value::List(vec![38.0]))
        );
        assert!((number(Metric::Power) - 43.701).abs() < 0.001);
        assert!((number(Metric::CoreClock) - 5012.757).abs() < 0.001);
    }

    #[test]
    fn without_pawnio_the_clock_is_windows_estimate_and_sensors_say_why() {
        let counters = counters();
        let r = readings(
            CPU,
            &CpuInput {
                counters: Some(&counters),
                sensors: &Sensors::Missing(Support::NeedsPawnIo),
            },
        );
        assert_eq!(
            value_of(&r, Metric::CoreClock),
            (Support::Yes, Some(Value::Number(5170.0)))
        );
        for metric in [Metric::Temperature, Metric::CcdTemperature, Metric::Power] {
            assert_eq!(value_of(&r, metric), (Support::NeedsPawnIo, None));
        }
    }

    #[test]
    fn a_failed_read_shows_a_dash_and_a_model_without_ccds_is_unsupported() {
        let now = CpuRegisters {
            thermal: Thermal::Amd {
                tctl: None,
                ccds: Vec::new(),
            },
            ..registers(0, Vec::new())
        };
        let sensors = Sensors::Read { now, before: None };
        let r = readings(
            CPU,
            &CpuInput {
                counters: None,
                sensors: &sensors,
            },
        );
        assert_eq!(value_of(&r, Metric::Temperature), (Support::Yes, None));
        // The first read has nothing to compare with.
        assert_eq!(value_of(&r, Metric::Power), (Support::Yes, None));
        assert_eq!(
            value_of(&r, Metric::CcdTemperature),
            (Support::Unsupported, None)
        );
        assert_eq!(value_of(&r, Metric::Usage), (Support::Unsupported, None));
    }

    /// Not checked on real hardware: no Intel CPU here.
    #[test]
    fn intel_reads_the_distance_below_tjmax_and_has_no_ccds() {
        let intel = |package| CpuRegisters {
            thermal: Thermal::Intel {
                // TjMax 100 °C in bits 23:16, an offset of 0 above it.
                target: Some(0x0064_0000),
                // A readout of 56 below TjMax in bits 22:16, valid bit set.
                package,
            },
            ..registers(0, Vec::new())
        };
        let read = |package| {
            let sensors = Sensors::Read {
                now: intel(package),
                before: None,
            };
            readings(
                CPU,
                &CpuInput {
                    counters: None,
                    sensors: &sensors,
                },
            )
        };
        let r = read(Some(0x8838_0000));
        assert_eq!(
            value_of(&r, Metric::Temperature),
            (Support::Yes, Some(Value::Number(44.0)))
        );
        assert_eq!(
            value_of(&r, Metric::CcdTemperature),
            (Support::Unsupported, None)
        );
        assert_eq!(
            value_of(&read(None), Metric::Temperature),
            (Support::Yes, None)
        );
        assert!(id("GenuineIntel", 0x000B_0671).is_intel());
        assert!(!ryzen_9800x3d().is_intel());
    }
}
