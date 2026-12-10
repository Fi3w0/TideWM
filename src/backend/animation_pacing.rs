//! Per-output animation pacing. An output that shows an animation re-arms
//! its own frame after every render and is paced by its own VBlank, or by
//! its estimated-VBlank timer after an empty frame. The maintenance timer
//! therefore only wakes for work no output paces: animation state that no
//! live output shows and scheduled caustics frames.

use std::time::Duration;

use smithay::output::Output;

use crate::{tide_core::state::BorderWake, Tide};

/// Maintenance cadence with nothing to pace. Clocks that become due without
/// an event (urgent repeats, Depth, cleanup) already tolerate this delay
/// whenever the desktop is still.
pub(crate) const IDLE_MAINTENANCE: Duration = Duration::from_secs(1);

/// What the maintenance timer knows about one powered output.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OutputPacing {
    /// One retrace of the output's live mode.
    pub period: Duration,
    /// Something in this output's scene animates, so the output's own
    /// frame chain carries it. A paced border step is not counted here:
    /// `border` paces it.
    pub animating: bool,
    /// Time until this output's next scheduled caustics frame.
    pub caustics: Option<Duration>,
    /// The next step of a border paced by `border.animation_fps` in this
    /// output's scene. The output re-arms itself only at the refresh rate,
    /// so this paces a border-only output.
    pub border: Option<BorderWake>,
}

impl OutputPacing {
    /// This output's scene holds an animation: its own frame chain carries
    /// it, or a border steps on its own schedule.
    pub(crate) fn shows_animation(&self) -> bool {
        self.animating || self.border.is_some()
    }

    /// The timer owes this output one redraw wake: a due caustics frame or
    /// border step, or an animation whose frame chain stopped. A due step
    /// marks the surface dirty even while a frame is pending, so that
    /// frame's VBlank draws it.
    pub(crate) fn needs_wake(&self, chain_idle: bool) -> bool {
        self.caustics.is_some_and(|delay| delay.is_zero())
            || self.border.is_some_and(|border| border.delay.is_zero())
            || (self.animating && chain_idle)
    }

    /// Samples `output` after the timer pruned finished animations.
    /// `animation_active` is the global answer; when it is `false`, no
    /// output can animate and the placement walk is skipped.
    pub(crate) fn sample(
        state: &Tide,
        output: &Output,
        period: Duration,
        animation_active: bool,
    ) -> Self {
        let placements = animation_active
            .then(|| state.render_placements(output))
            .flatten();
        let animating = placements.as_deref().is_some_and(|placements| {
            state.output_animates_besides_paced_borders(output, placements)
        }) || state.output_shader_animated(output);
        let border = placements
            .as_deref()
            .and_then(|placements| state.border_step_delay(output, placements));
        Self {
            period,
            animating,
            caustics: state.caustics_redraw_delay_for_output(output),
            border,
        }
    }
}

/// How many of `outputs` show an animation, for the maintenance statistics.
pub(crate) fn animating_outputs(outputs: &[OutputPacing]) -> usize {
    outputs
        .iter()
        .filter(|output| output.shows_animation())
        .count()
}

/// Delay until the next maintenance tick. Outputs that animate pace
/// themselves, so their refresh rate never sets this cadence.
pub(crate) fn maintenance_delay(animation_active: bool, outputs: &[OutputPacing]) -> Duration {
    let mut next = IDLE_MAINTENANCE;
    for output in outputs {
        if let Some(delay) = output.caustics {
            // A due caustics frame is drawn by the output itself. The next
            // deadline is known after that frame, one retrace later at the
            // earliest.
            next = next.min(if delay.is_zero() {
                output.period
            } else {
                delay
            });
        }
    }
    for output in outputs {
        // A border-only output draws on its border's steps, not on retraces.
        // A due step is asked for on this wake and the frame drawn for it
        // waits for the step after now, so the timer sleeps until that step
        // instead of waking a retrace later to learn it (two wakes per
        // step). An output with another animation re-arms itself.
        match output.border.filter(|_| !output.animating) {
            Some(border) if border.delay.is_zero() => next = next.min(border.next_step),
            Some(border) => next = next.min(border.delay),
            None => {}
        }
    }
    if animation_active && !outputs.iter().any(OutputPacing::shows_animation) {
        // Animation that no output shows (a hidden workspace, a window on a
        // dark output) still advances in wall-clock time. The slowest live
        // retrace keeps it stepping without outpacing any output.
        if let Some(slowest) = outputs.iter().map(|output| output.period).max() {
            next = next.min(slowest);
        }
    }
    next
}

/// Delay before re-rendering an output whose last `consecutive` frames
/// failed to render or queue (for example `EBUSY` during a modeset). A failed
/// frame leaves no VBlank and no estimated-VBlank timer, so without this an
/// animating output froze until the next maintenance tick. The first retry
/// waits one retrace; repeats double up to the idle cadence so a persistent
/// failure does not log at the refresh rate.
pub(crate) fn failed_frame_retry(period: Duration, consecutive: u32) -> Duration {
    let doublings = consecutive.saturating_sub(1).min(16);
    period
        .saturating_mul(1 << doublings)
        .min(IDLE_MAINTENANCE.max(period))
}

