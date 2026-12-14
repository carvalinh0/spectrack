//! NVIDIA's NVML, from the copy the driver installs in System32. It is
//! loaded at run time, so Spectrack starts on a machine without an NVIDIA
//! driver, and only from System32, so an `nvml.dll` in the current folder
//! is never picked up instead. Values stay in NVML's units; `core` converts
//! them.

use spectrack_core::gpu::{GpuSample, Limiters, PcieLink};
use std::ffi::{CStr, c_char, c_void};
use std::mem::size_of;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};

type Device = *mut c_void;
/// `nvmlReturn_t`: anything but `NVML_SUCCESS` means "not read".
type Return = i32;
const SUCCESS: Return = 0;

// Arguments, from nvml.h.
const TEMPERATURE_GPU: u32 = 0;
const CLOCK_GRAPHICS: u32 = 0;
const CLOCK_MEMORY: u32 = 2;
const PCIE_TX: u32 = 0;
const PCIE_RX: u32 = 1;
const ERRORS_UNCORRECTED: u32 = 1;
const SINCE_DRIVER_LOAD: u32 = 0;
/// `NVML_DEVICE_NAME_V2_BUFFER_SIZE`.
const NAME_LENGTH: usize = 96;
/// `NVML_STRUCT_VERSION(FanSpeedInfo, 1)`.
const FAN_SPEED_INFO_V1: u32 = size_of::<FanSpeedInfo>() as u32 | 1 << 24;
/// NVML_STRUCT_VERSION(Memory, 2).
const MEMORY_V2: u32 = size_of::<Memory>() as u32 | 2 << 24;

/// `nvmlPciInfo_t`, as `nvmlDeviceGetPciInfo_v3` fills it.
#[repr(C)]
#[derive(Default)]
struct PciInfo {
    bus_id_legacy: [c_char; 16],
    domain: u32,
    bus: u32,
    device: u32,
    pci_device_id: u32,
    pci_subsystem_id: u32,
    bus_id: [c_char; 32],
}

#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: u32,
    memory: u32,
}

/// `nvmlMemory_v2_t`: unlike version 1, `used` leaves out what the driver
/// reserves, as `nvidia-smi` and Task Manager count it.
#[repr(C)]
struct Memory {
    version: u32,
    total: u64,
    reserved: u64,
    free: u64,
    used: u64,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            version: MEMORY_V2,
            total: 0,
            reserved: 0,
            free: 0,
            used: 0,
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct FanSpeedInfo {
    version: u32,
    fan: u32,
    speed: u32,
}

type Out<T> = unsafe extern "C" fn(Device, *mut T) -> Return;
type ArgOut<T> = unsafe extern "C" fn(Device, u32, *mut T) -> Return;
type Codec = unsafe extern "C" fn(Device, *mut u32, *mut u32) -> Return;
type Ecc = unsafe extern "C" fn(Device, u32, u32, *mut u64) -> Return;
type Name = unsafe extern "C" fn(Device, *mut c_char, u32) -> Return;

/// Every query is optional: an older driver lacks the newer ones, and their
/// values then show `—`.
struct Functions {
    shutdown: unsafe extern "C" fn() -> Return,
    name: Option<Name>,
    pci: Option<Out<PciInfo>>,
    temperature: Option<ArgOut<u32>>,
    utilization: Option<Out<Utilization>>,
    encoder: Option<Codec>,
    decoder: Option<Codec>,
    pcie_throughput: Option<ArgOut<u32>>,
    link_generation: Option<Out<u32>>,
    link_width: Option<Out<u32>>,
    max_link_generation: Option<Out<u32>>,
    max_link_width: Option<Out<u32>>,
    replays: Option<Out<u32>>,
    clock: Option<ArgOut<u32>>,
    memory: Option<Out<Memory>>,
    power: Option<Out<u32>>,
    power_limit: Option<Out<u32>>,
    fans: Option<Out<u32>>,
    fan_speed: Option<ArgOut<u32>>,
    fan_rpm: Option<Out<FanSpeedInfo>>,
    reasons: Option<Out<u64>>,
    ecc: Option<Ecc>,
}

/// NVML handles are pointers, so this stays on the thread that loaded it.
pub struct Nvml {
    module: HMODULE,
    functions: Functions,
    devices: Vec<Device>,
}

impl Nvml {
    /// `None` without an NVIDIA driver, or when NVML does not start.
    pub fn load() -> Option<Self> {
        let name: Vec<u16> = "nvml.dll".encode_utf16().chain([0]).collect();
        // SAFETY: `name` is null-terminated and outlives the call.
        let module =
            unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if module.is_null() {
            return None;
        }
        let nvml = Self::start(module);
        if nvml.is_none() {
            // SAFETY: `module` was loaded above and nothing from it is kept.
            unsafe { FreeLibrary(module) };
        }
        nvml
    }

