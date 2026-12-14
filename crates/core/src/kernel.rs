//! What the kernel's own trace says, read from its classic events: hard
//! page faults, disk and network traffic per process, each disk's response
//! time, and the longest DPC and interrupt routine with the driver they
//! belong to. Events come in as raw bytes; their layouts are the kernel's
//! MOF classes documented under "MSNT_SystemTrace". Nothing here opens a
//! process: an event names the process or thread itself.

use crate::reading::{Component, Metric, Reading, Support, Value};
use std::collections::HashMap;

/// Event classes, by the provider GUID the kernel logs them under.
pub const DISK_IO: u128 = 0x3d6fa8d4_fe05_11d0_9dda_00c04fd7ba7c;
pub const PAGE_FAULT: u128 = 0x3d6fa8d3_fe05_11d0_9dda_00c04fd7ba7c;
pub const THREAD: u128 = 0x3d6fa8d1_fe05_11d0_9dda_00c04fd7ba7c;
pub const TCP_IP: u128 = 0x9a280ac0_c8e0_11d1_84e2_00c04fb998a2;
pub const UDP_IP: u128 = 0xbf3a50c5_a9c9_4988_a005_2df0b7c80f80;
pub const PERF_INFO: u128 = 0xce1dbfb4_137e_4da6_87b0_3f59aa102cbc;
pub const IMAGE: u128 = 0x2cb15d1d_5fc1_11d2_abe1_00a0c911f518;

/// One event as the trace delivers it.
pub struct Event<'a> {
    pub provider: u128,
    pub opcode: u8,
    /// Performance-counter ticks, the clock the session runs on.
    pub timestamp: i64,
    /// 8 for a 64-bit kernel, 4 for a 32-bit one.
    pub pointer_bytes: usize,
    pub payload: &'a [u8],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bytes {
    pub read: u64,
    pub written: u64,
}

/// The longest routine of an interval and the driver whose code it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Longest {
    pub ticks: u64,
    /// `None` when the routine is in no driver the trace listed.
    pub driver: Option<String>,
}

/// What happened since the last `KernelTrace::take`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Interval {
    /// Hard page faults by process id.
    pub hard_faults: HashMap<u32, u64>,
    /// Bytes by process id and disk number.
    pub disk: HashMap<(u32, u32), Bytes>,
    /// Response-time ticks summed and the count of transfers, by disk
    /// number.
    pub disk_response: HashMap<u32, (u64, u64)>,
    /// Bytes sent (`written`) and received (`read`) by process id, TCP and
    /// UDP together.
    pub network: HashMap<u32, Bytes>,
    pub dpc: Option<Longest>,
    pub isr: Option<Longest>,
}

struct Driver {
    base: u64,
    end: u64,
    name: String,
}

/// Collects events between two `take`s. Threads and drivers are kept
/// across intervals: disk and fault events name a thread, whose process is
/// known from the thread's start, and a routine's address is matched to
/// the driver loaded there.
#[derive(Default)]
pub struct KernelTrace {
    owners: HashMap<u32, u32>,
    drivers: Vec<Driver>,
    interval: Interval,
    longest_dpc: Option<(u64, u64)>,
    longest_isr: Option<(u64, u64)>,
}

/// Opcodes of the classes above.
const THREAD_START: u8 = 1;
const THREAD_END: u8 = 2;
const THREAD_RUNDOWN: u8 = 3;
const DISK_READ: u8 = 10;
const DISK_WRITE: u8 = 11;
const HARD_FAULT: u8 = 32;
const SEND_IPV4: u8 = 10;
const RECEIVE_IPV4: u8 = 11;
const SEND_IPV6: u8 = 26;
const RECEIVE_IPV6: u8 = 27;
const THREADED_DPC: u8 = 66;
const ISR: u8 = 67;
const DPC: u8 = 68;
const TIMER_DPC: u8 = 69;
const ISR_MSI: u8 = 50;
const IMAGE_LOAD: u8 = 10;
const IMAGE_RUNDOWN: u8 = 3;
/// Kernel drivers are logged as loaded in the idle process.
const KERNEL_PROCESS: u32 = 0;