/// Advance the clocks a frame samples. Every wake that may render runs this
/// first, so an output's frame chain moves its own physics without help
/// from the maintenance timer.
pub(crate) fn advance_frame_clocks(state: &mut Tide) {
    state.update_window_depths();
    state.update_urgent_pulses();
    state.update_float_physics_full();
    state.update_currents();
    state.update_buoyancy();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(period_us: u64, animating: bool, caustics: Option<Duration>) -> OutputPacing {
        OutputPacing {
            period: Duration::from_micros(period_us),
            animating,
            caustics,
            border: None,
        }
    }

    #[test]
    fn failed_frames_retry_from_one_retrace_and_back_off() {
        let period = Duration::from_micros(6_944);
        assert_eq!(failed_frame_retry(period, 1), period);
        assert_eq!(failed_frame_retry(period, 2), period * 2);
        assert_eq!(failed_frame_retry(period, 4), period * 8);
        // A persistent failure settles at the idle cadence, never slower.
        assert_eq!(failed_frame_retry(period, 9), IDLE_MAINTENANCE);
        assert_eq!(failed_frame_retry(period, u32::MAX), IDLE_MAINTENANCE);
        // A mode-less output already retries at the idle cadence.
        assert_eq!(failed_frame_retry(IDLE_MAINTENANCE, 1), IDLE_MAINTENANCE);
    }

    #[test]
    fn idle_desktop_ticks_at_the_idle_cadence() {
        let outputs = [output(5_555, false, None), output(16_667, false, None)];
        assert_eq!(maintenance_delay(false, &outputs), IDLE_MAINTENANCE);
        assert_eq!(maintenance_delay(false, &[]), IDLE_MAINTENANCE);
    }

    #[test]
    fn an_animating_output_paces_itself_instead_of_the_timer() {
        // The fast output animates; the slow one is still. The old timer ran
        // at the fastest mode here and stepped every window at that rate.
        let fast_animates = [output(5_555, true, None), output(16_667, false, None)];
        assert_eq!(maintenance_delay(true, &fast_animates), IDLE_MAINTENANCE);
        let slow_animates = [output(5_555, false, None), output(16_667, true, None)];
        assert_eq!(maintenance_delay(true, &slow_animates), IDLE_MAINTENANCE);
    }

    #[test]
    fn unseen_animation_steps_at_the_slowest_live_retrace() {
        let outputs = [output(5_555, false, None), output(16_667, false, None)];
        assert_eq!(
            maintenance_delay(true, &outputs),
            Duration::from_micros(16_667)
        );
        // With every output dark there is nothing to match.
        assert_eq!(maintenance_delay(true, &[]), IDLE_MAINTENANCE);
    }

    #[test]
    fn caustics_deadlines_wake_the_timer_on_their_own_output() {
        let scheduled = [
            output(5_555, true, None),
            output(16_667, false, Some(Duration::from_millis(30))),
        ];
        assert_eq!(
            maintenance_delay(true, &scheduled),
            Duration::from_millis(30)
        );
        // A due frame waits one retrace of the output that draws it, not of
        // the fastest output.
        let due = [
            output(5_555, false, None),
            output(16_667, true, Some(Duration::ZERO)),
        ];
        assert_eq!(maintenance_delay(true, &due), Duration::from_micros(16_667));
    }

    fn border(delay_ms: u64, next_step_us: u64) -> Option<BorderWake> {
        Some(BorderWake {
            delay: Duration::from_millis(delay_ms),
            next_step: Duration::from_micros(next_step_us),
        })
    }

    #[test]
    fn a_border_paced_output_wakes_the_timer_at_its_next_step() {
        let mut paced = output(5_555, false, None);
        paced.border = border(12, 12_000);
        let outputs = [paced, output(16_667, false, None)];
        // The border is shown, so no slowest-retrace stepping either.
        assert_eq!(maintenance_delay(true, &outputs), Duration::from_millis(12));
        // Another animation on the output keeps its full-rate chain, so the
        // border deadline adds no wake of its own, due or not.
        let mut busy = output(5_555, true, None);
        busy.border = border(12, 12_000);
        assert_eq!(maintenance_delay(true, &[busy]), IDLE_MAINTENANCE);
        busy.border = border(0, 16_000);
        assert_eq!(maintenance_delay(true, &[busy]), IDLE_MAINTENANCE);
    }

    #[test]
    fn a_due_border_step_sleeps_until_the_step_after_it() {
        // 60 fps border on a 180 Hz output. The wake that finds the step due
        // asks for the frame; the frame waits for the next step, 16.7 ms on.
        // Waking one retrace later only to learn that deadline doubled the
        // timer's rate (about 100 wakes/s for 50 to 60 border frames/s).
        let mut due = output(5_555, false, None);
        due.border = border(0, 16_667);
        assert!(due.needs_wake(true));
        assert_eq!(
            maintenance_delay(true, &[due]),
            Duration::from_micros(16_667)
        );
        // A wake that landed late still aims at the step boundary, so the
        // lateness does not add up across steps.
        due.border = border(0, 13_000);
        assert_eq!(
            maintenance_delay(true, &[due]),
            Duration::from_micros(13_000)
        );
    }
}
