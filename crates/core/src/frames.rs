//! FPS, frame time and the 1% and 0.1% lows from a sliding window of frame
//! times. The window is measured by the frame times themselves, so no clock
//! is needed and the same frames always give the same numbers.

use std::collections::VecDeque;

/// Lows cover the last 30 s (user ruling, 2026-12-13): the 0.1% low needs
/// 1000 frames to stand for a whole frame, which 30 s holds from 34 fps up.
/// Below that it is the slowest frame of the window.
pub const WINDOW_MS: f64 = 30_000.0;

/// FPS and frame time follow the last second, so they show the game as it
/// is now while the lows keep the longer view.
pub const CURRENT_MS: f64 = 1_000.0;

/// Percentiles in thousandths, so ranks are exact integer math.
const LOW_1_PER_MILLE: usize = 990;
const LOW_01_PER_MILLE: usize = 999;

/// How the 1% and 0.1% lows are taken from the slowest frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lows {
    /// The frame at the 99th or 99.9th percentile of frame times.
    Percentile,
    /// The mean frame time of the slowest 1% or 0.1% of frames, as
    /// Afterburner offers it.
    AverageOfWorst,
}

#[derive(Clone, Debug, Default)]
pub struct FrameWindow {
    /// Oldest first.
    times_ms: VecDeque<f32>,
    total_ms: f64,
}

/// `None` while the window holds no frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameSummary {
    pub fps: Option<f32>,
    pub frame_time_ms: Option<f32>,
    pub low_1_fps: Option<f32>,
    pub low_01_fps: Option<f32>,
}

impl FrameWindow {
    /// Adds the newest frame and drops the oldest ones the window no longer
    /// needs to cover `WINDOW_MS`.
    pub fn push(&mut self, frame_time_ms: f32) {
        self.times_ms.push_back(frame_time_ms);
        self.total_ms += f64::from(frame_time_ms);
        while let Some(&oldest) = self.times_ms.front() {
            if self.total_ms - f64::from(oldest) < WINDOW_MS {
                break;
            }
            self.times_ms.pop_front();
            self.total_ms -= f64::from(oldest);
        }
    }

    pub fn summary(&self, lows: Lows) -> FrameSummary {
        if self.times_ms.is_empty() {
            return FrameSummary::default();
        }
        let (count, sum_ms) = self.current();
        let mut sorted: Vec<f32> = self.times_ms.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        FrameSummary {
            fps: Some((count as f64 * 1000.0 / sum_ms) as f32),
            frame_time_ms: Some((sum_ms / count as f64) as f32),
            low_1_fps: Some(1000.0 / low_ms(&sorted, LOW_1_PER_MILLE, lows)),
            low_01_fps: Some(1000.0 / low_ms(&sorted, LOW_01_PER_MILLE, lows)),
        }
    }

    /// The newest `count` frame times, oldest first, for the graph.
    pub fn latest(&self, count: usize) -> Vec<f32> {
        let skip = self.times_ms.len().saturating_sub(count);
        self.times_ms.iter().skip(skip).copied().collect()
    }

    /// Frames and their summed time over the last `CURRENT_MS`, newest
    /// first, or the whole window when it is shorter.
    fn current(&self) -> (usize, f64) {
        let mut count = 0;
        let mut sum_ms = 0.0;
        for &time in self.times_ms.iter().rev() {
            count += 1;
            sum_ms += f64::from(time);
            if sum_ms >= CURRENT_MS {
                break;
            }
        }
        (count, sum_ms)
    }
}

fn low_ms(sorted: &[f32], per_mille: usize, lows: Lows) -> f32 {
    match lows {
        Lows::Percentile => percentile(sorted, per_mille),
        Lows::AverageOfWorst => average_of_worst(sorted, per_mille),
    }
}

