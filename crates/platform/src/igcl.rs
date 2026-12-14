//! Intel's IGCL, from the `ControlLib.dll` the Intel graphics driver
//! installs in System32. Like NVML it is loaded at run time and only from
//! System32, so Spectrack starts without an Intel driver. The structs
//! mirror `igcl_api.h` (version 1.1) field for field. Not checked on real
//! hardware: the GPU here is NVIDIA's.

use crate::nvml::symbol;
use spectrack_core::gpu::{GpuSample, IgclCounters, igcl_rates, igcl_value};
use std::ffi::{c_char, c_void};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};

type Handle = *mut c_void;
/// `ctl_result_t`; anything but `CTL_RESULT_SUCCESS` means "not read".
type Result = u32;
const SUCCESS: Result = 0;
/// `CTL_IMPL_VERSION`, the 1.1 these structs follow.
const API_VERSION: u32 = 0x0001_0001;
/// `CTL_INIT_FLAG_USE_LEVEL_ZERO`, which the telemetry needs.
const USE_LEVEL_ZERO: u32 = 1;
/// `CTL_DEVICE_TYPE_GRAPHICS`; the other type is the system itself.
const GRAPHICS: u32 = 1;
/// The properties version that has `adapter_bdf`.
const PROPERTIES_VERSION: u8 = 2;
/// The telemetry version that has the fields after `totalCardEnergyCounter`.
const TELEMETRY_VERSION: u8 = 1;
// `ctl_units_t`.
const VOLTS: u32 = 3;
const RPM: u32 = 9;
const PERCENT: u32 = 11;
const MILLIVOLTS: u32 = 13;

/// `ctl_init_args_t`.
#[repr(C)]
#[derive(Default)]
struct InitArgs {
    size: u32,
    version: u8,
    app_version: u32,
    flags: u32,
    supported_version: u32,
    application_uid: [u8; 16],
}

/// `ctl_device_adapter_properties_t`.
#[repr(C)]
struct Properties {
    size: u32,
    version: u8,
    device_id: *mut c_void,
    device_id_size: u32,
    device_type: u32,
    supported_subfunction_flags: u32,
    driver_version: u64,
    firmware_version: [u64; 3],
    pci_vendor_id: u32,
    pci_device_id: u32,
    rev_id: u32,
    num_eus_per_sub_slice: u32,
    num_sub_slices_per_slice: u32,
    num_slices: u32,
    name: [c_char; 100],
    graphics_adapter_properties: u32,
    frequency: u32,
    pci_subsys_id: u16,
    pci_subsys_vendor_id: u16,
    adapter_bdf: [u8; 3],
    num_xe_cores: u32,
    reserved: [u8; 108],
}

/// `ctl_oc_telemetry_item_t`; the C `bool` is read as a byte so a driver
/// that writes another value than 0 or 1 cannot make it invalid.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Item {
    supported: u8,
    units: u32,
    data_type: u32,
    value: u64,
}

impl Item {
    fn value(&self) -> Option<f64> {
        igcl_value(self.supported != 0, self.data_type, self.value)
    }
}

/// `ctl_psu_info_t`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Psu {
    supported: u8,
    psu_type: u32,
    energy_counter: Item,
    voltage: Item,
}

/// `ctl_power_telemetry_t`; the fields not read are kept as groups.
#[repr(C)]
#[derive(Default)]
struct Telemetry {
    size: u32,
    version: u8,
    time_stamp: Item,
    gpu_energy_counter: Item,
    gpu_voltage: Item,
    gpu_clock: Item,
    gpu_temperature: Item,
    global_activity_counter: Item,
    engine_activity_counters: [Item; 2],
    gpu_limited: [u8; 5],
    vram_energy_counter: Item,
    vram_voltage: Item,
    vram_clock: Item,
    vram_rest: [Item; 4],
    vram_limited: [u8; 5],
    total_card_energy_counter: Item,
    psu: [Psu; 5],
    fan_speed: [Item; 5],
    rest: [Item; 9],
}

struct Device {
    handle: Handle,
    name: String,
    address: (u32, u32),
    /// The previous read, which power and usage are measured from.
    counters: Option<IgclCounters>,
}

/// IGCL's handles are pointers, so this stays on the thread that loaded it.
pub struct Igcl {
    module: HMODULE,
    api: Handle,
    close: unsafe extern "C" fn(Handle) -> Result,
    telemetry: unsafe extern "C" fn(Handle, *mut Telemetry) -> Result,
    devices: Vec<Device>,
}

impl Igcl {
    /// `None` without an Intel driver, or when IGCL does not start.
    pub fn load() -> Option<Self> {
        let name: Vec<u16> = "ControlLib.dll".encode_utf16().chain([0]).collect();
        // SAFETY: `name` is null-terminated and outlives the call.
        let module =
            unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if module.is_null() {
            return None;
        }
        // SAFETY: `module` is IGCL.
        let igcl = unsafe { start(module) };
        if igcl.is_none() {
            // SAFETY: loaded above; nothing from it is kept.
            unsafe { FreeLibrary(module) };
        }
        igcl
    }

    pub fn devices(&self) -> usize {
        self.devices.len()
    }

    /// The `(bus, device)` part of the PCI address.
    pub fn address(&self, index: usize) -> (u32, u32) {
        self.devices[index].address
    }