    fn start(module: HMODULE) -> Option<Self> {
        // SAFETY: each type below is the function's signature in nvml.h.
        let (init, count, handle) = unsafe {
            (
                symbol::<unsafe extern "C" fn() -> Return>(module, c"nvmlInit_v2")?,
                symbol::<unsafe extern "C" fn(*mut u32) -> Return>(
                    module,
                    c"nvmlDeviceGetCount_v2",
                )?,
                symbol::<unsafe extern "C" fn(u32, *mut Device) -> Return>(
                    module,
                    c"nvmlDeviceGetHandleByIndex_v2",
                )?,
            )
        };
        // SAFETY: `functions` resolves each symbol with its nvml.h type;
        // the NVML calls take only out-pointers that live through the call.
        let functions = unsafe { functions(module)? };
        // SAFETY: `init` takes no arguments; `Drop` pairs it with shutdown.
        if unsafe { init() } != SUCCESS {
            return None;
        }
        let mut devices = 0;
        // SAFETY: as above.
        unsafe { count(&mut devices) };
        let devices = (0..devices)
            .filter_map(|index| {
                let mut device = null_mut();
                // SAFETY: as above.
                (unsafe { handle(index, &mut device) } == SUCCESS).then_some(device)
            })
            .collect();
        Some(Self {
            module,
            functions,
            devices,
        })
    }

    pub fn devices(&self) -> usize {
        self.devices.len()
    }

    /// The `(bus, device)` part of the GPU's PCI address, which links it to
    /// the adapter Windows' counters name.
    pub fn pci_address(&self, index: usize) -> Option<(u32, u32)> {
        out(self.functions.pci, self.devices[index]).map(|pci| (pci.bus, pci.device))
    }

    /// `nvmlDeviceGetPcieThroughput` counts bytes over 20 ms per direction,
    /// so this takes about 40 ms: call it off the thread that draws.
    pub fn sample(&self, index: usize) -> GpuSample {
        let (f, device) = (&self.functions, self.devices[index]);
        let utilization = out(f.utilization, device);
        let memory = out(f.memory, device);
        let fans = out(f.fans, device).unwrap_or(0);
        GpuSample {
            name: name(f.name, device).unwrap_or_default(),
            temperature_c: arg_out(f.temperature, device, TEMPERATURE_GPU),
            gpu_percent: utilization.as_ref().map(|u| u.gpu),
            memory_controller_percent: utilization.map(|u| u.memory),
            encoder_percent: codec(f.encoder, device),
            decoder_percent: codec(f.decoder, device),
            pcie_tx_kb_s: arg_out(f.pcie_throughput, device, PCIE_TX),
            pcie_rx_kb_s: arg_out(f.pcie_throughput, device, PCIE_RX),
            link: link(f, device),
            pcie_replays: out(f.replays, device),
            core_clock_mhz: arg_out(f.clock, device, CLOCK_GRAPHICS),
            memory_clock_mhz: arg_out(f.clock, device, CLOCK_MEMORY),
            memory_used_bytes: memory.as_ref().map(|m| m.used),
            memory_total_bytes: memory.map(|m| m.total),
            power_mw: out(f.power, device),
            power_limit_mw: out(f.power_limit, device),
            fan_percent: (0..fans)
                .filter_map(|fan| arg_out(f.fan_speed, device, fan))
                .collect(),
            fan_rpm: (0..fans)
                .filter_map(|fan| fan_rpm(f.fan_rpm, device, fan))
                .collect(),
            limiters: out(f.reasons, device).map(Limiters::from_nvml),
            ecc_errors: ecc(f.ecc, device),
            // From NVAPI, which `gpu_reader` adds.
            thermal_sensors: Vec::new(),
            core_microvolts: None,
            hotspot_c: None,
        }
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        // SAFETY: NVML was started in `load`; no handle is used after this.
        unsafe {
            (self.functions.shutdown)();
            FreeLibrary(self.module);
        }
    }
}

/// # Safety
/// `F` must be the function pointer type `name` has in its library's header
/// (nvml.h here; ADLX's and IGCL's headers in their modules).
pub(crate) unsafe fn symbol<F: Copy>(module: HMODULE, name: &CStr) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    // SAFETY: `name` is null-terminated; the caller vouches for `F`.
    unsafe {
        let address = GetProcAddress(module, name.as_ptr().cast())?;
        Some(std::mem::transmute_copy(&address))
    }
}

