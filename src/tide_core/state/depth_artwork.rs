//! Pacing of the Depth `look = image` artwork: one decoder wakeup or GIF
//! deadline for the whole artwork, whatever the window count. A new frame
//! of the artwork repaints only the outputs that draw a sleeping window,
//! so an animated artwork on one monitor leaves the others idle.

use std::time::Instant;

use smithay::{
    output::Output,
    reexports::calloop::timer::{TimeoutAction, Timer},
};

use super::{SessionLock, Tide};

impl Tide {
    /// Outputs whose scene holds a sleeping window that the artwork can
    /// cover: powered on, unlocked, and the window on screen.
    pub(crate) fn depth_artwork_outputs(&self) -> Vec<Output> {
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            return Vec::new();
        }
        self.space
            .outputs()
            .filter(|output| {
                if !self.wlr_output_power_management_state.is_on(output) {
                    return false;
                }
                let Some(view) = self.space.output_geometry(output) else {
                    return false;
                };
                self.render_placements(output).is_some_and(|placements| {
                    placements.iter().any(|p| {
                        p.replacement_eligible()
                            && p.rect.overlaps(view)
                            && p.surface().is_some_and(|s| self.depth_asleep(s))
                    })
                })
            })
            .cloned()
            .collect()
    }

    /// One decoder wakeup/deadline for the entire artwork, regardless of window count.
    pub(super) fn poll_depth_background(&mut self) {
        let image = self.depth_active()
            && self.config.depth.effective_look() == crate::config::DepthLook::Image;
        let path = image
            .then(|| self.config.depth.background.clone())
            .flatten();
        let shown_on = if path.is_some() && self.render.motion.depth_background.can_present() {
            self.depth_artwork_outputs()
        } else {
            Vec::new()
        };
        let now = Instant::now();
        let old_status = self.render.motion.depth_background.status();
        self.render
            .motion
            .depth_background
            .configure(path.as_deref(), !shown_on.is_empty(), now);
        if self.render.motion.depth_background.poll(now) {
            for output in &shown_on {
                self.request_output_redraw(output);
            }
        }
        if self.render.motion.depth_background.status() != old_status {
            self.emit_ipc_event(crate::ipc::IpcEvent::DepthBackgroundChanged);
        }
        let deadline = self.render.motion.depth_background.deadline();
        if deadline != self.render.motion.depth_background_deadline {
            if let Some(token) = self.render.motion.depth_background_timer.take() {
                self.loop_handle.remove(token);
            }
            self.render.motion.depth_background_deadline = deadline;
            if let Some(deadline) = deadline {
                self.render.motion.depth_background_timer = self
                    .loop_handle
                    .insert_source(Timer::from_deadline(deadline), |_, _, state| {
                        state.render.motion.depth_background_timer = None;
                        state.render.motion.depth_background_deadline = None;
                        state.poll_depth_background();
                        TimeoutAction::Drop
                    })
                    .ok();
            }
        }
    }
}
