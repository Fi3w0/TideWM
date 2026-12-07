//! Redraw requests: marking all outputs, one output or the outputs showing
//! a surface dirty, and the backend wakeup that carries them.

use std::collections::HashSet;

use smithay::{
    desktop::{layer_map_for_output, WindowSurfaceType},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
};

use super::{SessionLock, Tide};

impl Tide {
    /// Marks that something changed and a frame needs to be composited.
    /// Backends should render only when this is true (or a toast is active)
    /// rather than redrawing every frame regardless of damage.
    pub fn request_redraw(&mut self) {
        self.render.motion.redraw_requests.request_all();
        if let Some(wakeup) = &self.render.motion.redraw_wakeup {
            wakeup.ping();
        }
        #[cfg(feature = "accessibility")]
        self.schedule_accessibility_sync();
    }

    /// Scope backend work to a live output. Capture and animation wakeups
    /// change pixels, not the accessibility tree. Coalescing is bounded by
    /// the live output set rather than a hardware-specific output count.
    pub(crate) fn request_output_redraw(&mut self, output: &Output) {
        if !self.space.outputs().any(|mapped| mapped == output) {
            return;
        }
        self.render.motion.redraw_requests.request_output(output);
        if let Some(wakeup) = &self.render.motion.redraw_wakeup {
            wakeup.ping();
        }
    }

    /// Damage a committed surface's current scene. The compositor calls this
    /// before and after role/geometry handling so both old and new extents
    /// are cleared. Lifecycle/layout/focus changes may still request global
    /// damage through their existing paths; unknown roles retain that fallback.
    #[allow(clippy::mutable_key_type)] // Stable Wayland protocol identity.
    pub(crate) fn request_surface_commit_redraw(&mut self, root: &WlSurface) {
        #[cfg(feature = "accessibility")]
        self.schedule_accessibility_sync();
        if self.mapped_toplevel_window(root).is_some() {
            self.request_surface_redraws(&HashSet::from([root.clone()]));
            return;
        }
        let output = self
            .space
            .outputs()
            .find(|output| {
                layer_map_for_output(output)
                    .layer_for_surface(root, WindowSurfaceType::TOPLEVEL)
                    .is_some()
            })
            .cloned();
        if let Some(output) = output {
            self.request_output_redraw(&output);
        } else {
            self.request_redraw();
        }
    }

    /// Queue cosmetic physics changes on every output that renders an
    /// affected window. Placement filtering preserves independent/shared Ocean
    /// views, screen pins, and Classic floating overlap without an owner cache.
    #[allow(clippy::mutable_key_type)] // Bounded set of stable Wayland protocol identities.
    pub(super) fn request_surface_redraws(&mut self, surfaces: &HashSet<WlSurface>) {
        if surfaces.is_empty()
            || self.render.motion.redraw_requests.is_global()
            || !matches!(self.session_lock, SessionLock::Unlocked)
        {
            return;
        }
        // Mapping may have happened since the last backend frame; Classic's
        // per-output Space cache must reflect those live windows before use.
        self.refresh_space();
        let outputs: Vec<Output> = self.space.outputs().cloned().collect();
        let mut requested = false;
        for output in outputs {
            let Some(placements) = self.render_placements(&output) else {
                continue;
            };
            requested |= self.render.motion.redraw_requests.request_surface_changes(
                &output,
                &placements,
                surfaces,
            );
        }
        if requested {
            if let Some(wakeup) = &self.render.motion.redraw_wakeup {
                wakeup.ping();
            }
        }
    }

    pub(crate) fn install_redraw_wakeup(
        &mut self,
        wakeup: smithay::reexports::calloop::ping::Ping,
    ) {
        self.render.motion.redraw_wakeup = Some(wakeup);
    }

    /// Whether a frame was explicitly marked dirty. Timed toasts request
    /// their next frame from the backend after each successful render;
    /// treating every live toast as implicitly dirty here would make a
    /// persistent error toast redraw forever at the timer's full rate.
    /// Clears the flag as a side effect, since the caller is about to render.
    pub(crate) fn take_redraw_requests(&mut self) -> crate::redraw::RedrawRequests {
        self.render.motion.redraw_requests.take()
    }
}
