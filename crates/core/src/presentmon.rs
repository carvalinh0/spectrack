//! Reads the CSV that Intel PresentMon writes, one row per `Present()` call
//! of any process (user ruling, 2026-12-13: frames come from a bundled
//! PresentMon, so the numbers match the reference tool). Columns are found
//! by name in the header, so a newer PresentMon that adds or reorders
//! columns still reads.

/// Where the columns this reader needs are, by their header names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Columns {
    application: usize,
    process_id: usize,
    swap_chain: usize,
    runtime: usize,
    present_mode: usize,
    frame_type: usize,
    time: usize,
    between_presents: usize,
    between_display_change: usize,
    until_displayed: usize,
    cpu_busy: usize,
    gpu_busy: usize,
    click_to_photon: usize,
    pc_latency: usize,
}

/// One `Present()` call. A value PresentMon writes as `NA` is `None`.
#[derive(Clone, Debug, PartialEq)]
pub struct Present {
    /// The executable's file name, such as "Game.exe".
    pub application: String,
    pub process_id: u32,
    /// A process can present to more than one window, such as a launcher
    /// and the game; each has its own swap chain.
    pub swap_chain: u64,
    /// "DXGI", "D3D9" or "Other".
    pub runtime: String,
    /// Such as "Hardware: Independent Flip" or "Composed: Flip".
    pub present_mode: String,
    /// Made by frame generation instead of by the game.
    pub generated: bool,
    /// When the call was made, from the start of the capture.
    pub time_ms: f64,
    pub between_presents_ms: f32,
    /// `None` when the frame never reached the screen: it was dropped.
    pub between_display_change_ms: Option<f32>,
    /// From the start of the frame on the CPU until it was shown.
    pub display_latency_ms: Option<f32>,
    pub gpu_busy_ms: Option<f32>,
    /// From the first mouse click the frame answers until it was shown.
    pub click_latency_ms: Option<f32>,
    /// NVIDIA Reflex's PC latency, only from games that send its markers.
    pub pc_latency_ms: Option<f32>,
}

/// FrameType texts PresentMon 2.6.1 writes for frames that frame generation
/// made, as found in its executable next to "Application" and "Unknown"
/// (its enum names, such as `AMD_AFMF`, never reach the CSV). NVIDIA DLSS
/// frame generation and AMD FSR frame generation have no text of their own.
const GENERATED: [&str; 2] = ["Intel XeSS-FG", "AMD AFMF"];

impl Columns {
    /// `None` when a column this reader needs is missing.
    pub fn from_header(header: &str) -> Option<Self> {
        let names: Vec<&str> = header
            .trim_start_matches('\u{feff}')
            .trim_end()
            .split(',')
            .collect();
        let find = |name: &str| names.iter().position(|n| *n == name);
        Some(Self {
            application: find("Application")?,
            process_id: find("ProcessID")?,
            swap_chain: find("SwapChainAddress")?,
            runtime: find("PresentRuntime")?,
            present_mode: find("PresentMode")?,
            frame_type: find("FrameType")?,
            time: find("TimeInMs")?,
            between_presents: find("MsBetweenPresents")?,
            between_display_change: find("MsBetweenDisplayChange")?,
            until_displayed: find("MsUntilDisplayed")?,
            cpu_busy: find("MsCPUBusy")?,
            gpu_busy: find("MsGPUBusy")?,
            click_to_photon: find("MsClickToPhotonLatency")?,
            pc_latency: find("MsPCLatency")?,
        })
    }

    /// `None` for a row that does not parse, such as one cut short.
    pub fn parse(&self, line: &str) -> Option<Present> {
        let fields: Vec<&str> = line.trim_end().split(',').collect();
        let text = |index: usize| fields.get(index).map(|field| field.to_string());
        let value = |index: usize| optional(fields.get(index)?);
        let until_displayed = value(self.until_displayed)?;
        let cpu_busy = value(self.cpu_busy)?;
        Some(Present {
            application: text(self.application)?,
            process_id: fields.get(self.process_id)?.parse().ok()?,
            swap_chain: hex(fields.get(self.swap_chain)?)?,
            runtime: text(self.runtime)?,
            present_mode: text(self.present_mode)?,
            generated: GENERATED.contains(fields.get(self.frame_type)?),
            time_ms: fields
                .get(self.time)?
                .parse()
                .ok()
                .filter(|ms: &f64| ms.is_finite())?,
            between_presents_ms: time(fields.get(self.between_presents)?)?,
            between_display_change_ms: value(self.between_display_change)?,
            display_latency_ms: until_displayed.zip(cpu_busy).map(|(a, b)| a + b),
            gpu_busy_ms: value(self.gpu_busy)?,
            click_latency_ms: value(self.click_to_photon)?,
            pc_latency_ms: value(self.pc_latency)?,
        })
    }
}

/// `Some(None)` for `NA`, `None` for a field that is not a time.
fn optional(field: &str) -> Option<Option<f32>> {
    match field {
        "NA" => Some(None),
        number => time(number).map(Some),
    }
}