impl KernelTrace {
    pub fn push(&mut self, event: &Event) {
        let read = Reader {
            payload: event.payload,
            pointer: event.pointer_bytes,
        };
        // An event shorter than its class is dropped: a newer layout, or a
        // lost buffer's leftovers.
        let _: Option<()> = match event.provider {
            THREAD => self.thread(event.opcode, &read),
            DISK_IO => self.disk(event.opcode, &read),
            PAGE_FAULT => self.fault(event.opcode, &read),
            TCP_IP | UDP_IP => self.network(event.opcode, &read),
            PERF_INFO => self.routine(event, &read),
            IMAGE => self.image(event.opcode, &read),
            _ => Some(()),
        };
    }

    /// Ends the interval; the next one starts empty.
    pub fn take(&mut self) -> Interval {
        let mut interval = std::mem::take(&mut self.interval);
        interval.dpc = self.longest_dpc.take().map(|(t, r)| self.longest(t, r));
        interval.isr = self.longest_isr.take().map(|(t, r)| self.longest(t, r));
        interval
    }

    fn longest(&self, ticks: u64, routine: u64) -> Longest {
        let driver = self
            .drivers
            .iter()
            .find(|d| (d.base..d.end).contains(&routine))
            .map(|d| d.name.clone());
        Longest { ticks, driver }
    }

    fn thread(&mut self, opcode: u8, read: &Reader) -> Option<()> {
        let (process, thread) = (read.u32(0)?, read.u32(4)?);
        match opcode {
            THREAD_START | THREAD_RUNDOWN => {
                self.owners.insert(thread, process);
            }
            THREAD_END => {
                self.owners.remove(&thread);
            }
            _ => {}
        }
        Some(())
    }

    /// `DiskIo_TypeGroup1`: the disk, the size, then after the byte offset
    /// two pointers, the response time and the thread that asked.
    fn disk(&mut self, opcode: u8, read: &Reader) -> Option<()> {
        if opcode != DISK_READ && opcode != DISK_WRITE {
            return Some(());
        }
        let after = 24 + 2 * read.pointer;
        let (disk, size) = (read.u32(0)?, u64::from(read.u32(8)?));
        let (response, thread) = (read.u64(after)?, read.u32(after + 8)?);
        let total = self.interval.disk_response.entry(disk).or_default();
        *total = (total.0 + response, total.1 + 1);
        if let Some(&process) = self.owners.get(&thread) {
            let bytes = self.interval.disk.entry((process, disk)).or_default();
            match opcode {
                DISK_READ => bytes.read += size,
                _ => bytes.written += size,
            }
        }
        Some(())
    }

    /// `PageFault_HardFault`: two 64-bit fields, two pointers, the thread.
    fn fault(&mut self, opcode: u8, read: &Reader) -> Option<()> {
        if opcode != HARD_FAULT {
            return Some(());
        }
        let thread = read.u32(16 + 2 * read.pointer)?;
        if let Some(&process) = self.owners.get(&thread) {
            *self.interval.hard_faults.entry(process).or_default() += 1;
        }
        Some(())
    }

    /// TCP and UDP sends and receives start with the process and the size.
    fn network(&mut self, opcode: u8, read: &Reader) -> Option<()> {
        let sent = match opcode {
            SEND_IPV4 | SEND_IPV6 => true,
            RECEIVE_IPV4 | RECEIVE_IPV6 => false,
            _ => return Some(()),
        };
        let (process, size) = (read.u32(0)?, u64::from(read.u32(4)?));
        let bytes = self.interval.network.entry(process).or_default();
        match sent {
            true => bytes.written += size,
            false => bytes.read += size,
        }
        Some(())
    }

    /// DPC and ISR events are logged when the routine returns, with the
    /// time it started and its address.
    fn routine(&mut self, event: &Event, read: &Reader) -> Option<()> {
        let longest = match event.opcode {
            THREADED_DPC | DPC | TIMER_DPC => &mut self.longest_dpc,
            ISR | ISR_MSI => &mut self.longest_isr,
            _ => return Some(()),
        };
        let started = read.u64(0)?;
        let routine = read.pointer(8)?;
        let ticks = u64::try_from(event.timestamp).ok()?.checked_sub(started)?;
        if longest.is_none_or(|(most, _)| ticks > most) {
            *longest = Some((ticks, routine));
        }
        Some(())
    }

