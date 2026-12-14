//! The frame-time graph's playhead. PresentMon hands frames over in
//! batches: its output thread sleeps 100 ms between them
//! (`PresentMon/OutputThread.cpp`), and ETW delivers events only as its
//! buffers fill. Drawn as they come, the graph jumps a batch at a time,
//! about 24 frames at once at 240 FPS. Instead the graph plays the frames
//! back at the pace they were presented, a little behind the newest, like a
//! video player's buffer. Time is PresentMon's clock; the wall time that
//! passed comes in as a parameter.

/// The graph trails the newest frame by at least one PresentMon batch.
const MIN_LAG_MS: f64 = 100.0;
/// A gap longer than this, such as a game that stopped presenting, is not
/// waited for: the playhead jumps instead.
const MAX_LAG_MS: f64 = 1000.0;
/// The lag is a batch and a half, so a batch that comes a little late
/// does not leave the graph standing.
const LAG_PER_BATCH: f64 = 1.5;
/// How much of the distance to its target the playhead closes per second,
/// so a changed lag is followed without a visible change of speed.
const CORRECTION_PER_S: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playback {
    /// `None` until the first frame is known.
    playhead_ms: Option<f64>,
    newest_ms: f64,
    lag_ms: f64,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            playhead_ms: None,
            newest_ms: 0.0,
            lag_ms: MIN_LAG_MS,
        }
    }
}

impl Playback {
    /// Moves the playhead on by `elapsed_ms` of wall time, given the newest
    /// present now known, and returns it: the graph shows the frames
    /// presented by then.
    pub fn advance(&mut self, elapsed_ms: f64, newest_ms: f64) -> f64 {
        if newest_ms > self.newest_ms && self.playhead_ms.is_some() {
            let batch = newest_ms - self.newest_ms;
            self.lag_ms = (self.lag_ms * 0.9)
                .max(batch * LAG_PER_BATCH)
                .clamp(MIN_LAG_MS, MAX_LAG_MS);
        }
        self.newest_ms = self.newest_ms.max(newest_ms);
        let target = self.newest_ms - self.lag_ms;
        let playhead = match self.playhead_ms {
            Some(playhead) if target - playhead <= MAX_LAG_MS => {
                let correction = (elapsed_ms / 1000.0 * CORRECTION_PER_S).min(1.0);
                playhead + elapsed_ms + (target - playhead) * correction
            }
            _ => target,
        };
        let playhead = playhead.min(self.newest_ms);
        self.playhead_ms = Some(playhead);
        playhead
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 240 FPS handed over in 100 ms batches, read every 16 ms: returns
    /// the playhead after each read.
    fn play(reads: usize) -> Vec<f64> {
        let mut playback = Playback::default();
        let mut now_ms = 0.0f64;
        (0..reads)
            .map(|_| {
                now_ms += 16.0;
                // The newest frame a batch brought: every 100 ms of frames.
                let newest = (now_ms / 100.0).floor() * 100.0;
                playback.advance(16.0, newest)
            })
            .collect()
    }

    #[test]
    fn batches_are_played_back_at_their_own_pace() {
        let playheads = play(200);
        // After the first second the graph moves on every read by about the
        // time that passed, instead of standing and then jumping a batch.
        for step in playheads[62..].windows(2) {
            let moved = step[1] - step[0];
            assert!((moved - 16.0).abs() < 4.0, "moved {moved} ms");
        }
    }

    #[test]
    fn the_playhead_never_passes_the_newest_frame() {
        let mut playback = Playback::default();
        playback.advance(16.0, 1000.0);
        // The game stops presenting: the graph waits at its last frame.
        let stopped: Vec<f64> = (0..100).map(|_| playback.advance(16.0, 1000.0)).collect();
        assert_eq!(stopped.last(), Some(&1000.0));
        assert!(stopped.iter().all(|&playhead| playhead <= 1000.0));
    }

    #[test]
    fn a_long_gap_is_jumped_not_waited_for() {
        let mut playback = Playback::default();
        playback.advance(16.0, 1000.0);
        let after = playback.advance(16.0, 10_000.0);
        assert!(after >= 10_000.0 - MAX_LAG_MS, "playhead at {after}");
    }
}
