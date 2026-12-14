//! NVIDIA's NVAPI, for what NVML does not offer on GeForce cards: the
//! hotspot, the memory junction and the core voltage (step 4e, approved on
//! 2026-12-14). Those calls are undocumented: their IDs and structures are
//! the ones LibreHardwareMonitor uses (`Interop/NvApi.cs`), and a driver may
//! drop them, so each one is optional and a failure shows `—`. Like NVML it
//! is loaded only from System32, and its handles stay on the GPU thread.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};

type Handle = *mut c_void;
/// `NvAPI_Status`: anything but `NVAPI_OK` means "not read".
type Status = i32;
const OK: Status = 0;
/// `NVAPI_MAX_PHYSICAL_GPUS`.
const MAX_GPUS: usize = 64;

const INITIALIZE: u32 = 0x0150_E828;
const ENUM_PHYSICAL_GPUS: u32 = 0xE5AC_921F;
const GET_BUS_ID: u32 = 0x1BE0_B8E5;
const GET_THERMAL_SENSORS: u32 = 0x65FE_3AAD;
const CLIENT_VOLT_RAILS_GET_STATUS: u32 = 0x465F_9BCF;

/// `MAKE_NVAPI_VERSION`: the structure's size and its version.
const fn version<T>(version: u32) -> u32 {
    size_of::<T>() as u32 | version << 16
}

#[repr(C)]
struct ThermalSensors {
    version: u32,
    /// One bit per sensor asked for.
    mask: u32,
    reserved: [i32; 8],
    /// In 1/256 °C.
    temperatures: [i32; 32],
}

/// 0x4C bytes; only the core voltage's place in it is known.
#[repr(C)]
struct VoltRails {
    version: u32,
    reserved: [u32; 9],
    core_microvolts: u32,
    core_microvolts_high: u32,
    reserved_end: [u32; 7],
}

type Initialize = unsafe extern "C" fn() -> Status;
type EnumGpus = unsafe extern "C" fn(*mut [Handle; MAX_GPUS], *mut u32) -> Status;
type BusId = unsafe extern "C" fn(Handle, *mut u32) -> Status;
type Thermal = unsafe extern "C" fn(Handle, *mut ThermalSensors) -> Status;
type Volt = unsafe extern "C" fn(Handle, *mut VoltRails) -> Status;

struct Gpu {
    handle: Handle,
    bus: Option<u32>,
    /// The sensors this GPU answers for, found once at load.
    thermal_mask: u32,
}

/// The library stays loaded for the life of the process: the GPU thread
/// keeps it until Spectrack closes.
/// NVAPI's module, freed when it does not start.
struct Library(HMODULE);

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: loaded in `load` and not used after this.
        unsafe { FreeLibrary(self.0) };
    }
}

pub struct NvApi {
    thermal: Option<Thermal>,
    volt: Option<Volt>,
    gpus: Vec<Gpu>,
}

impl NvApi {
    /// `None` without an NVIDIA driver, or when NVAPI does not start.
    pub fn load() -> Option<Self> {
        let name: Vec<u16> = "nvapi64.dll".encode_utf16().chain([0]).collect();
        // SAFETY: `name` is null-terminated and outlives the call.
        let module =
            unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if module.is_null() {
            return None;
        }
        let library = Library(module);
        // SAFETY: `module` is NVAPI and its only export used is
        // `nvapi_QueryInterface`, which takes an ID and returns a function.
        let query: unsafe extern "C" fn(u32) -> *mut c_void = unsafe {
            std::mem::transmute(GetProcAddress(
                module,
                c"nvapi_QueryInterface".as_ptr().cast(),
            )?)
        };
        // SAFETY: each type is the signature LibreHardwareMonitor declares
        // for that ID.
        let (initialize, enum_gpus, bus_id, thermal, volt) = unsafe {
            (
                function::<Initialize>(query, INITIALIZE)?,
                function::<EnumGpus>(query, ENUM_PHYSICAL_GPUS)?,
                function::<BusId>(query, GET_BUS_ID),
                function::<Thermal>(query, GET_THERMAL_SENSORS),
                function::<Volt>(query, CLIENT_VOLT_RAILS_GET_STATUS),
            )
        };
        // SAFETY: takes no arguments.
        if unsafe { initialize() } != OK {
            return None;
        }
        // Started, NVAPI may hold state in the module: it stays loaded for
        // the rest of the run.
        std::mem::forget(library);
        let mut handles = [null_mut(); MAX_GPUS];
        let mut count = 0;
        // SAFETY: NVAPI writes at most `MAX_GPUS` handles and the count.
        if unsafe { enum_gpus(&mut handles, &mut count) } != OK {
            return None;
        }
        let gpus = handles[..(count as usize).min(MAX_GPUS)]
            .iter()
            .map(|&handle| Gpu {
                handle,
                bus: bus(bus_id, handle),
                thermal_mask: thermal_mask(thermal, handle),
            })
            .collect();
        Some(Self {
            thermal,
            volt,
            gpus,
        })
    }