    /// `Image_Load`: base, size, process; the file name, as UTF-16, follows
    /// three pointers and eight 32-bit fields.
    fn image(&mut self, opcode: u8, read: &Reader) -> Option<()> {
        if opcode != IMAGE_LOAD && opcode != IMAGE_RUNDOWN {
            return Some(());
        }
        let p = read.pointer;
        if read.u32(2 * p)? != KERNEL_PROCESS {
            return Some(());
        }
        let (base, size) = (read.pointer(0)?, read.pointer(p)?);
        // A malformed event would overflow, and a panic in ETW's callback
        // ends the program.
        let end = base.checked_add(size)?;
        let path = read.utf16(3 * p + 32)?;
        let name = path.rsplit('\\').next().unwrap_or(&path).to_string();
        self.drivers.retain(|d| d.base != base);
        self.drivers.push(Driver { base, end, name });
        Some(())
    }
}

struct Reader<'a> {
    payload: &'a [u8],
    pointer: usize,
}

impl Reader<'_> {
    fn bytes<const N: usize>(&self, at: usize) -> Option<[u8; N]> {
        self.payload.get(at..at + N)?.try_into().ok()
    }

    fn u32(&self, at: usize) -> Option<u32> {
        self.bytes(at).map(u32::from_le_bytes)
    }

    fn u64(&self, at: usize) -> Option<u64> {
        self.bytes(at).map(u64::from_le_bytes)
    }

    fn pointer(&self, at: usize) -> Option<u64> {
        match self.pointer {
            4 => self.u32(at).map(u64::from),
            _ => self.u64(at),
        }
    }

    /// A null-terminated UTF-16 string.
    fn utf16(&self, at: usize) -> Option<String> {
        let units: Vec<u16> = self
            .payload
            .get(at..)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .take_while(|&unit| unit != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    }
}

/// How the readings of an interval are taken: `seconds` it lasted and the
/// clock's ticks per second. `Err` says why the trace is not running.
pub type Input<'a> = Result<(&'a Interval, Rates), Support>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rates {
    pub seconds: f64,
    pub ticks_per_second: u64,
}

const MB: f64 = 1_000_000.0;
const KB: f64 = 1_000.0;

/// The longest DPC and interrupt routine of the interval, in µs, each with
/// its driver.
pub fn latency_readings(component: Component, input: Input) -> Vec<Reading> {
    let (support, interval, rates) = split(input);
    let micros = |longest: Option<&Longest>| {
        let (longest, rates) = (longest?, rates?);
        let ticks_per_micro = rates.ticks_per_second as f64 / 1_000_000.0;
        Some(Value::Number(
            (longest.ticks as f64 / ticks_per_micro) as f32,
        ))
    };
    let driver = |longest: Option<&Longest>| {
        let name = longest?.driver.clone()?;
        Some(Value::Text(name))
    };
    let dpc = interval.and_then(|i| i.dpc.as_ref());
    let isr = interval.and_then(|i| i.isr.as_ref());
    [
        (Metric::DpcLatency, micros(dpc)),
        (Metric::DpcDriver, driver(dpc)),
        (Metric::IsrLatency, micros(isr)),
        (Metric::IsrDriver, driver(isr)),
    ]
    .into_iter()
    .map(|(metric, value)| reading(component, metric, support, value))
    .collect()
}

/// The game's hard page faults per second.
pub fn fault_reading(component: Component, input: Input, game: Option<u32>) -> Reading {
    let (support, interval, rates) = split(input);
    let value = interval
        .zip(rates)
        .zip(game)
        .map(|((interval, rates), game)| {
            let faults = interval.hard_faults.get(&game).copied().unwrap_or(0);
            Value::Number(per_second(faults, rates, 1.0))
        });
    reading(component, Metric::GameHardFaults, support, value)
}

