//! The frames of every process PresentMon reports, kept apart so the
//! overlay can show the one in focus. Time is PresentMon's own clock, the
//! `time_ms` of the newest present, so no wall clock is read here.

use crate::frames::{CURRENT_MS, FrameSummary, FrameWindow, Lows, WINDOW_MS};
use crate::presentmon::Present;
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Debug, Default)]
pub struct Capture {
    /// By process and swap chain: a launcher window and the game in one
    /// process would otherwise mix 100 fps and 30 fps into one average.
    processes: HashMap<(u32, u64), ProcessFrames>,
    newest_ms: f64,
}

/// What one process's frames say. Latencies and GPU Busy are means over
/// the last `CURRENT_MS`, like the FPS; a value no frame had is `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessSummary {
    pub frames: FrameSummary,
    /// Frames shown per second, generated ones included. `None` unless
    /// frame generation made some of them.
    pub displayed_fps: Option<f32>,
    pub display_latency_ms: Option<f32>,
    pub click_latency_ms: Option<f32>,
    pub pc_latency_ms: Option<f32>,
    pub gpu_busy_ms: Option<f32>,
    /// Frames that never reached the screen within the last `WINDOW_MS`.
    pub dropped: usize,
    pub application: String,
    pub runtime: String,
    pub present_mode: String,
}

#[derive(Clone, Debug, Default)]
struct ProcessFrames {
    /// Times between the game's own frames, for FPS and the lows.
    game: FrameWindow,
    /// Time of generated frames since the game's last frame: a game frame
    /// lasts until the game's next one, whatever was shown between.
    since_game_ms: f32,
    /// When the game last sent NVIDIA Reflex markers.
    reflex_ms: Option<f64>,
    /// Oldest first, covering `WINDOW_MS`.
    shown: VecDeque<Shown>,
    application: String,
    runtime: String,
    present_mode: String,
}

#[derive(Clone, Copy, Debug)]
struct Shown {
    time_ms: f64,
    /// The game frame's time, as the FPS counts it; `None` for a
    /// generated frame.
    game_ms: Option<f32>,
    generated: bool,
    display_change_ms: Option<f32>,
    display_latency_ms: Option<f32>,
    click_latency_ms: Option<f32>,
    pc_latency_ms: Option<f32>,
    gpu_busy_ms: Option<f32>,
}

impl Capture {
    /// Adds a present, and forgets processes that presented nothing for
    /// `WINDOW_MS`, so closed programs do not pile up.
    pub fn push(&mut self, present: Present) {
        self.newest_ms = self.newest_ms.max(present.time_ms);
        let key = (present.process_id, present.swap_chain);
        let process = self.processes.entry(key).or_default();
        process.push(present);
        let oldest = self.newest_ms - WINDOW_MS;
        self.processes
            .retain(|_, process| process.newest_ms().is_some_and(|time| time >= oldest));
    }

    /// `None` for a process with no recent present. A game that stopped
    /// presenting for `CURRENT_MS` while other programs went on is hung:
    /// its FPS is 0 rather than the last second it drew.
    pub fn summary(&self, process_id: u32, lows: Lows) -> Option<ProcessSummary> {
        let process = self.busiest(process_id)?;
        let mut summary = process.summary(lows);
        let silent_ms = self.newest_ms - process.newest_ms().unwrap_or(self.newest_ms);
        if silent_ms >= CURRENT_MS {
            summary.frames.fps = Some(0.0);
            summary.frames.frame_time_ms = Some(silent_ms as f32);
            summary.displayed_fps = summary.displayed_fps.map(|_| 0.0);
        }
        Some(summary)
    }

    /// The swap chain of the process with the most frames in the window:
    /// the game rather than its launcher.
    fn busiest(&self, process_id: u32) -> Option<&ProcessFrames> {
        self.processes
            .iter()
            .filter(|((id, _), _)| *id == process_id)
            .max_by_key(|((_, chain), process)| (process.shown.len(), *chain))
            .map(|(_, process)| process)
    }

    /// The time of the newest present of any process, on PresentMon's clock.
    pub fn newest_ms(&self) -> f64 {
        self.newest_ms
    }

    /// The newest `count` frame times of a process presented by `until_ms`,
    /// oldest first, for the frame-time graph.
    pub fn latest(&self, process_id: u32, count: usize, until_ms: f64) -> Vec<f32> {
        let Some(process) = self.busiest(process_id) else {
            return Vec::new();
        };
        let mut times: Vec<f32> = process
            .shown
            .iter()
            .rev()
            .skip_while(|frame| frame.time_ms > until_ms)
            .filter_map(|frame| frame.game_ms)
            .take(count)
            .collect();
        times.reverse();
        times
    }