/// # Safety
/// `module` must be NVML.
unsafe fn functions(module: HMODULE) -> Option<Functions> {
    // SAFETY: each field's type is its function's signature in nvml.h.
    unsafe {
        Some(Functions {
            shutdown: symbol(module, c"nvmlShutdown")?,
            name: symbol(module, c"nvmlDeviceGetName"),
            pci: symbol(module, c"nvmlDeviceGetPciInfo_v3"),
            temperature: symbol(module, c"nvmlDeviceGetTemperature"),
            utilization: symbol(module, c"nvmlDeviceGetUtilizationRates"),
            encoder: symbol(module, c"nvmlDeviceGetEncoderUtilization"),
            decoder: symbol(module, c"nvmlDeviceGetDecoderUtilization"),
            pcie_throughput: symbol(module, c"nvmlDeviceGetPcieThroughput"),
            link_generation: symbol(module, c"nvmlDeviceGetCurrPcieLinkGeneration"),
            link_width: symbol(module, c"nvmlDeviceGetCurrPcieLinkWidth"),
            max_link_generation: symbol(module, c"nvmlDeviceGetMaxPcieLinkGeneration"),
            max_link_width: symbol(module, c"nvmlDeviceGetMaxPcieLinkWidth"),
            replays: symbol(module, c"nvmlDeviceGetPcieReplayCounter"),
            clock: symbol(module, c"nvmlDeviceGetClockInfo"),
            memory: symbol(module, c"nvmlDeviceGetMemoryInfo_v2"),
            power: symbol(module, c"nvmlDeviceGetPowerUsage"),
            power_limit: symbol(module, c"nvmlDeviceGetEnforcedPowerLimit"),
            fans: symbol(module, c"nvmlDeviceGetNumFans"),
            fan_speed: symbol(module, c"nvmlDeviceGetFanSpeed_v2"),
            fan_rpm: symbol(module, c"nvmlDeviceGetFanSpeedRPM"),
            // Renamed from `...ClocksThrottleReasons` in driver 535.
            reasons: symbol(module, c"nvmlDeviceGetCurrentClocksEventReasons")
                .or_else(|| symbol(module, c"nvmlDeviceGetCurrentClocksThrottleReasons")),
            ecc: symbol(module, c"nvmlDeviceGetTotalEccErrors"),
        })
    }
}

fn out<T: Default>(function: Option<Out<T>>, device: Device) -> Option<T> {
    let mut value = T::default();
    // SAFETY: `function` has its nvml.h type, `device` came from NVML and
    // `value` outlives the call.
    (unsafe { function?(device, &mut value) } == SUCCESS).then_some(value)
}

fn arg_out<T: Default>(function: Option<ArgOut<T>>, device: Device, arg: u32) -> Option<T> {
    let mut value = T::default();
    // SAFETY: as in `out`.
    (unsafe { function?(device, arg, &mut value) } == SUCCESS).then_some(value)
}

fn codec(function: Option<Codec>, device: Device) -> Option<u32> {
    let (mut percent, mut period_us) = (0, 0);
    // SAFETY: as in `out`.
    (unsafe { function?(device, &mut percent, &mut period_us) } == SUCCESS).then_some(percent)
}

/// Uncorrected errors since the driver loaded: the ones that can corrupt a
/// frame. GeForce cards have no ECC and give `None`.
fn ecc(function: Option<Ecc>, device: Device) -> Option<u64> {
    let mut errors = 0;
    // SAFETY: as in `out`.
    let status = unsafe { function?(device, ERRORS_UNCORRECTED, SINCE_DRIVER_LOAD, &mut errors) };
    (status == SUCCESS).then_some(errors)
}

fn fan_rpm(function: Option<Out<FanSpeedInfo>>, device: Device, fan: u32) -> Option<u32> {
    let mut info = FanSpeedInfo {
        version: FAN_SPEED_INFO_V1,
        fan,
        speed: 0,
    };
    // SAFETY: as in `out`; `version` tells NVML the struct's layout.
    (unsafe { function?(device, &mut info) } == SUCCESS).then_some(info.speed)
}

fn name(function: Option<Name>, device: Device) -> Option<String> {
    let mut buffer = [0 as c_char; NAME_LENGTH];
    // SAFETY: as in `out`; NVML writes at most `NAME_LENGTH` bytes,
    // null-terminated.
    let status = unsafe { function?(device, buffer.as_mut_ptr(), NAME_LENGTH as u32) };
    if status != SUCCESS {
        return None;
    }
    // SAFETY: NVML null-terminated the name inside `buffer`.
    let name = unsafe { CStr::from_ptr(buffer.as_ptr()) };
    Some(name.to_string_lossy().into_owned())
}

fn link(f: &Functions, device: Device) -> Option<PcieLink> {
    Some(PcieLink {
        generation: out(f.link_generation, device)?,
        width: out(f.link_width, device)?,
        max_generation: out(f.max_link_generation, device)?,
        max_width: out(f.max_link_width, device)?,
    })
}
