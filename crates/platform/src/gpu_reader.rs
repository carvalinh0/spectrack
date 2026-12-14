//! The GPUs are read on their own thread: an NVML sample takes about 40 ms,
//! which would stall drawing. NVML's handles stay on that thread.

use crate::adapters::adapter_luids;
use crate::gpu_counters::GpuCounterQuery;
use crate::nvapi::NvApi;
use crate::nvml::Nvml;
use spectrack_core::gpu::{GpuCounters, GpuSample};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

pub struct GpuDevice {
    pub sample: GpuSample,
    /// The adapter's LUID as counter instances spell it; `None` when no
    /// adapter has the GPU's PCI address.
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
    let luids = adapter_luids();
    let mut counters = GpuCounterQuery::open();
    loop {
        let devices = nvml.iter().flat_map(|nvml| {
            (0..nvml.devices()).map(|index| {
                let address = nvml.pci_address(index);
                let mut sample = nvml.sample(index);
                if let Some((nvapi, (bus, _))) = nvapi.as_ref().zip(address) {
                    (sample.thermal_sensors, sample.core_microvolts) = nvapi.sample(bus);
                }
                GpuDevice {
                    sample,
                    luid: address.and_then(|address| {
                        luids
                            .iter()
                            .find(|(a, _)| *a == address)
                            .map(|(_, luid)| luid.clone())
                    }),
                }
            })
        });
        let report = GpuReport {
            devices: devices.collect(),
            counters: counters.as_mut().map(GpuCounterQuery::collect),
        };
        if reports.send(report).is_err() || wanted.recv().is_err() {
            return;
        }
        // Requests that came in while sampling ask for the same report.
        wanted.try_iter().count();
    }
}
