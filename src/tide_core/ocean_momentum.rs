//! Release velocity for canvas pans, from recent motion samples.
//!
//! A pan that ends when the fingers lift keeps gliding at the speed it had.
//! The speed comes from the last few tens of milliseconds of motion, not
//! from the final delta alone, which on a touchpad is often a tiny
//! deceleration step or a stray bounce.

use std::collections::VecDeque;

/// Only motion this recent counts toward the release velocity.
const WINDOW_MS: u64 = 80;
/// A release this long after the last sample was a pause, not a flick.
const MAX_IDLE_MS: u64 = 60;
/// Samples kept; far more than a window holds at any real event rate.
const MAX_SAMPLES: usize = 64;
/// One event's worth of time, for a flick that is a single sample.
const SINGLE_SAMPLE_MS: f64 = 16.0;
/// Hard cap on release speed, world pixels per second.
const MAX_SPEED: f64 = 12_000.0;

#[derive(Debug, Clone, Copy)]
struct Sample {
    at_ms: u64,
    dx: f64,
    dy: f64,
}

/// Recent pan motion in world pixels, stamped with event times in ms.
#[derive(Debug, Default, Clone)]
pub struct PanTracker {
    samples: VecDeque<Sample>,
}

impl PanTracker {
    /// Records `(dx, dy)` world pixels of camera motion at `at_ms`.
    pub fn push(&mut self, at_ms: u64, dx: f64, dy: f64) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        if self.samples.len() >= MAX_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(Sample { at_ms, dx, dy });
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Time of the newest sample.
    pub fn last_ms(&self) -> Option<u64> {
        self.samples.back().map(|sample| sample.at_ms)
    }

    /// World pixels per second at `now_ms`, or `None` when the pan had
    /// stopped (no motion in the window, or the last sample is stale).
    pub fn velocity(&self, now_ms: u64) -> Option<(f64, f64)> {
        let last = self.samples.back()?.at_ms;
        if now_ms.saturating_sub(last) > MAX_IDLE_MS {
            return None;
        }
        let from = last.saturating_sub(WINDOW_MS);
        let recent: Vec<&Sample> = self.samples.iter().filter(|s| s.at_ms >= from).collect();
        let first = recent.first()?;
        let span_ms = (last - first.at_ms) as f64;
        // The first sample only marks when counting starts: its delta
        // happened before the window's clock began.
        let (sum_x, sum_y, span_ms) = if recent.len() > 1 && span_ms > 0.0 {
            let tail = &recent[1..];
            (
                tail.iter().map(|s| s.dx).sum::<f64>(),
                tail.iter().map(|s| s.dy).sum::<f64>(),
                span_ms,
            )
        } else {
            (first.dx, first.dy, SINGLE_SAMPLE_MS)
        };
        let seconds = span_ms / 1000.0;
        let (vx, vy) = (sum_x / seconds, sum_y / seconds);
        let speed = vx.hypot(vy);
        if !speed.is_finite() || speed == 0.0 {
            return None;
        }
        let scale = (MAX_SPEED / speed).min(1.0);
        Some((vx * scale, vy * scale))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steady(tracker: &mut PanTracker, from_ms: u64, to_ms: u64, step_ms: u64, per_step: f64) {
        let mut t = from_ms;
        while t <= to_ms {
            tracker.push(t, per_step, 0.0);
            t += step_ms;
        }
    }

    #[test]
    fn velocity_is_the_recent_average_not_the_last_delta() {
        let mut tracker = PanTracker::default();
        // 10 px every 8 ms is 1250 px/s, then a tiny final bounce.
        steady(&mut tracker, 0, 96, 8, 10.0);
        tracker.push(104, 0.5, 0.0);
        let (vx, vy) = tracker.velocity(104).unwrap();
        assert!(vy == 0.0);
        assert!(vx > 1000.0 && vx < 1300.0, "{vx}");
    }

    #[test]
    fn a_pause_before_release_is_not_a_flick() {
        let mut tracker = PanTracker::default();
        steady(&mut tracker, 0, 100, 8, 10.0);
        assert!(tracker.velocity(100 + 200).is_none());
        assert!(PanTracker::default().velocity(0).is_none());
    }

    #[test]
    fn old_motion_does_not_count() {
        let mut tracker = PanTracker::default();
        steady(&mut tracker, 0, 200, 8, 40.0);
        steady(&mut tracker, 208, 280, 8, 2.0);
        let (vx, _) = tracker.velocity(280).unwrap();
        assert!(vx < 400.0, "the fast start is outside the window: {vx}");
    }

    #[test]
    fn a_single_sample_flick_uses_one_event_interval() {
        let mut tracker = PanTracker::default();
        tracker.push(1000, 16.0, 0.0);
        let (vx, _) = tracker.velocity(1000).unwrap();
        assert!((vx - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn speed_is_capped_and_bad_samples_ignored() {
        let mut tracker = PanTracker::default();
        tracker.push(0, f64::NAN, 0.0);
        assert!(tracker.is_empty());
        tracker.push(0, 1.0e6, 0.0);
        let (vx, vy) = tracker.velocity(0).unwrap();
        assert!((vx.hypot(vy) - MAX_SPEED).abs() < 1e-6);
    }
}
