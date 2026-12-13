/// One reading of everything the overlay shows. `None` means the value could
/// not be read: it is shown as `—`, never replaced by an invented value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// Frames the game itself renders per second.
    pub fps: Option<f32>,
    /// Frames shown per second with frame generation on, generated ones
    /// included; `None` when it is off. Shown apart, in parentheses, because
    /// generated frames do not make the game respond faster.
    pub frame_generation_fps: Option<f32>,
    pub frame_time_ms: Option<f32>,
    pub low_1_fps: Option<f32>,
    pub low_01_fps: Option<f32>,
    pub cpu_usage_pct: Option<f32>,
    pub cpu_temp_c: Option<f32>,
    pub gpu_usage_pct: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    pub ram_used_gb: Option<f32>,
    pub ram_total_gb: Option<f32>,
    /// VRAM used by the game alone; the rest of `vram_used_gb` belongs to
    /// other processes.
    pub vram_game_gb: Option<f32>,
    pub vram_used_gb: Option<f32>,
    pub vram_total_gb: Option<f32>,
    /// Recent frame times, oldest first.
    pub frame_times_ms: Vec<f32>,
}
