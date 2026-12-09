//! Floating window body state for the float_physics effect.

use std::time::Instant;

use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

use super::super::{FloatBodyContext, Tide};

impl Tide {
    /// Toggles ambient "sitting on water" sway for `surface`: once on, a
    /// continuous sine-wave offset (`float_physics::ambient_sample`, sampled
    /// fresh every frame in `base_window_visual_sample`) runs until toggled
    /// off again, independent of the drag/map/wave kick sources -- it never
    /// settles the way a kick does, by design. Floating windows only -- a
    /// tiled window has no offset render slot to sway in without visibly
    /// drifting off its own tile boundary, so this is a silent no-op on one.
    pub(crate) fn toggle_float_ambient(&mut self, surface: &WlSurface) {
        if !self.is_floating(surface) {
            return;
        }
        if self.physics.window_float_ambient.remove(surface).is_some() {
            self.request_redraw();
            return;
        }
        // The value is the time origin `ambient_sample`'s `elapsed` measures
        // from, not a due time -- there's nothing to schedule.
        self.physics
            .window_float_ambient
            .insert(surface.clone(), Instant::now());
        self.request_redraw();
    }

    /// Resolves one body's logical anchor, area-derived mass, and edge bounds
    /// once per outer tick for reuse across fixed substeps.
    pub(in crate::tide_core::state) fn float_body_context(
        &self,
        surface: &WlSurface,
    ) -> Option<FloatBodyContext> {
        let rect = self.window_rect_for_kick(surface)?;
        let anchor = (
            rect.loc.x as f64,
            rect.loc.y as f64,
            rect.size.w as f64,
            rect.size.h as f64,
        );
        const MIN_MASS: f64 = 1.0;
        let mass = (anchor.2 * anchor.3).max(MIN_MASS);
        let output_bounds = match self.spatial.engine.ownership() {
            crate::config::SpatialOwnership::Workspaces => {
                self.mapped_toplevel_window(surface).and_then(|window| {
                    let output = self.output_for_window(&window)?;
                    let geo = self.space.output_geometry(&output)?;
                    Some((
                        geo.loc.x as f64,
                        geo.loc.y as f64,
                        geo.size.w as f64,
                        geo.size.h as f64,
                    ))
                })
            }
            crate::config::SpatialOwnership::Ocean => self
                .spatial
                .ocean
                .entry_output(surface)
                .and_then(|name| self.output_by_name(name).map(|output| (name, output)))
                .and_then(|(name, output)| {
                    let viewport = self.space.output_geometry(&output)?.size;
                    Some(self.spatial.ocean.viewport_world_bounds(name, viewport))
                }),
        };
        Some(FloatBodyContext {
            surface: surface.clone(),
            anchor,
            mass,
            output_bounds,
        })
    }

    /// Marks the exact floating window being directly manipulated. Move
    /// grabs call this from their own motion/unset callbacks; it does not
    /// query the pointer or seat, avoiding the re-entrant grab deadlock class
    /// documented elsewhere in this state module.
    pub(crate) fn set_floating_dragging(&mut self, surface: &WlSurface, dragging: bool) {
        if dragging {
            self.input.floating_dragging.insert(surface.clone());
        } else {
            self.input.floating_dragging.remove(surface);
        }
        self.physics.buoyancy_dirty = true;
        self.request_redraw();
    }
}