/// Mean time of the frames past the percentile, at least the slowest one.
fn average_of_worst(sorted: &[f32], per_mille: usize) -> f32 {
    let count = (sorted.len() * (1000 - per_mille)).div_ceil(1000).max(1);
    let worst = &sorted[sorted.len() - count..];
    let sum_ms: f64 = worst.iter().map(|time| f64::from(*time)).sum();
    (sum_ms / count as f64) as f32
}

/// Nearest-rank percentile of frames sorted from fastest to slowest.
fn percentile(sorted: &[f32], per_mille: usize) -> f32 {
    let rank = (sorted.len() * per_mille).div_ceil(1000);
    sorted[rank.max(1) - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(frames: &[(usize, f32)]) -> FrameWindow {
        let mut window = FrameWindow::default();
        for &(count, time) in frames {
            (0..count).for_each(|_| window.push(time));
        }
        window
    }

    #[test]
    fn empty_window_has_no_values() {
        assert_eq!(
            FrameWindow::default().summary(Lows::Percentile),
            FrameSummary::default()
        );
    }

    #[test]
    fn steady_frames_give_the_same_fps_everywhere() {
        let summary = window(&[(200, 20.0)]).summary(Lows::Percentile);
        assert_eq!(summary.fps, Some(50.0));
        assert_eq!(summary.frame_time_ms, Some(20.0));
        assert_eq!(summary.low_1_fps, Some(50.0));
        assert_eq!(summary.low_01_fps, Some(50.0));
    }

    #[test]
    fn percentile_lows_are_not_the_mean_of_the_slowest() {
        // 1000 frames: the 10 slowest are 9 of 20 ms and one of 50 ms. The
        // 99th percentile is still a 10 ms frame; a mean would give 23 ms.
        let summary = window(&[(990, 10.0), (9, 20.0), (1, 50.0)]).summary(Lows::Percentile);
        assert_eq!(summary.low_1_fps, Some(100.0));
        assert_eq!(summary.low_01_fps, Some(50.0));
    }

    #[test]
    fn average_lows_are_the_mean_time_of_the_slowest_frames() {
        // The 10 slowest of 1000 frames average 23 ms; the slowest is 50 ms.
        let summary = window(&[(990, 10.0), (9, 20.0), (1, 50.0)]).summary(Lows::AverageOfWorst);
        assert_eq!(summary.low_1_fps, Some(1000.0 / 23.0));
        assert_eq!(summary.low_01_fps, Some(20.0));
        let few = window(&[(2, 10.0), (1, 40.0)]).summary(Lows::AverageOfWorst);
        assert_eq!(few.low_01_fps, Some(25.0));
    }

    #[test]
    fn with_few_frames_the_lows_are_the_slowest_frame() {
        let summary = window(&[(2, 10.0), (1, 40.0)]).summary(Lows::Percentile);
        assert_eq!(summary.low_1_fps, Some(25.0));
        assert_eq!(summary.low_01_fps, Some(25.0));
    }

    #[test]
    fn frames_older_than_the_window_leave_the_lows() {
        // One second of 100 ms frames, then a full window of 10 ms frames.
        let summary = window(&[(10, 100.0), (3000, 10.0)]).summary(Lows::Percentile);
        assert_eq!(summary.low_01_fps, Some(100.0));
    }

    #[test]
    fn fps_and_frame_time_follow_the_last_second() {
        let summary = window(&[(1500, 20.0), (100, 10.0)]).summary(Lows::Percentile);
        assert_eq!(summary.fps, Some(100.0));
        assert_eq!(summary.frame_time_ms, Some(10.0));
        assert_eq!(summary.low_1_fps, Some(50.0));
    }

    #[test]
    fn latest_returns_the_newest_frames_oldest_first() {
        let window = window(&[(1, 1.0), (1, 2.0), (1, 3.0)]);
        assert_eq!(window.latest(2), vec![2.0, 3.0]);
        assert_eq!(window.latest(5), vec![1.0, 2.0, 3.0]);
    }
}
