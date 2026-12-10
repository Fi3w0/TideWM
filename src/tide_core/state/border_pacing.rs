//! Frame pacing for animated window borders (`border.animation_fps`).
//!
//! The gradient and the pulse are a function of wall-clock time, so a border
//! needs no frame chain of its own. When it is the only thing animating on an
//! output, that output draws one frame per border step instead of one per
//! retrace: the frame after a step is requested when the next step is due.
//! The border samples its clock quantized to `1 / fps`, so a frame drawn early
//! for other damage shows the same phase as one drawn at the step, and
//! consecutive frames move by whole steps. `animation_fps = 0` follows the
//! output refresh rate and never paces. Anything else that animates keeps the
//! output's full-rate chain; see `output_has_active_animation`.
//!
//! Frames that other damage draws already show the current step, so a border
//! wake that lands next to them would only add a frame. An output that drew a
//! frame before its border step was due (a client commit, say) is `ridden`:
//! its next wake waits for most of the step, and a frame drawn in the
//! meantime advances the border and moves the step on. Without such a frame
//! the late wake draws the step itself. Once the other source stops, the
//! output wakes at each step again.

use std::{
    cell::Cell,
    collections::HashMap,
    time::{Duration, Instant},
};

use smithay::{output::Output, reexports::wayland_server::protocol::wl_surface::WlSurface};

use super::Tide;

const NANOS: u128 = 1_000_000_000;

/// The border clock a frame at `elapsed` shows with `fps` steps per second.
pub(crate) fn quantize_border_time(elapsed: Duration, fps: u32) -> Duration {
    if fps == 0 {
        return elapsed;
    }
    let step = elapsed.as_nanos() * u128::from(fps) / NANOS;
    Duration::from_nanos((step * NANOS).div_ceil(u128::from(fps)) as u64)
}

/// Border clock of the first step after the one `elapsed` falls in.
pub(crate) fn next_border_step(elapsed: Duration, fps: u32) -> Duration {
    let fps = u128::from(fps.max(1));
    let step = elapsed.as_nanos() * fps / NANOS + 1;
    Duration::from_nanos((step * NANOS).div_ceil(fps) as u64)
}

/// How many border steps a frame that other damage drew keeps its output
/// riding, so a source slower than the border still counts.
const RIDE_STEPS: u32 = 2;

/// The border step an output waits for after its last frame.
#[derive(Clone, Copy)]
struct StepDeadline {
    /// When the step after the last frame starts.
    due: Instant,
    /// Length of one step.
    step: Duration,
    /// Last frame drawn before the border wake, that is for another reason
    /// than the border.
    ridden: Option<Instant>,
}

impl StepDeadline {
    fn is_ridden(&self, now: Instant) -> bool {
        self.ridden
            .is_some_and(|at| now.saturating_duration_since(at) < self.step * RIDE_STEPS)
    }

    /// When the border wakes the output: at the step, or when the step is
    /// nearly over while other frames keep the output drawing.
    fn wake_at(&self, now: Instant) -> Instant {
        if self.is_ridden(now) {
            self.due + self.step - self.step / 16
        } else {
            self.due
        }
    }
}

/// When a paced border wants the maintenance timer, as seen at one wake.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BorderWake {
    /// Time until the step the output waits for; `ZERO` when it is due.
    pub delay: Duration,
    /// Time until the border step after now. Once a due step is asked for,
    /// the frame that draws it waits for exactly this step, so the timer
    /// sleeps until then instead of polling every retrace.
    pub next_step: Duration,
}

/// What the render paths remember about border steps.
#[derive(Default)]
pub(crate) struct BorderPacing {
    /// Earliest border clock sampled since the last frame ended. A border
    /// element is built from `&Tide`, hence the `Cell`.
    sample: Cell<Option<Duration>>,
    /// Per output, when the border step after its last frame is due.
    /// The entry also records frames other damage drew.
    deadlines: HashMap<String, StepDeadline>,
}

impl Tide {
    /// The clock `border` samples now, in seconds. A border that does not
    /// animate has no steps and reads the plain clock.
    pub(crate) fn border_time_secs(&self, border: &crate::config::BorderConfig) -> f32 {
        let fps = if border.animate {
            border.animation_fps
        } else {
            0
        };
        let elapsed = self.start_time.elapsed();
        if fps > 0 {
            let sample = &self.render.motion.border_pacing.sample;
            sample.set(Some(sample.get().map_or(elapsed, |s| s.min(elapsed))));
        }
        quantize_border_time(elapsed, fps).as_secs_f32()
    }

    /// `border.animation_fps` of a surface whose border animates now.
    fn animated_border_fps(&self, surface: &WlSurface) -> Option<u32> {
        self.surface_has_animated_border(surface)
            .then(|| self.border_config_for_surface(surface).animation_fps)
    }

    /// Records when the border step after the frame just drawn for `output`
    /// is due. Run after every frame, before asking whether the output keeps
    /// animating.
    pub(crate) fn note_border_frame(
        &mut self,
        output: &Output,
        placements: &[crate::placement::PlacedWindow],
    ) {
        let sample = self.render.motion.border_pacing.sample.take();
        let sample = sample.unwrap_or_else(|| self.start_time.elapsed());
        let next = placements
            .iter()
            .filter_map(|placed| placed.surface())
            .filter_map(|surface| self.animated_border_fps(surface))
            .filter(|fps| *fps > 0)
            .map(|fps| (next_border_step(sample, fps), fps))
            .min();
        let now = Instant::now();
        let deadlines = &mut self.render.motion.border_pacing.deadlines;
        let previous = deadlines.get(&output.name()).copied();
        match next {
            Some((next, fps)) => {
                // A frame before the wake is another source's: the border
                // rides along instead of adding its own.
                let ridden = previous.and_then(|previous| {
                    if now < previous.wake_at(now) {
                        Some(now)
                    } else {
                        previous.ridden
                    }
                });
                deadlines.insert(
                    output.name(),
                    StepDeadline {
                        due: self.start_time + next,
                        step: Duration::from_nanos((NANOS / u128::from(fps)) as u64),
                        ridden,
                    },
                );
            }
            None => {
                deadlines.remove(&output.name());
            }
        }
    }

