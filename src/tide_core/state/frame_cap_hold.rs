//! Frame requests `frame_only_commit` holds on the `max_fps` timer, and
//! forgetting a surface the cap tracked.

use std::time::Duration;

use smithay::{
    desktop::Window, output::Output, reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::seat::WaylandFocus,
};

use super::{has_pending_callbacks, Tide, Waiting};

impl Tide {
    /// Holds `window`'s frame request until one `gap` after its last answer
    /// and one `period` from now: how `frame_only_commit` answers a commit
    /// that changed nothing, once per slot and without a redraw.
    pub(in crate::tide_core::state) fn hold_frame_request(
        &self,
        window: &Window,
        output: &Output,
        gap: Duration,
        period: Duration,
    ) {
        let Some(surface) = window.wl_surface().map(|s| s.into_owned()) else {
            return;
        };
        if !has_pending_callbacks(window) {
            return;
        }
        let mut state = self.frame_cap.borrow_mut();
        let last = state.last_sent.get(&surface).copied();
        let not_before = (last.unwrap_or_default() + gap).max(self.start_time.elapsed() + period);
        let held = Waiting {
            window: window.clone(),
            output: output.clone(),
            throttle: Some(gap),
            not_before,
        };
        state.waiting.insert(surface, held);
        drop(state);
        self.arm_frame_cap_timer(self.start_time + not_before);
    }

    /// Drops everything the cap remembers about a destroyed surface. A
    /// frame-only commit records `last_sent` for windows no rule caps, and
    /// only a `max_fps` rule ever swept those entries.
    pub(crate) fn frame_cap_forget(&self, surface: &WlSurface) {
        let mut state = self.frame_cap.borrow_mut();
        state.resolved.remove(surface);
        state.last_sent.remove(surface);
        state.waiting.remove(surface);
    }

    /// The udev session paused or resumed. While it is paused nothing
    /// renders, so no frame request is answered without a render either.
    pub(crate) fn set_frames_paused(&self, paused: bool) {
        self.frame_cap.borrow_mut().session_paused = paused;
    }

    /// Whether `output` shows frames now: powered on, session active. The
    /// timer answers no held frame request for a dark output, as no render
    /// would have.
    pub(in crate::tide_core::state) fn output_shows_frames(&self, output: &Output) -> bool {
        !self.frame_cap.borrow().session_paused
            && self.wlr_output_power_management_state.is_on(output)
    }

    /// Entries the cap holds for `surface`, for tests.
    #[cfg(test)]
    pub(crate) fn frame_cap_tracks(&self, surface: &WlSurface) -> bool {
        let state = self.frame_cap.borrow();
        state.resolved.contains_key(surface)
            || state.last_sent.contains_key(surface)
            || state.waiting.contains_key(surface)
    }
}