/// Rust also reads "NaN" and "inf" as numbers; one such time would make
/// every sum it enters NaN for the whole window, so the row is skipped.
fn time(field: &str) -> Option<f32> {
    let time: f32 = field.parse().ok()?;
    (time.is_finite() && time >= 0.0).then_some(time)
}

fn hex(field: &str) -> Option<u64> {
    u64::from_str_radix(field.trim_start_matches("0x"), 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded from PresentMon 2.6.1 on 2026-12-13.
    const HEADER: &str = "\u{feff}Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentFlags,AllowsTearing,PresentMode,FrameType,TimeInMs,MsBetweenSimulationStart,MsBetweenPresents,MsBetweenDisplayChange,MsInPresentAPI,MsRenderPresentLatency,MsUntilDisplayed,MsPCLatency,CPUStartTimeInMs,MsBetweenAppStart,MsCPUBusy,MsCPUWait,MsGPULatency,MsGPUTime,MsGPUBusy,MsGPUWait,MsAnimationError,AnimationTime,MsFlipDelay,MsAllInputToPhotonLatency,MsClickToPhotonLatency";
    const SHOWN: &str = "zen.exe,16600,0x1FE11581BD0,DXGI,1,256,0,Hardware Composed: Independent Flip,Application,51.9835,NA,33.36360000000000,33.36400000000000,0.11420000000000,7.68040000000000,11.6452,NA,18.8181,33.2796,33.1654,0.1142,8.2976,32.5482,10.4636,22.0846,-17.3691,18.8181,NA,NA,NA";
    const DROPPED: &str = "dwm.exe,2032,0x100000000,Other,-1,0,0,Hardware: Legacy Flip,Application,2591.5376,NA,3.91720000000000,NA,0.00000000000000,0.00000000000000,NA,NA,2587.6204,3.9172,3.9172,0.0000,0.0000,0.0000,0.0000,0.0000,NA,NA,NA,NA,NA";

    fn columns() -> Columns {
        Columns::from_header(HEADER).unwrap()
    }

    #[test]
    fn a_shown_frame_reads_every_column_it_needs() {
        let present = columns().parse(SHOWN).unwrap();
        assert_eq!(
            present,
            Present {
                application: "zen.exe".into(),
                process_id: 16600,
                swap_chain: 0x1FE11581BD0,
                runtime: "DXGI".into(),
                present_mode: "Hardware Composed: Independent Flip".into(),
                generated: false,
                time_ms: 51.9835,
                between_presents_ms: 33.3636,
                between_display_change_ms: Some(33.364),
                display_latency_ms: Some(11.6452 + 33.1654),
                gpu_busy_ms: Some(10.4636),
                click_latency_ms: None,
                pc_latency_ms: None,
            }
        );
    }

    #[test]
    fn a_dropped_frame_has_no_display_values() {
        let present = columns().parse(DROPPED).unwrap();
        assert_eq!(present.between_display_change_ms, None);
        assert_eq!(present.display_latency_ms, None);
        assert_eq!(present.gpu_busy_ms, Some(0.0));
    }

    #[test]
    fn only_frame_generation_types_count_as_generated() {
        let columns = columns();
        let typed = |frame_type| {
            let line = SHOWN.replace(",Application,", &format!(",{frame_type},"));
            columns.parse(&line).unwrap().generated
        };
        // The texts PresentMon writes, not the names of its enum.
        assert!(typed("AMD AFMF"));
        assert!(typed("Intel XeSS-FG"));
        assert!(!typed("Unknown"));
        assert!(!typed("Application"));
    }

    #[test]
    fn columns_are_found_by_name_and_a_missing_one_refuses_the_header() {
        let swapped = HEADER.replace("Application,ProcessID", "ProcessID,Application");
        let line = SHOWN.replace("zen.exe,16600", "16600,zen.exe");
        let present = Columns::from_header(&swapped)
            .unwrap()
            .parse(&line)
            .unwrap();
        assert_eq!(
            (present.process_id, present.application.as_str()),
            (16600, "zen.exe")
        );
        assert_eq!(
            Columns::from_header(&HEADER.replace(",MsGPUBusy", "")),
            None
        );
    }

    #[test]
    fn a_row_cut_short_or_with_text_for_a_number_is_skipped() {
        let columns = columns();
        assert_eq!(columns.parse("zen.exe,16600,0x1"), None);
        assert_eq!(columns.parse(&SHOWN.replace(",10.4636,", ",busy,")), None);
        assert_eq!(columns.parse(&SHOWN.replace(",16600,", ",pid,")), None);
    }

    #[test]
    fn a_time_that_is_not_finite_or_negative_skips_the_row() {
        let columns = columns();
        for bad in ["NaN", "inf", "-1.5"] {
            let line = SHOWN.replace(",33.36360000000000,", &format!(",{bad},"));
            assert_eq!(columns.parse(&line), None, "{bad}");
            let line = SHOWN.replace(",10.4636,", &format!(",{bad},"));
            assert_eq!(columns.parse(&line), None, "{bad}");
        }
        let line = SHOWN.replace(",0x1FE11581BD0,", ",chain,");
        assert_eq!(columns.parse(&line), None);
    }
}
