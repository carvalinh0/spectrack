//! The GPUs are read on their own thread: an NVML sample takes about 40 ms,
//! which would stall drawing. The libraries' handles stay on that thread.
//! NVIDIA's GPUs come from NVML, AMD's from ADLX and Intel's from IGCL;
//! each library lists only its own maker's GPUs.

use crate::adapters::{Adapter, adapters};
use crate::adlx::{AMD_VENDOR, Adlx};
use crate::gpu_counters::GpuCounterQuery;
use crate::igcl::Igcl;
use crate::nvapi::NvApi;
use crate::nvml::Nvml;
use spectrack_core::gpu::{GpuCounters, GpuSample};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

pub struct GpuDevice {
    pub sample: GpuSample,
    /// The adapter's LUID as counter instances spell it; `None` when no
    /// adapter matches the GPU.
    pub luid: Option<String>,
}

#[derive(Default)]
pub struct GpuReport {
    pub devices: Vec<GpuDevice>,
    /// `None` where Windows has no GPU counters.
    pub counters: Option<GpuCounters>,
}

pub struct GpuReader {
    requests: Sender<()>,
    reports: Receiver<GpuReport>,
    latest: GpuReport,
}

impl GpuReader {
    /// Waits for the first report, so the GPUs are known before the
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

    pub fn report(&self) -> &GpuReport {
        &self.latest
    }
}

fn read(wanted: &Receiver<()>, reports: &Sender<GpuReport>) {
    let nvml = Nvml::load();
    let nvapi = NvApi::load();
    let adlx = Adlx::load();
    let mut igcl = Igcl::load();
    let adapters = adapters();
    let mut counters = GpuCounterQuery::open();
    loop {
        let mut devices = Vec::new();
        if let Some(nvml) = &nvml {
            devices.extend(nvidia(nvml, nvapi.as_ref(), &adapters));
        }
        if let Some(adlx) = &adlx {
            devices.extend(amd(adlx, &adapters));
        }
        if let Some(igcl) = &mut igcl {
            devices.extend(intel(igcl, &adapters));
        }
        let report = GpuReport {
            devices,
            counters: counters.as_mut().map(GpuCounterQuery::collect),
        };
        if reports.send(report).is_err() || wanted.recv().is_err() {
            return;
        }
        // Requests that came in while sampling ask for the same report.
        wanted.try_iter().count();
    }
}

fn nvidia(nvml: &Nvml, nvapi: Option<&NvApi>, adapters: &[Adapter]) -> Vec<GpuDevice> {
    (0..nvml.devices())
        .map(|index| {
            let address = nvml.pci_address(index);
            let mut sample = nvml.sample(index);
            if let Some((nvapi, (bus, _))) = nvapi.zip(address) {
                (sample.thermal_sensors, sample.core_microvolts) = nvapi.sample(bus);
            }
            GpuDevice {
                sample,
                luid: address.and_then(|address| luid(adapters, |a| a.address == address)),
            }
        })
        .collect()
}

/// ADLX gives no PCI address, so its GPU is found by its device id; two
/// AMD GPUs of the same model share the first one's counters.
fn amd(adlx: &Adlx, adapters: &[Adapter]) -> Vec<GpuDevice> {
    (0..adlx.devices())
        .map(|index| GpuDevice {
            sample: adlx.sample(index),
            luid: adlx
                .device_id(index)
                .and_then(|device| luid(adapters, |a| a.ids == Some((AMD_VENDOR, device)))),
        })
        .collect()
}

fn intel(igcl: &mut Igcl, adapters: &[Adapter]) -> Vec<GpuDevice> {
    (0..igcl.devices())
        .map(|index| {
            let address = igcl.address(index);
            GpuDevice {
                sample: igcl.sample(index),
                luid: luid(adapters, |a| a.address == address),
            }
        })
        .collect()
}

fn luid(adapters: &[Adapter], matches: impl Fn(&Adapter) -> bool) -> Option<String> {
    adapters
        .iter()
        .find(|adapter| matches(adapter))
        .map(|adapter| adapter.luid.clone())
}