    /// The border step `output` last scheduled has arrived.
    pub(crate) fn border_step_passed(&self, output: &Output) -> bool {
        self.render
            .motion
            .border_pacing
            .deadlines
            .get(&output.name())
            .is_some_and(|deadline| {
                let now = Instant::now();
                now >= deadline.wake_at(now)
            })
    }

    /// Whether this animated border needs another frame on `output` now:
    /// always when it follows the refresh rate, otherwise once its next step
    /// is due (only counted when `paced` is set). A border drawn on no frame
    /// yet is due.
    pub(super) fn border_frame_due(
        &self,
        surface: &WlSurface,
        output_name: &str,
        paced: bool,
    ) -> bool {
        match self.animated_border_fps(surface) {
            None => false,
            Some(0) => true,
            Some(_) if !paced => false,
            Some(_) => self
                .render
                .motion
                .border_pacing
                .deadlines
                .get(output_name)
                .is_none_or(|deadline| {
                    let now = Instant::now();
                    now >= deadline.wake_at(now)
                }),
        }
    }

    /// When `output`'s border wants the next wake, when its scene holds a
    /// border paced below the refresh rate.
    pub(crate) fn border_step_delay(
        &self,
        output: &Output,
        placements: &[crate::placement::PlacedWindow],
    ) -> Option<BorderWake> {
        let elapsed = self.start_time.elapsed();
        let next_step = placements
            .iter()
            .filter_map(|placed| placed.surface())
            .filter_map(|surface| self.animated_border_fps(surface))
            .filter(|fps| *fps > 0)
            .map(|fps| next_border_step(elapsed, fps))
            .min()?;
        let now = Instant::now();
        let delay = self
            .render
            .motion
            .border_pacing
            .deadlines
            .get(&output.name())
            .map_or(Duration::ZERO, |deadline| {
                deadline.wake_at(now).saturating_duration_since(now)
            });
        Some(BorderWake {
            delay,
            next_step: next_step.saturating_sub(elapsed),
        })
    }

    /// Whether `output`'s scene animates, a due paced border step included.
    pub(crate) fn output_has_active_animation(
        &self,
        output: &Output,
        placements: &[crate::placement::PlacedWindow],
    ) -> bool {
        self.output_animates(output, placements, true)
    }

    /// Whether `output`'s scene animates apart from paced border steps, so
    /// its own frame chain runs at the refresh rate. A due step alone is the
    /// maintenance timer's to pace (`border_step_delay`).
    pub(crate) fn output_animates_besides_paced_borders(
        &self,
        output: &Output,
        placements: &[crate::placement::PlacedWindow],
    ) -> bool {
        self.output_animates(output, placements, false)
    }

    /// End of a frame on `output`: notes its border step, then reports
    /// whether the output needs another frame without waiting for damage.
    pub(crate) fn output_rearms_frame(
        &mut self,
        output: &Output,
        placements: &[crate::placement::PlacedWindow],
    ) -> bool {
        self.note_border_frame(output, placements);
        self.output_has_active_animation(output, placements) || self.output_shader_animated(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn quantized_time_is_a_whole_step_at_or_before_the_sample() {
        // 60 fps: steps of 16.667 ms.
        assert_eq!(quantize_border_time(ms(0), 60), ms(0));
        let at_40 = quantize_border_time(ms(40), 60);
        // Two whole steps, 33.333 ms.
        assert!(at_40 > ms(33) && at_40 <= ms(34), "{at_40:?}");
        // Idempotent: a quantized clock is its own step.
        assert_eq!(quantize_border_time(at_40, 60), at_40);
        // Refresh-rate mode leaves the clock alone.
        assert_eq!(quantize_border_time(ms(40), 0), ms(40));
    }

    #[test]
    fn frames_inside_one_step_show_the_same_phase() {
        let a = quantize_border_time(ms(1_000), 60);
        let b = quantize_border_time(ms(1_005), 60);
        let c = quantize_border_time(ms(1_016), 60);
        assert_eq!(a, b);
        assert_eq!(b, c);
        assert!(quantize_border_time(ms(1_017), 60) > c);
    }

    #[test]
    fn consecutive_steps_are_evenly_spaced() {
        let mut previous = Duration::ZERO;
        let mut elapsed = Duration::ZERO;
        for _ in 0..600 {
            elapsed = next_border_step(elapsed, 60);
            let clock = quantize_border_time(elapsed, 60);
            assert_eq!(clock, elapsed, "a step boundary is its own clock");
            let delta = clock - previous;
            assert!(
                (delta.as_secs_f64() - 1.0 / 60.0).abs() < 1e-8,
                "uneven step {delta:?}"
            );
            previous = clock;
        }
    }

    #[test]
    fn the_next_step_is_always_after_the_sample() {
        for fps in [1, 24, 60, 144, 1000] {
            for micros in [0, 1, 999, 16_666, 16_667, 123_456_789] {
                let sample = Duration::from_micros(micros);
                let next = next_border_step(sample, fps);
                assert!(next > sample, "{fps} fps at {sample:?}");
                assert!(
                    next - sample <= Duration::from_secs_f64(1.0 / f64::from(fps)) + ms(1),
                    "{fps} fps at {sample:?}"
                );
                assert!(quantize_border_time(next, fps) > quantize_border_time(sample, fps));
            }
        }
    }
}