/// The game's reads and writes on one disk in MB/s, and the disk's mean
/// response time in ms, every process's transfers counted.
pub fn disk_readings(
    component: Component,
    input: Input,
    disk: u32,
    game: Option<u32>,
) -> Vec<Reading> {
    let (support, interval, rates) = split(input);
    let game_bytes = interval
        .zip(rates)
        .zip(game)
        .map(|((interval, rates), game)| {
            let bytes = interval
                .disk
                .get(&(game, disk))
                .copied()
                .unwrap_or_default();
            (
                per_second(bytes.read, rates, MB),
                per_second(bytes.written, rates, MB),
            )
        });
    let response = interval.zip(rates).map(|(interval, rates)| {
        let (ticks, count) = interval.disk_response.get(&disk).copied().unwrap_or((0, 0));
        let millis = ticks as f64 * 1000.0 / rates.ticks_per_second as f64;
        Value::Number((millis / count.max(1) as f64) as f32)
    });
    vec![
        reading(
            component,
            Metric::GameDiskRead,
            support,
            game_bytes.map(|b| Value::Number(b.0)),
        ),
        reading(
            component,
            Metric::GameDiskWrite,
            support,
            game_bytes.map(|b| Value::Number(b.1)),
        ),
        reading(component, Metric::DiskResponse, support, response),
    ]
}

/// The game's network traffic in KB/s, sent and received.
pub fn network_readings(component: Component, input: Input, game: Option<u32>) -> Vec<Reading> {
    let (support, interval, rates) = split(input);
    let bytes = interval
        .zip(rates)
        .zip(game)
        .map(|((interval, rates), game)| {
            let bytes = interval.network.get(&game).copied().unwrap_or_default();
            (
                per_second(bytes.written, rates, KB),
                per_second(bytes.read, rates, KB),
            )
        });
    vec![
        reading(
            component,
            Metric::GameSent,
            support,
            bytes.map(|b| Value::Number(b.0)),
        ),
        reading(
            component,
            Metric::GameReceived,
            support,
            bytes.map(|b| Value::Number(b.1)),
        ),
    ]
}

fn split(input: Input<'_>) -> (Support, Option<&Interval>, Option<Rates>) {
    match input {
        Ok((interval, rates)) if rates.seconds > 0.0 && rates.ticks_per_second > 0 => {
            (Support::Yes, Some(interval), Some(rates))
        }
        Ok(_) => (Support::Yes, None, None),
        Err(support) => (support, None, None),
    }
}

fn per_second(count: u64, rates: Rates, unit: f64) -> f32 {
    (count as f64 / unit / rates.seconds) as f32
}

