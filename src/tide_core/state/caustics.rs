//! Caustics overlay state: configured check, idle-decay pacing and
//! the release of its textures when the effect is turned off.

use std::time::Duration;

use smithay::output::Output;

use super::{SessionLock, Tide};

impl Tide {
    /// Whether the config asks for the caustics overlay at all.
    pub(super) fn caustics_configured(&self) -> bool {
        self.config.water_effects
            && self.config.caustics.enabled
            && self.config.caustics.intensity > 0.0
    }

    /// Drops every output's caustics pattern textures once the effect is
    /// off. They are recreated lazily when it is turned back on.
    pub(crate) fn release_caustics_textures(&mut self) {
        if !self.render.motion.caustics.is_empty() {
            self.render.motion.caustics.clear();
        }
    }

    /// The frame rate the caustics overlay should currently run at:
    /// `caustics.fps` when the user is active, stepping down through the
    /// configured idle tiers as minutes pass without input. Empty tier
    /// lists (or a short list) leave the rate at `fps` for the remaining
    /// idle time. Both lists are parallel and ascending in time. A tier
    /// of 0 means "stop pumping entirely" -- `caustics_active` treats it
    /// like `fps = 0` (frozen, zero extra frames), never as a 1Hz zombie.
    pub(super) fn caustics_effective_fps(&self) -> u32 {
        let cfg = &self.config.caustics;
        let mut fps = cfg.fps;
        if cfg.idle_fps.is_empty() || cfg.idle_after_ms.is_empty() {
            return fps;
        }
        let idle_ms = self.input.last_activity.elapsed().as_millis() as u64;
        for (after_ms, tier_fps) in cfg.idle_after_ms.iter().zip(&cfg.idle_fps) {
            if idle_ms >= *after_ms {
                fps = (*tier_fps).min(fps);
            }
        }
        fps
    }

    pub(crate) fn caustics_redraw_delay(&self) -> Option<Duration> {
        self.space
            .outputs()
            .filter_map(|output| self.caustics_redraw_delay_for_output(output))
            .min()
    }

    pub(crate) fn caustics_redraw_delay_for_output(&self, output: &Output) -> Option<Duration> {
        let cfg = &self.config.caustics;
        if !matches!(self.session_lock, SessionLock::Unlocked)
            || !self.config.water_effects
            || !cfg.enabled
            || cfg.intensity <= 0.0
            || cfg.fps == 0
            || cfg.speed <= 0.0
        {
            return None;
        }
        let fps = self.caustics_effective_fps();
        if fps == 0 {
            return None;
        }
        let period = Duration::from_secs_f64(1.0 / f64::from(fps));
        let program_retry = self.render.gpu.caustics_program.retry_in(period);
        Some(
            self.render
                .motion
                .caustics
                .get(&output.name())
                .and_then(|caustics| caustics.next_frame_in(fps))
                .unwrap_or(period)
                .max(program_retry),
        )
    }

    pub(super) fn caustics_active(&self) -> bool {
        self.caustics_redraw_delay()
            .is_some_and(|delay| delay.is_zero())
    }
}
