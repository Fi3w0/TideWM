use smithay::{
    desktop::utils::bbox_from_surface_tree,
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    utils::{Logical, Point, Rectangle},
    wayland::compositor::with_states,
};

use super::{SessionLock, Tide};

impl Tide {
    pub(crate) fn request_pointer_motion_redraw(
        &mut self,
        previous: Point<f64, Logical>,
        current: Point<f64, Logical>,
    ) {
        // Grabs and modal paths can move more than the cursor. Keep their
        // existing repaint scope, as well as the lock and picker overrides.
        if self.ipc.pick.is_some()
            || self.input.dnd_icon.is_some()
            || !matches!(self.session_lock, SessionLock::Unlocked)
            || self
                .seat
                .get_pointer()
                .is_some_and(|pointer| pointer.is_grabbed())
        {
            self.request_redraw();
            return;
        }
        let margin = match &self.input.cursor_status {
            CursorImageStatus::Surface(surface) => {
                let hotspot = with_states(surface, |states| {
                    states
                        .data_map
                        .get::<CursorImageSurfaceData>()
                        .map(|data| data.lock().unwrap().hotspot)
                        .unwrap_or_default()
                });
                let bounds = bbox_from_surface_tree(surface, (0, 0)).to_f64();
                let start = bounds.loc - hotspot.to_f64();
                let end = start + bounds.size.to_point();
                Some(
                    start
                        .x
                        .abs()
                        .max(start.y.abs())
                        .max(end.x.abs())
                        .max(end.y.abs()),
                )
            }
            CursorImageStatus::Named(icon) => self.named_cursor_margin(*icon),
            CursorImageStatus::Hidden if self.config.cursor_always_visible => {
                self.named_cursor_margin(CursorIcon::Default)
            }
            CursorImageStatus::Hidden => return,
        };
        let Some(margin) = margin else {
            // The renderer loads new theme icons on demand. Until it has
            // seen this icon, we cannot bound its footprint.
            self.request_redraw();
            return;
        };

        let mut requested = false;
        for output in self.space.outputs() {
            if self.render.motion.redraw_requests.includes(output) {
                continue;
            }
            let Some(geometry) = self.space.output_geometry(output) else {
                continue;
            };
            // Include the old and new footprints, with room for rounding in
            // physical coordinates on fractional-scale outputs.
            let padding = margin + 2.0 / output.current_scale().fractional_scale();
            if [previous, current].into_iter().any(|point| {
                let footprint = Rectangle::new(
                    (point.x - padding, point.y - padding).into(),
                    (2.0 * padding, 2.0 * padding).into(),
                );
                geometry.to_f64().overlaps_or_touches(footprint)
            }) {
                self.render.motion.redraw_requests.request_output(output);
                requested = true;
            }
        }
        if requested {
            if let Some(wakeup) = &self.render.motion.redraw_wakeup {
                wakeup.ping();
            }
        }
    }

    fn named_cursor_margin(&self, icon: CursorIcon) -> Option<f64> {
        match &self.input.cursor_theme {
            Some(theme) => theme.motion_margin(icon),
            None => Some(f64::from(crate::cursor::FALLBACK_SIZE)),
        }
    }
}