    /// Power and usage need two reads, so the first sample has neither.
    /// IGCL answers the same within 50 ms, longer than no update interval.
    pub fn sample(&mut self, index: usize) -> GpuSample {
        let device = &mut self.devices[index];
        let mut sample = GpuSample {
            name: device.name.clone(),
            ..GpuSample::default()
        };
        let mut telemetry = Telemetry {
            size: size_of::<Telemetry>() as u32,
            version: TELEMETRY_VERSION,
            ..Telemetry::default()
        };
        // SAFETY: a live device handle and a struct of the size it states,
        // which outlives the call.
        if unsafe { (self.telemetry)(device.handle, &mut telemetry) } != SUCCESS {
            return sample;
        }
        let counters = IgclCounters {
            seconds: telemetry.time_stamp.value(),
            energy_joules: telemetry
                .total_card_energy_counter
                .value()
                .or(telemetry.gpu_energy_counter.value()),
            busy_seconds: telemetry.global_activity_counter.value(),
        };
        if let Some(before) = device.counters.replace(counters) {
            (sample.power_mw, sample.gpu_percent) = igcl_rates(&before, &counters);
        }
        fill(&mut sample, &telemetry);
        sample
    }
}

impl Drop for Igcl {
    fn drop(&mut self) {
        // SAFETY: the handle came from `ctlInit` and is not used after
        // this; the device handles belong to it.
        unsafe {
            (self.close)(self.api);
            FreeLibrary(self.module);
        }
    }
}

/// Starts IGCL and lists its graphics devices.
///
/// # Safety
/// `module` must be IGCL.
unsafe fn start(module: HMODULE) -> Option<Igcl> {
    type Init = unsafe extern "C" fn(*mut InitArgs, *mut Handle) -> Result;
    type Enumerate = unsafe extern "C" fn(Handle, *mut u32, *mut Handle) -> Result;
    // SAFETY: each type is its function's signature in `igcl_api.h`.
    let (init, close, enumerate, telemetry) = unsafe {
        (
            symbol::<Init>(module, c"ctlInit")?,
            symbol(module, c"ctlClose")?,
            symbol::<Enumerate>(module, c"ctlEnumerateDevices")?,
            symbol(module, c"ctlPowerTelemetryGet")?,
        )
    };
    let mut args = InitArgs {
        size: size_of::<InitArgs>() as u32,
        app_version: API_VERSION,
        flags: USE_LEVEL_ZERO,
        ..InitArgs::default()
    };
    let mut api = null_mut();
    // SAFETY: `args` states its size and outlives the call.
    if unsafe { init(&mut args, &mut api) } != SUCCESS || api.is_null() {
        return None;
    }
    let mut igcl = Igcl {
        module,
        api,
        close,
        telemetry,
        devices: Vec::new(),
    };
    let mut count = 0;
    // SAFETY: with no buffer the call only reports the count.
    if unsafe { enumerate(api, &mut count, null_mut()) } == SUCCESS {
        let mut handles = vec![null_mut(); count as usize];
        // SAFETY: `handles` holds `count` entries and outlives the call.
        if unsafe { enumerate(api, &mut count, handles.as_mut_ptr()) } == SUCCESS {
            handles.truncate(count as usize);
            // SAFETY: `module` is IGCL and the handles are its devices.
            igcl.devices = unsafe { describe(module, &handles) };
        }
    }
    Some(igcl)
}

/// The graphics devices among `handles`, with their name and address.
///
/// # Safety
/// `module` must be IGCL and `handles` its live device handles.
unsafe fn describe(module: HMODULE, handles: &[Handle]) -> Vec<Device> {
    type Get = unsafe extern "C" fn(Handle, *mut Properties) -> Result;
    // SAFETY: the type is the function's signature in `igcl_api.h`.
    let Some(get) = (unsafe { symbol::<Get>(module, c"ctlGetDeviceProperties") }) else {
        return Vec::new();
    };
    handles
        .iter()
        .filter_map(|&handle| {
            // IGCL writes the adapter's LUID here; the PCI address is what
            // links the device to its Windows adapter.
            let mut luid = [0u8; 8];
            // SAFETY: every field is an integer, an array of them or a
            // pointer, for which all zeroes is valid.
            let mut properties: Properties = unsafe { std::mem::zeroed() };
            properties.size = size_of::<Properties>() as u32;
            properties.version = PROPERTIES_VERSION;
            properties.device_id = luid.as_mut_ptr().cast();
            properties.device_id_size = luid.len() as u32;
            // SAFETY: a live handle; `properties` states its size and
            // points to a buffer of the size it gives, both outliving the
            // call.
            let read = unsafe { get(handle, &mut properties) } == SUCCESS;
            (read && properties.device_type == GRAPHICS).then(|| Device {
                handle,
                name: text(&properties.name),
                address: (
                    u32::from(properties.adapter_bdf[0]),
                    u32::from(properties.adapter_bdf[1]),
                ),
                counters: None,
            })
        })
        .collect()
}

/// The text up to the first null, or the whole array when it has none.
fn text(raw: &[c_char]) -> String {
    let bytes: Vec<u8> = raw
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Copies the instant values; a value the GPU lacks stays `None`.
fn fill(sample: &mut GpuSample, telemetry: &Telemetry) {
    let whole = |item: &Item| item.value().map(|v| v.round().max(0.0) as u32);
    sample.temperature_c = whole(&telemetry.gpu_temperature);
    sample.core_clock_mhz = whole(&telemetry.gpu_clock);
    sample.memory_clock_mhz = whole(&telemetry.vram_clock);
    sample.core_microvolts = telemetry.gpu_voltage.value().and_then(|v| {
        let per_unit = match telemetry.gpu_voltage.units {
            VOLTS => 1e6,
            MILLIVOLTS => 1e3,
            _ => return None,
        };
        Some((v * per_unit).round().max(0.0) as u64)
    });
    for fan in &telemetry.fan_speed {
        match (fan.units, whole(fan)) {
            (RPM, Some(rpm)) => sample.fan_rpm.push(rpm),
            (PERCENT, Some(percent)) => sample.fan_percent.push(percent),
            _ => {}
        }
    }
}
