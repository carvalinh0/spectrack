//! AMD's ADLX, from the `amdadlx64.dll` the Adrenalin driver installs in
//! System32. Like NVML it is loaded at run time and only from System32, so
//! Spectrack starts without an AMD driver. Its C interface hands out
//! objects whose first field points to their table of functions; the slots
//! used here are counted from 0 in the C tables of the ADLX SDK headers
//! (`ISystem.h`, `ICollections.h`, `IPerformanceMonitoring.h`, MIT).
//! A wrong slot would call the wrong function, so each is named after its
//! header entry. Not checked on real hardware: the GPU here is NVIDIA's.

use crate::nvml::symbol;
use spectrack_core::gpu::GpuSample;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};

/// A pointer to an ADLX interface.
type Object = *mut c_void;
/// `ADLX_RESULT`: anything but `ADLX_OK` means "not read", including
/// `ADLX_NOT_SUPPORTED` for a metric the GPU lacks.
type Result = i32;
const OK: Result = 0;
/// AMD's PCI vendor id, which links an ADLX GPU to its Windows adapter.
pub const AMD_VENDOR: u32 = 0x1002;
const MIB: u64 = 1024 * 1024;

// `IADLXSystem`, which does not start with `Acquire` and `Release`.
const SYSTEM_GET_GPUS: usize = 1;
const SYSTEM_GET_PERFORMANCE_MONITORING: usize = 9;
// Every other interface starts with `Acquire`, `Release`, `QueryInterface`.
const RELEASE: usize = 1;
// `IADLXGPUList`.
const LIST_SIZE: usize = 3;
const LIST_AT_GPU: usize = 11;
// `IADLXGPU`.
const GPU_NAME: usize = 7;
const GPU_TOTAL_VRAM: usize = 11;
const GPU_DEVICE_ID: usize = 14;
// `IADLXPerformanceMonitoringServices`.
const MONITORING_CURRENT_GPU_METRICS: usize = 18;
// `IADLXGPUMetrics`.
const METRICS_USAGE: usize = 4;
const METRICS_CLOCK: usize = 5;
const METRICS_VRAM_CLOCK: usize = 6;
const METRICS_TEMPERATURE: usize = 7;
const METRICS_HOTSPOT: usize = 8;
const METRICS_POWER: usize = 9;
const METRICS_BOARD_POWER: usize = 10;
const METRICS_FAN_RPM: usize = 11;
const METRICS_VRAM_MB: usize = 12;
const METRICS_VOLTAGE_MV: usize = 13;

type Get<T> = unsafe extern "system" fn(Object, *mut T) -> Result;

/// ADLX's objects are pointers, so this stays on the thread that loaded it.
pub struct Adlx {
    module: HMODULE,
    terminate: unsafe extern "C" fn() -> Result,
    monitoring: Object,
    gpus: Vec<Object>,
}

impl Adlx {
    /// `None` without an AMD driver, or when ADLX does not start.
    pub fn load() -> Option<Self> {
        let name: Vec<u16> = "amdadlx64.dll".encode_utf16().chain([0]).collect();
        // SAFETY: `name` is null-terminated and outlives the call.
        let module =
            unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if module.is_null() {
            return None;
        }
        // SAFETY: `module` is ADLX.
        let Some((terminate, system)) = (unsafe { initialize(module) }) else {
            // SAFETY: loaded above; nothing from it is kept.
            unsafe { FreeLibrary(module) };
            return None;
        };
        let mut adlx = Self {
            module,
            terminate,
            monitoring: null_mut(),
            gpus: Vec::new(),
        };
        // SAFETY: `system` is the live system object ADLX gave; from here
        // on `Drop` releases what is kept and terminates ADLX.
        unsafe { adlx.find_gpus(system) };
        (!adlx.monitoring.is_null()).then_some(adlx)
    }

    /// # Safety
    /// `system` must be ADLX's live system object.
    unsafe fn find_gpus(&mut self, system: Object) {
        // SAFETY: each slot below has the type its header gives it; the
        // out-pointers live through the calls.
        unsafe {
            let list = get(system, SYSTEM_GET_GPUS, null_mut::<c_void>());
            self.monitoring =
                get(system, SYSTEM_GET_PERFORMANCE_MONITORING, null_mut()).unwrap_or(null_mut());
            let Some(list) = list.filter(|list| !list.is_null()) else {
                return;
            };
            let size = slot::<unsafe extern "system" fn(Object) -> u32>(list, LIST_SIZE)(list);
            type At = unsafe extern "system" fn(Object, u32, *mut Object) -> Result;
            let at = slot::<At>(list, LIST_AT_GPU);
            for index in 0..size {
                let mut gpu = null_mut();
                if at(list, index, &mut gpu) == OK && !gpu.is_null() {
                    self.gpus.push(gpu);
                }
            }
            release(list);
        }
    }

    pub fn devices(&self) -> usize {
        self.gpus.len()
    }

    /// The PCI device id, which ADLX gives as hexadecimal text.
    pub fn device_id(&self, index: usize) -> Option<u32> {
        // SAFETY: a live GPU object; the text is ADLX's, copied at once.
        let text = unsafe { text(self.gpus[index], GPU_DEVICE_ID)? };
        u32::from_str_radix(text.trim_start_matches("0x"), 16).ok()
    }