    /// The newest `count` generated frames of a process, oldest first, each
    /// as the time since the frame shown before it, for the frame-time
    /// graph's second line, up to `until_ms` as `latest`.
    pub fn latest_generated(&self, process_id: u32, count: usize, until_ms: f64) -> Vec<f32> {
        let Some(process) = self.busiest(process_id) else {
            return Vec::new();
        };
        let shown = &process.shown;
        let mut times: Vec<f32> = shown
            .iter()
            .rev()
            .zip(shown.iter().rev().skip(1))
            .skip_while(|(frame, _)| frame.time_ms > until_ms)
            .filter(|(frame, _)| frame.generated)
            .map(|(frame, before)| (frame.time_ms - before.time_ms) as f32)
            .take(count)
            .collect();
        times.reverse();
        times
    }
}

impl ProcessFrames {
    fn push(&mut self, mut present: Present) {
        present.generated |= self.untimed_by_reflex(&present);
        self.since_game_ms += present.between_presents_ms;
        let game_ms = (!present.generated).then_some(self.since_game_ms);
        if let Some(game_ms) = game_ms {
            self.game.push(game_ms);
            self.since_game_ms = 0.0;
        }
        self.shown.push_back(Shown {
            time_ms: present.time_ms,
            game_ms,
            generated: present.generated,
            display_change_ms: present.between_display_change_ms,
            display_latency_ms: present.display_latency_ms,
            click_latency_ms: present.click_latency_ms,
            pc_latency_ms: present.pc_latency_ms,
            gpu_busy_ms: present.gpu_busy_ms,
        });
        while self
            .shown
            .front()
            .is_some_and(|oldest| oldest.time_ms < present.time_ms - WINDOW_MS)
        {
            self.shown.pop_front();
        }
        self.application = present.application;
        self.runtime = present.runtime;
        self.present_mode = present.present_mode;
    }

    /// An estimate for NVIDIA DLSS frame generation, which PresentMon 2.6.1
    /// does not mark in FrameType: DLSS FG always runs with Reflex, whose
    /// markers come with each frame the game simulated, so a frame shown
    /// without them in a game that sends them was generated. Not checked
    /// against a recording (user ruling, 2026-12-14); a dropped frame has no
    /// PC latency either way, so it is left to the game. Reflex counts as
    /// on for `CURRENT_MS` after its last marker, so turning it off in the
    /// game's options does not mark every later frame as generated.
    fn untimed_by_reflex(&mut self, present: &Present) -> bool {
        if present.pc_latency_ms.is_some() {
            self.reflex_ms = Some(present.time_ms);
        }
        let reflex = self
            .reflex_ms
            .is_some_and(|marked| present.time_ms - marked <= CURRENT_MS);
        reflex && present.pc_latency_ms.is_none() && present.between_display_change_ms.is_some()
    }

    fn newest_ms(&self) -> Option<f64> {
        self.shown.back().map(|shown| shown.time_ms)
    }

    fn summary(&self, lows: Lows) -> ProcessSummary {
        let since = self.newest_ms().unwrap_or_default() - CURRENT_MS;
        let current: Vec<Shown> = self
            .shown
            .iter()
            .filter(|shown| shown.time_ms > since)
            .copied()
            .collect();
        let generated = current.iter().any(|shown| shown.generated);
        ProcessSummary {
            frames: self.game.summary(lows),
            displayed_fps: generated.then(|| displayed_fps(&current)).flatten(),
            display_latency_ms: mean(current.iter().map(|s| s.display_latency_ms)),
            click_latency_ms: mean(current.iter().map(|s| s.click_latency_ms)),
            pc_latency_ms: mean(current.iter().map(|s| s.pc_latency_ms)),
            gpu_busy_ms: mean(current.iter().map(|s| s.gpu_busy_ms)),
            dropped: self
                .shown
                .iter()
                .filter(|shown| shown.display_change_ms.is_none())
                .count(),
            application: self.application.clone(),
            runtime: self.runtime.clone(),
            present_mode: self.present_mode.clone(),
        }
    }
}

fn displayed_fps(current: &[Shown]) -> Option<f32> {
    let changes: Vec<f32> = current.iter().filter_map(|s| s.display_change_ms).collect();
    let sum_ms: f32 = changes.iter().sum();
    (sum_ms > 0.0).then(|| changes.len() as f32 * 1000.0 / sum_ms)
}