    /// The raw thermal sensors and core voltage of the GPU on PCI `bus`,
    /// which links it to NVML's device.
    pub fn sample(&self, bus: u32) -> (Vec<i32>, Option<u64>) {
        let Some(gpu) = self.gpus.iter().find(|gpu| gpu.bus == Some(bus)) else {
            return (Vec::new(), None);
        };
        let sensors = (gpu.thermal_mask != 0)
            .then(|| thermal_sensors(self.thermal, gpu.handle, gpu.thermal_mask))
            .flatten()
            .unwrap_or_default();
        (sensors, core_microvolts(self.volt, gpu.handle))
    }
}

/// # Safety
/// `F` must be the `extern "C"` function pointer type of the call `id` names.
unsafe fn function<F: Copy>(query: unsafe extern "C" fn(u32) -> *mut c_void, id: u32) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    // SAFETY: `query` is `nvapi_QueryInterface`; the caller vouches for `F`.
    let address = unsafe { query(id) };
    // SAFETY: as above; a null address is no function.
    (!address.is_null()).then(|| unsafe { std::mem::transmute_copy(&address) })
}

fn bus(function: Option<BusId>, handle: Handle) -> Option<u32> {
    let mut bus = 0;
    // SAFETY: `handle` came from NVAPI and `bus` outlives the call.
    (unsafe { function?(handle, &mut bus) } == OK).then_some(bus)
}

/// The sensors below the first one the GPU refuses, as LibreHardwareMonitor
/// probes them: asking for one it lacks fails the whole call.
fn thermal_mask(function: Option<Thermal>, handle: Handle) -> u32 {
    let refused = (0..32).find(|&bit| thermal_sensors(function, handle, 1 << bit).is_none());
    match refused {
        Some(bit) => (1u32 << bit) - 1,
        None => u32::MAX,
    }
}

fn thermal_sensors(function: Option<Thermal>, handle: Handle, mask: u32) -> Option<Vec<i32>> {
    let mut sensors = ThermalSensors {
        version: version::<ThermalSensors>(2),
        mask,
        reserved: [0; 8],
        temperatures: [0; 32],
    };
    // SAFETY: as in `bus`; `version` tells NVAPI the structure's layout.
    let status = unsafe { function?(handle, &mut sensors) };
    let count = 32 - mask.leading_zeros() as usize;
    (status == OK).then(|| sensors.temperatures[..count].to_vec())
}

fn core_microvolts(function: Option<Volt>, handle: Handle) -> Option<u64> {
    let mut rails = VoltRails {
        version: version::<VoltRails>(1),
        reserved: [0; 9],
        core_microvolts: 0,
        core_microvolts_high: 0,
        reserved_end: [0; 7],
    };
    // SAFETY: as in `bus`; `version` tells NVAPI the structure's layout.
    if unsafe { function?(handle, &mut rails) } != OK {
        return None;
    }
    Some(u64::from(rails.core_microvolts_high) << 32 | u64::from(rails.core_microvolts))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structures_have_the_sizes_nvapi_expects() {
        assert_eq!(version::<ThermalSensors>(2), 0x200A8);
        assert_eq!(version::<VoltRails>(1), 0x1004C);
        assert_eq!(std::mem::offset_of!(VoltRails, core_microvolts), 0x28);
    }
}