    pub fn sample(&self, index: usize) -> GpuSample {
        let gpu = self.gpus[index];
        type Current = unsafe extern "system" fn(Object, Object, *mut Object) -> Result;
        let mut metrics = null_mut();
        // SAFETY: live objects, the slot's header type, and an out-pointer
        // that lives through the call.
        let read = unsafe {
            slot::<Current>(self.monitoring, MONITORING_CURRENT_GPU_METRICS)(
                self.monitoring,
                gpu,
                &mut metrics,
            ) == OK
                && !metrics.is_null()
        };
        // SAFETY: a live GPU object and its header's types.
        let (name, total_mb) = unsafe { (text(gpu, GPU_NAME), get(gpu, GPU_TOTAL_VRAM, 0u32)) };
        let mut sample = GpuSample {
            name: name.unwrap_or_default(),
            memory_total_bytes: total_mb.map(|mb| u64::from(mb) * MIB),
            ..GpuSample::default()
        };
        if read {
            // SAFETY: `metrics` is the live object ADLX just gave; released
            // after its values are copied.
            unsafe {
                fill(&mut sample, metrics);
                release(metrics);
            }
        }
        sample
    }
}

impl Drop for Adlx {
    fn drop(&mut self) {
        // SAFETY: each object was given by ADLX and is not used after
        // this; terminating last pairs the initialization in `load`.
        unsafe {
            for &gpu in &self.gpus {
                release(gpu);
            }
            if !self.monitoring.is_null() {
                release(self.monitoring);
            }
            (self.terminate)();
            FreeLibrary(self.module);
        }
    }
}

/// Starts ADLX at the version the installed library reports, which it
/// always accepts; every slot used here exists since ADLX 1.0.
///
/// # Safety
/// `module` must be ADLX.
unsafe fn initialize(module: HMODULE) -> Option<(unsafe extern "C" fn() -> Result, Object)> {
    // SAFETY: the types are those of the SDK helper's calls (`ADLXHelper.c`).
    unsafe {
        let query =
            symbol::<unsafe extern "C" fn(*mut u64) -> Result>(module, c"ADLXQueryFullVersion")?;
        let start =
            symbol::<unsafe extern "C" fn(u64, *mut Object) -> Result>(module, c"ADLXInitialize")?;
        let terminate = symbol::<unsafe extern "C" fn() -> Result>(module, c"ADLXTerminate")?;
        let mut version = 0;
        let mut system = null_mut();
        let started = query(&mut version) == OK && start(version, &mut system) == OK;
        (started && !system.is_null()).then_some((terminate, system))
    }
}

/// Copies what the metrics hold into `sample`; a metric the GPU lacks
/// stays `None`.
///
/// # Safety
/// `metrics` must be a live `IADLXGPUMetrics`.
unsafe fn fill(sample: &mut GpuSample, metrics: Object) {
    let whole = |value: Option<f64>| value.map(|v| v.round().max(0.0) as u32);
    let positive = |value: Option<i32>| value.and_then(|v| u32::try_from(v).ok());
    // SAFETY: each slot's value type is the one its header gives.
    unsafe {
        let power = get(metrics, METRICS_BOARD_POWER, 0.0).or(get(metrics, METRICS_POWER, 0.0));
        sample.gpu_percent = whole(get(metrics, METRICS_USAGE, 0.0));
        sample.temperature_c = whole(get(metrics, METRICS_TEMPERATURE, 0.0));
        sample.hotspot_c = get(metrics, METRICS_HOTSPOT, 0.0f64).map(|c| c as f32);
        sample.core_clock_mhz = positive(get(metrics, METRICS_CLOCK, 0));
        sample.memory_clock_mhz = positive(get(metrics, METRICS_VRAM_CLOCK, 0));
        sample.memory_used_bytes =
            positive(get(metrics, METRICS_VRAM_MB, 0)).map(|mb| u64::from(mb) * MIB);
        sample.power_mw = whole(power.map(|watts| watts * 1000.0));
        sample.fan_rpm = positive(get(metrics, METRICS_FAN_RPM, 0))
            .into_iter()
            .collect();
        sample.core_microvolts =
            positive(get(metrics, METRICS_VOLTAGE_MV, 0)).map(|mv| u64::from(mv) * 1000);
    }
}

/// The function in slot `index` of `object`'s table.
///
/// # Safety
/// `object` must be a live ADLX object whose table has a function of type
/// `F` at `index`.
unsafe fn slot<F: Copy>(object: Object, index: usize) -> F {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    // SAFETY: an ADLX object starts with a pointer to its table of
    // function pointers; the caller vouches for the slot and its type.
    unsafe {
        let table = *object.cast::<*const usize>();
        std::mem::transmute_copy(&*table.add(index))
    }
}

/// Calls a getter that fills one value.
///
/// # Safety
/// As `slot`, for a function of type `Get<T>`.
unsafe fn get<T: Copy>(object: Object, index: usize, mut value: T) -> Option<T> {
    // SAFETY: the caller vouches for the slot; `value` outlives the call.
    unsafe { (slot::<Get<T>>(object, index)(object, &mut value) == OK).then_some(value) }
}

/// Calls a getter that gives text ADLX keeps, and copies it.
///
/// # Safety
/// As `slot`, for a function of type `Get<*const c_char>`.
unsafe fn text(object: Object, index: usize) -> Option<String> {
    // SAFETY: the caller vouches for the slot; ADLX's text is
    // null-terminated and lives as long as `object`.
    unsafe {
        let pointer = get(object, index, null::<c_char>()).filter(|p| !p.is_null())?;
        Some(CStr::from_ptr(pointer).to_string_lossy().into_owned())
    }
}

/// # Safety
/// `object` must be a live ADLX object other than the system, not used
/// after this.
unsafe fn release(object: Object) {
    // SAFETY: `Release` is slot 1 of every such interface.
    unsafe { slot::<unsafe extern "system" fn(Object) -> i32>(object, RELEASE)(object) };
}
