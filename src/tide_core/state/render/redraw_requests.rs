//! Redraw requests: coalesced damage per output, and who asked for it. Each
//! request names its source (committing client, layer, surface role or the
//! calling line) so `tidectl perf` can say what drives an output's frames.

use std::{collections::HashSet, panic::Location};

use smithay::{
    desktop::{layer_map_for_output, WindowSurfaceType},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::compositor::get_role,
};

use super::super::{SessionLock, Tide};
use crate::redraw_sources::RedrawSource;

impl Tide {
    /// Drops the render counters and redraw sources of a departing output.
    pub(crate) fn forget_output_counters(&mut self, output: &Output) {
        self.render.motion.native_render_stats.remove(output);
        self.render.motion.redraw_requests.forget_sources(output);
    }

    /// Marks that something changed and a frame needs to be composited.
    /// Backends should render only when this is true (or a toast is active)
    /// rather than redrawing every frame regardless of damage.
    #[track_caller]
    pub fn request_redraw(&mut self) {
        self.request_redraw_from(&RedrawSource::Caller(Location::caller()));
    }

    /// `request_redraw` with the caller named for `tidectl perf`. A global
    /// request counts once for every output it dirties.
    pub(crate) fn request_redraw_from(&mut self, source: &RedrawSource<'_>) {
        for output in self.space.outputs() {
            self.render
                .motion
                .redraw_requests
                .record_source(output, source);
        }
        self.request_redraw_uncounted();
    }

    /// Global damage that is not a redraw source of its own.
    fn request_redraw_uncounted(&mut self) {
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
    #[track_caller]
    pub(crate) fn request_output_redraw(&mut self, output: &Output) {
        self.request_output_redraw_from(output, &RedrawSource::Caller(Location::caller()));
    }

    pub(crate) fn request_output_redraw_from(
        &mut self,
        output: &Output,
        source: &RedrawSource<'_>,
    ) {
        if !self.space.outputs().any(|mapped| mapped == output) {
            return;
        }
        self.render
            .motion
            .redraw_requests
            .record_source(output, source);
        self.request_output_redraw_uncounted(output);
    }

    /// Also reaches an output that is out of the space, such as a mirror
    /// target, which `request_output_redraw` skips.
    pub(crate) fn request_output_redraw_uncounted(&mut self, output: &Output) {
        self.render.motion.redraw_requests.request_output(output);
        if let Some(wakeup) = &self.render.motion.redraw_wakeup {
            wakeup.ping();
        }
    }

    /// Damage a committed surface's current scene. The compositor calls this
    /// before and after role/geometry handling so both old and new extents
    /// are cleared. Lifecycle/layout/focus changes may still request global
    /// damage through their existing paths; unknown roles retain that fallback.
    /// This is the call that counts the commit in the redraw sources.
    pub(crate) fn request_surface_commit_redraw(&mut self, root: &WlSurface) {
        self.surface_commit_redraw(root, true);
    }

    /// The same damage before role handling. Not counted in the redraw
    /// sources, so one commit shows once.
    pub(crate) fn request_surface_commit_predamage(&mut self, root: &WlSurface) {
        self.surface_commit_redraw(root, false);
    }

    #[allow(clippy::mutable_key_type)] // Stable Wayland protocol identity.
    fn surface_commit_redraw(&mut self, root: &WlSurface, counted: bool) {
        #[cfg(feature = "accessibility")]
        self.schedule_accessibility_sync();
        if self.mapped_toplevel_window(root).is_some() {
            let source = RedrawSource::Window(root);
            self.request_surface_redraws_from(
                &HashSet::from([root.clone()]),
                counted.then_some(&source),
            );
            return;
        }
        let layer = self.space.outputs().find_map(|output| {
            layer_map_for_output(output)
                .layer_for_surface(root, WindowSurfaceType::TOPLEVEL)
                .map(|layer| (output.clone(), layer.clone()))
        });
        if let Some((output, layer)) = layer {
            if counted {
                let source = RedrawSource::Layer(layer.namespace());
                self.request_output_redraw_from(&output, &source);
            } else {
                self.request_output_redraw_uncounted(&output);
            }
        } else if counted {
            let source = RedrawSource::Role(get_role(root).unwrap_or("none"));
            self.request_redraw_from(&source);
        } else {
            self.request_redraw_uncounted();
        }
    }

    /// Queue cosmetic physics changes on every output that renders an
    /// affected window. Placement filtering preserves independent/shared Ocean
    /// views, screen pins, and Classic floating overlap without an owner cache.
    #[allow(clippy::mutable_key_type)] // Bounded set of stable Wayland protocol identities.
    #[track_caller]
    pub(in crate::tide_core::state) fn request_surface_redraws(
        &mut self,
        surfaces: &HashSet<WlSurface>,
    ) {
        let source = RedrawSource::Caller(Location::caller());
        self.request_surface_redraws_from(surfaces, Some(&source));
    }

    #[allow(clippy::mutable_key_type)] // Bounded set of stable Wayland protocol identities.
    fn request_surface_redraws_from(
        &mut self,
        surfaces: &HashSet<WlSurface>,
        source: Option<&RedrawSource<'_>>,
    ) {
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
            if self.render.motion.redraw_requests.request_surface_changes(
                &output,
                &placements,
                surfaces,
            ) {
                requested = true;
                if let Some(source) = source {
                    self.render
                        .motion
                        .redraw_requests
                        .record_source(&output, source);
                }
            }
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
        let taken = self.render.motion.redraw_requests.take();
        // A virtual mirror source draws only when asked, so its redraw is
        // the moment to queue the picture its targets show.
        self.queue_virtual_mirror_sources(&taken);
        taken
    }
}