fn mean(values: impl Iterator<Item = Option<f32>>) -> Option<f32> {
    let (count, sum) = values
        .flatten()
        .fold((0u32, 0.0f32), |(count, sum), value| {
            (count + 1, sum + value)
        });
    (count > 0).then(|| sum / count as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn present(process_id: u32, time_ms: f64, between_ms: f32) -> Present {
        Present {
            application: "Game.exe".into(),
            process_id,
            swap_chain: 1,
            runtime: "DXGI".into(),
            present_mode: "Hardware: Independent Flip".into(),
            generated: false,
            time_ms,
            between_presents_ms: between_ms,
            between_display_change_ms: Some(between_ms),
            display_latency_ms: Some(30.0),
            gpu_busy_ms: Some(8.0),
            click_latency_ms: None,
            pc_latency_ms: None,
        }
    }

    /// `count` presents of process 1, `between_ms` apart, from `start_ms`.
    fn steady(capture: &mut Capture, start_ms: f64, count: usize, between_ms: f32) {
        for i in 0..count {
            let time = start_ms + i as f64 * f64::from(between_ms);
            capture.push(present(1, time, between_ms));
        }
    }

    #[test]
    fn each_process_has_its_own_frames() {
        let mut capture = Capture::default();
        steady(&mut capture, 0.0, 100, 10.0);
        for i in 0..50 {
            capture.push(present(2, f64::from(i) * 20.0, 20.0));
        }
        let fps = |id| capture.summary(id, Lows::Percentile).unwrap().frames.fps;
        assert_eq!((fps(1), fps(2)), (Some(100.0), Some(50.0)));
        assert_eq!(capture.summary(3, Lows::Percentile), None);
        assert_eq!(capture.latest(2, 2, f64::INFINITY), vec![20.0, 20.0]);
    }

    #[test]
    fn latencies_and_gpu_busy_are_means_of_the_last_second() {
        let mut capture = Capture::default();
        steady(&mut capture, 0.0, 300, 10.0);
        for i in 0..100 {
            let mut late = present(1, 3000.0 + f64::from(i) * 10.0, 10.0);
            late.display_latency_ms = Some(50.0);
            late.click_latency_ms = (i % 2 == 0).then_some(60.0);
            late.gpu_busy_ms = Some(if i % 2 == 0 { 4.0 } else { 6.0 });
            capture.push(late);
        }
        let summary = capture.summary(1, Lows::Percentile).unwrap();
        assert_eq!(summary.display_latency_ms, Some(50.0));
        assert_eq!(summary.click_latency_ms, Some(60.0));
        assert_eq!(summary.gpu_busy_ms, Some(5.0));
        assert_eq!(summary.pc_latency_ms, None);
        assert_eq!(summary.displayed_fps, None);
        assert_eq!(summary.present_mode, "Hardware: Independent Flip");
    }

    #[test]
    fn generated_frames_count_as_shown_but_not_as_game_frames() {
        let mut capture = Capture::default();
        for i in 0..200 {
            let mut frame = present(1, f64::from(i) * 8.0, 8.0);
            frame.generated = i % 2 == 1;
            capture.push(frame);
        }
        let summary = capture.summary(1, Lows::Percentile).unwrap();
        assert_eq!(summary.frames.fps, Some(62.5));
        assert_eq!(summary.frames.frame_time_ms, Some(16.0));
        assert_eq!(summary.displayed_fps, Some(125.0));
    }

    #[test]
    fn shown_frames_without_reflex_markers_in_a_reflex_game_count_as_generated() {
        let mut capture = Capture::default();
        for i in 0..200 {
            let mut frame = present(1, f64::from(i) * 8.0, 8.0);
            frame.pc_latency_ms = (i % 2 == 0).then_some(25.0);
            capture.push(frame);
        }
        let summary = capture.summary(1, Lows::Percentile).unwrap();
        assert_eq!(summary.frames.fps, Some(62.5));
        assert_eq!(summary.displayed_fps, Some(125.0));
        assert_eq!(summary.pc_latency_ms, Some(25.0));
    }

    #[test]
    fn generated_frame_times_are_the_gaps_before_each_generated_frame() {
        let mut capture = Capture::default();
        for (i, time) in [0.0, 10.0, 13.0, 20.0, 26.0, 30.0].into_iter().enumerate() {
            let mut frame = present(1, time, 5.0);
            frame.generated = i % 2 == 1;
            capture.push(frame);
        }
        assert_eq!(
            capture.latest_generated(1, 5, f64::INFINITY),
            vec![10.0, 7.0, 4.0]
        );
        assert_eq!(
            capture.latest_generated(1, 2, f64::INFINITY),
            vec![7.0, 4.0]
        );
        assert_eq!(
            capture.latest_generated(2, 2, f64::INFINITY),
            Vec::<f32>::new()
        );
    }

    #[test]
    fn the_graph_takes_frames_up_to_its_playhead() {
        let mut capture = Capture::default();
        for (i, time) in [0.0, 10.0, 13.0, 20.0, 26.0, 30.0].into_iter().enumerate() {
            let mut frame = present(1, time, 5.0);
            frame.generated = i % 2 == 1;
            capture.push(frame);
        }
        assert_eq!(capture.newest_ms(), 30.0);
        // Game frames last until the next game frame: 5, 5 + 5, 5 + 5.
        assert_eq!(capture.latest(1, 5, 20.0), vec![5.0, 10.0]);
        assert_eq!(capture.latest(1, 5, 30.0), vec![5.0, 10.0, 10.0]);
        assert_eq!(capture.latest_generated(1, 5, 20.0), vec![10.0, 7.0]);
        assert_eq!(capture.latest(1, 5, -1.0), Vec::<f32>::new());
    }

    #[test]
    fn without_reflex_markers_or_when_dropped_no_frame_is_generated() {
        let mut capture = Capture::default();
        steady(&mut capture, 0.0, 100, 10.0);
        assert_eq!(
            capture.summary(1, Lows::Percentile).unwrap().displayed_fps,
            None
        );
        for i in 0..100 {
            let mut frame = present(2, f64::from(i) * 10.0, 10.0);
            frame.pc_latency_ms = (i % 2 == 0).then_some(25.0);
            frame.between_display_change_ms = frame.pc_latency_ms.map(|_| 10.0);
            capture.push(frame);
        }
        let summary = capture.summary(2, Lows::Percentile).unwrap();
        assert_eq!(
            (summary.frames.fps, summary.displayed_fps),
            (Some(100.0), None)
        );
    }

    #[test]
    fn dropped_frames_are_counted_over_the_window() {
        let mut capture = Capture::default();
        for i in 0..4000 {
            let mut frame = present(1, f64::from(i) * 10.0, 10.0);
            if i % 100 == 0 {
                frame.between_display_change_ms = None;
            }
            capture.push(frame);
        }
        // The last 30 s hold presents 999 to 3999; 1000 to 3900 were dropped.
        assert_eq!(capture.summary(1, Lows::Percentile).unwrap().dropped, 30);
    }

    #[test]
    fn reflex_turned_off_mid_game_stops_marking_frames_as_generated() {
        let mut capture = Capture::default();
        for i in 0..200 {
            let mut frame = present(1, f64::from(i) * 8.0, 8.0);
            frame.pc_latency_ms = (i % 2 == 0).then_some(25.0);
            capture.push(frame);
        }
        steady(&mut capture, 1600.0, 400, 8.0);
        let summary = capture.summary(1, Lows::Percentile).unwrap();
        assert_eq!(summary.frames.fps, Some(125.0));
        assert_eq!(summary.displayed_fps, None);
    }

    #[test]
    fn the_busiest_swap_chain_of_a_process_is_the_one_shown() {
        let mut capture = Capture::default();
        steady(&mut capture, 0.0, 100, 10.0);
        for i in 0..30 {
            let mut launcher = present(1, f64::from(i) * 33.0, 33.0);
            launcher.swap_chain = 2;
            capture.push(launcher);
        }
        let summary = capture.summary(1, Lows::Percentile).unwrap();
        assert_eq!(summary.frames.fps, Some(100.0));
        assert_eq!(capture.latest(1, 2, f64::INFINITY), vec![10.0, 10.0]);
    }

    #[test]
    fn a_game_that_stops_presenting_while_others_go_on_shows_0_fps() {
        let mut capture = Capture::default();
        steady(&mut capture, 0.0, 100, 10.0);
        for i in 0..100 {
            capture.push(present(2, 1000.0 + f64::from(i) * 10.0, 10.0));
        }
        let summary = capture.summary(1, Lows::Percentile).unwrap();
        assert_eq!(summary.frames.fps, Some(0.0));
        assert_eq!(summary.frames.frame_time_ms, Some(1000.0));
        assert_eq!(summary.frames.low_1_fps, Some(100.0));
        // Under a second of silence is a slow frame, not a hang.
        capture.push(present(1, 2500.0, 1510.0));
        assert!(capture.summary(1, Lows::Percentile).unwrap().frames.fps > Some(0.0));
    }

    #[test]
    fn a_process_silent_for_the_window_is_forgotten() {
        let mut capture = Capture::default();
        capture.push(present(2, 0.0, 10.0));
        steady(&mut capture, 0.0, 3000, 10.0);
        assert!(capture.summary(2, Lows::Percentile).is_some());
        capture.push(present(1, 30_000.5, 10.0));
        assert_eq!(capture.summary(2, Lows::Percentile), None);
    }
}