fn reading(
    component: Component,
    metric: Metric,
    support: Support,
    value: Option<Value>,
) -> Reading {
    Reading {
        component,
        metric,
        support,
        value,
        history: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::Kind;

    const GAME: u32 = 4242;
    const GAME_THREAD: u32 = 77;
    const P: usize = 8;
    /// 10 MHz, the performance counter's rate on current Windows.
    const RATES: Rates = Rates {
        seconds: 2.0,
        ticks_per_second: 10_000_000,
    };

    fn event(provider: u128, opcode: u8, timestamp: i64, payload: &[u8]) -> Event<'_> {
        Event {
            provider,
            opcode,
            timestamp,
            pointer_bytes: P,
            payload,
        }
    }

    fn fields(parts: &[&[u8]]) -> Vec<u8> {
        parts.concat()
    }

    fn thread_start(process: u32, thread: u32) -> Vec<u8> {
        fields(&[&process.to_le_bytes(), &thread.to_le_bytes(), &[0; 32]])
    }

    /// `DiskIo_TypeGroup1` of a transfer of `size` bytes asked by `thread`.
    fn disk_io(disk: u32, size: u32, response: u64, thread: u32) -> Vec<u8> {
        fields(&[
            &disk.to_le_bytes(),
            &0u32.to_le_bytes(),
            &size.to_le_bytes(),
            &0u32.to_le_bytes(),
            &4096u64.to_le_bytes(),
            &[0xAA; 2 * P],
            &response.to_le_bytes(),
            &thread.to_le_bytes(),
        ])
    }

    fn hard_fault(thread: u32) -> Vec<u8> {
        fields(&[
            &[0; 16],
            &[0xBB; 2 * P],
            &thread.to_le_bytes(),
            &4096u32.to_le_bytes(),
        ])
    }

    fn traffic(process: u32, size: u32) -> Vec<u8> {
        fields(&[&process.to_le_bytes(), &size.to_le_bytes(), &[0; 20]])
    }

    fn routine(started: u64, address: u64) -> Vec<u8> {
        fields(&[&started.to_le_bytes(), &address.to_le_bytes()])
    }

    fn image(base: u64, size: u64, process: u32, path: &str) -> Vec<u8> {
        let name: Vec<u8> = path
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        fields(&[
            &base.to_le_bytes(),
            &size.to_le_bytes(),
            &process.to_le_bytes(),
            &[0; 12],
            &[0; P],
            &[0; 16],
            &name,
        ])
    }

    fn trace_with_game_thread() -> KernelTrace {
        let mut trace = KernelTrace::default();
        trace.push(&event(
            THREAD,
            THREAD_RUNDOWN,
            0,
            &thread_start(GAME, GAME_THREAD),
        ));
        trace.push(&event(THREAD, THREAD_START, 0, &thread_start(9, 99)));
        trace
    }

    #[test]
    fn disk_transfers_count_for_the_process_of_the_thread_that_asked() {
        let mut trace = trace_with_game_thread();
        trace.push(&event(
            DISK_IO,
            DISK_READ,
            0,
            &disk_io(1, 3_000_000, 20_000, GAME_THREAD),
        ));
        trace.push(&event(
            DISK_IO,
            DISK_WRITE,
            0,
            &disk_io(1, 1_000_000, 40_000, GAME_THREAD),
        ));
        trace.push(&event(
            DISK_IO,
            DISK_READ,
            0,
            &disk_io(1, 5_000_000, 30_000, 99),
        ));
        // A thread the trace never saw start: only the disk's time counts.
        trace.push(&event(
            DISK_IO,
            DISK_READ,
            0,
            &disk_io(0, 7_000_000, 10_000, 5),
        ));
        let interval = trace.take();
        assert_eq!(
            interval.disk[&(GAME, 1)],
            Bytes {
                read: 3_000_000,
                written: 1_000_000
            }
        );
        assert_eq!(interval.disk[&(9, 1)].read, 5_000_000);
        assert_eq!(interval.disk.len(), 2);
        assert_eq!(interval.disk_response[&1], (90_000, 3));

        let disk = Component::first(Kind::Disk);
        let n = |v: f32| Some(Value::Number(v));
        let values: Vec<_> = disk_readings(disk, Ok((&interval, RATES)), 1, Some(GAME))
            .into_iter()
            .map(|r| (r.metric, r.value))
            .collect();
        assert_eq!(
            values,
            [
                (Metric::GameDiskRead, n(1.5)),
                (Metric::GameDiskWrite, n(0.5)),
                (Metric::DiskResponse, n(3.0)),
            ]
        );
        // The next interval starts empty.
        assert_eq!(trace.take().disk_response, HashMap::new());
    }

    #[test]
    fn a_thread_that_ended_no_longer_counts() {
        let mut trace = trace_with_game_thread();
        trace.push(&event(PAGE_FAULT, HARD_FAULT, 0, &hard_fault(GAME_THREAD)));
        trace.push(&event(
            THREAD,
            THREAD_END,
            0,
            &thread_start(GAME, GAME_THREAD),
        ));
        trace.push(&event(PAGE_FAULT, HARD_FAULT, 0, &hard_fault(GAME_THREAD)));
        let interval = trace.take();
        assert_eq!(interval.hard_faults[&GAME], 1);
        let ram = Component::first(Kind::Memory);
        let r = fault_reading(ram, Ok((&interval, RATES)), Some(GAME));
        assert_eq!(r.value, Some(Value::Number(0.5)));
    }

    #[test]
    fn tcp_and_udp_traffic_adds_up_per_process_and_direction() {
        let mut trace = KernelTrace::default();
        trace.push(&event(TCP_IP, SEND_IPV4, 0, &traffic(GAME, 1500)));
        trace.push(&event(UDP_IP, SEND_IPV6, 0, &traffic(GAME, 500)));
        trace.push(&event(UDP_IP, RECEIVE_IPV4, 0, &traffic(GAME, 4000)));
        trace.push(&event(TCP_IP, RECEIVE_IPV6, 0, &traffic(1, 9999)));
        // Connects and disconnects (12, 13) carry no payload size.
        trace.push(&event(TCP_IP, 12, 0, &traffic(GAME, 60)));
        let interval = trace.take();
        let net = Component::first(Kind::Network);
        let values: Vec<_> = network_readings(net, Ok((&interval, RATES)), Some(GAME))
            .into_iter()
            .map(|r| r.value)
            .collect();
        assert_eq!(values, [Some(Value::Number(1.0)), Some(Value::Number(2.0))]);
    }

    #[test]
    fn an_image_past_the_end_of_the_address_space_is_ignored() {
        let mut trace = KernelTrace::default();
        let image = image(u64::MAX - 0x10, 0x100, 0, r"\SystemRoot\bad.sys");
        trace.push(&event(IMAGE, IMAGE_LOAD, 0, &image));
        assert!(trace.drivers.is_empty());
    }

    #[test]
    fn the_longest_routine_is_named_by_the_driver_loaded_around_it() {
        let mut trace = KernelTrace::default();
        let driver = r"\SystemRoot\System32\DriverStore\FileRepository\nv.inf\nvlddmkm.sys";
        let base = 0xFFFF_F800_1000_0000;
        trace.push(&event(
            IMAGE,
            IMAGE_RUNDOWN,
            0,
            &image(base, 0x10_0000, 0, driver),
        ));
        // A program's DLL is not a driver, even where a routine runs.
        trace.push(&event(
            IMAGE,
            IMAGE_LOAD,
            0,
            &image(0x1000, 0x1000, GAME, "game.dll"),
        ));
        trace.push(&event(
            PERF_INFO,
            DPC,
            1_000_500,
            &routine(1_000_000, base + 0x40),
        ));
        trace.push(&event(
            PERF_INFO,
            THREADED_DPC,
            2_003_000,
            &routine(2_000_000, 0x1234),
        ));
        trace.push(&event(
            PERF_INFO,
            TIMER_DPC,
            3_000_100,
            &routine(3_000_000, base),
        ));
        trace.push(&event(
            PERF_INFO,
            ISR,
            4_000_020,
            &routine(4_000_000, base + 8),
        ));
        let interval = trace.take();
        assert_eq!(
            interval.dpc,
            Some(Longest {
                ticks: 3000,
                driver: None
            })
        );
        let kernel = Component::first(Kind::Kernel);
        let values: Vec<_> = latency_readings(kernel, Ok((&interval, RATES)))
            .into_iter()
            .map(|r| (r.metric, r.value))
            .collect();
        assert_eq!(
            values,
            [
                (Metric::DpcLatency, Some(Value::Number(300.0))),
                (Metric::DpcDriver, None),
                (Metric::IsrLatency, Some(Value::Number(2.0))),
                (Metric::IsrDriver, Some(Value::Text("nvlddmkm.sys".into()))),
            ]
        );
        assert_eq!(trace.take().dpc, None);
    }

    #[test]
    fn short_events_and_other_classes_change_nothing() {
        let mut trace = trace_with_game_thread();
        trace.push(&event(
            DISK_IO,
            DISK_READ,
            0,
            &disk_io(1, 100, 1, GAME_THREAD)[..40],
        ));
        trace.push(&event(PERF_INFO, DPC, 5, &routine(10, 0)));
        trace.push(&event(0x1234, 10, 0, &[1, 2, 3]));
        assert_eq!(trace.take(), Interval::default());
    }

    #[test]
    fn without_the_trace_or_a_game_the_values_are_empty() {
        let disk = Component::first(Kind::Disk);
        let r = disk_readings(disk, Err(Support::NeedsAdmin), 0, Some(GAME));
        assert!(
            r.iter()
                .all(|r| r.support == Support::NeedsAdmin && r.value.is_none())
        );
        let interval = Interval::default();
        let net = Component::first(Kind::Network);
        let r = network_readings(net, Ok((&interval, RATES)), None);
        assert!(
            r.iter()
                .all(|r| r.support == Support::Yes && r.value.is_none())
        );
        let no_time = Rates {
            seconds: 0.0,
            ..RATES
        };
        let r = fault_reading(
            Component::first(Kind::Memory),
            Ok((&interval, no_time)),
            Some(GAME),
        );
        assert_eq!((r.support, r.value), (Support::Yes, None));
    }
}
