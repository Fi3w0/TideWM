//! Time stepping for the full floating-physics tier.
//!
//! Every render path advances the bodies right before it samples them, and
//! outputs with different refresh rates call in at unrelated instants. The
//! stepper therefore advances the bodies exactly to the call time, so the
//! offset a frame draws is the offset of that frame's own instant. A fixed
//! step with a carried remainder instead leaves each frame up to one step
//! behind by a varying amount, and a frame shorter than the step sometimes
//! gets no update at all, which draws as a repeated frame.

use std::time::{Duration, Instant};

/// Largest single integration step, seconds. Bounds the semi-implicit Euler
/// error and keeps collision tests from tunnelling at spring speeds.
pub const MAX_STEP: f64 = 1.0 / 120.0;

/// Most simulated time one call advances, seconds. A longer gap (a hung
/// nested host, a VT switch) is dropped rather than replayed as a burst.
pub const MAX_ADVANCE: f64 = MAX_STEP * 8.0;

/// Calls closer together than this skip the update: a second output's frame
/// that lands within the same moment has nothing new to integrate.
pub const MIN_ADVANCE: Duration = Duration::from_micros(250);

/// Splits `elapsed` seconds into `(count, dt)` equal substeps, none longer
/// than `MAX_STEP`. The substeps sum to `elapsed` (capped at `MAX_ADVANCE`),
/// so no time is lost between calls.
pub fn plan_substeps(elapsed: f64) -> (u32, f64) {
    if !elapsed.is_finite() || elapsed <= 0.0 {
        return (0, 0.0);
    }
    let advance = elapsed.min(MAX_ADVANCE);
    let count = (advance / MAX_STEP).ceil().max(1.0) as u32;
    (count, advance / count as f64)
}

/// Seconds to advance at `now` given the previous tick, or `None` when the
/// call is too soon to matter. The caller records `now` only for `Some`.
pub fn advance_for(last_tick: Instant, now: Instant) -> Option<f64> {
    let gap = now.saturating_duration_since(last_tick);
    (gap >= MIN_ADVANCE).then_some(gap.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substeps_sum_to_the_elapsed_time() {
        for elapsed in [0.0005, 1.0 / 180.0, 1.0 / 144.0, 1.0 / 120.0, 0.02, 0.06] {
            let (count, dt) = plan_substeps(elapsed);
            assert!(count >= 1 && dt <= MAX_STEP + 1e-12, "{elapsed}");
            assert!((count as f64 * dt - elapsed).abs() < 1e-12, "{elapsed}");
        }
    }

    #[test]
    fn a_long_stall_is_capped_not_replayed() {
        let (count, dt) = plan_substeps(30.0);
        assert!((count as f64 * dt - MAX_ADVANCE).abs() < 1e-12);
        assert!(count <= 8);
    }

    #[test]
    fn non_positive_or_non_finite_time_plans_nothing() {
        assert_eq!(plan_substeps(0.0), (0, 0.0));
        assert_eq!(plan_substeps(-1.0), (0, 0.0));
        assert_eq!(plan_substeps(f64::NAN), (0, 0.0));
    }

    #[test]
    fn same_instant_calls_are_skipped() {
        let t = Instant::now();
        assert_eq!(advance_for(t, t), None);
        assert_eq!(advance_for(t, t + Duration::from_micros(100)), None);
        let gap = advance_for(t, t + Duration::from_millis(7)).unwrap();
        assert!((gap - 0.007).abs() < 1e-9);
    }
}
