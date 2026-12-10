//! `ocean-fit-all` and `ocean-frame-window`: camera framing actions.

use std::time::Duration;

use crate::{
    ocean::framing::{union_rects, Framing},
    state::Tide,
};

impl Tide {
    /// Framing for this output: padding from the config, never magnifying
    /// past 1:1 (a small window is shown at its own size, not blown up) and
    /// never outside the configured zoom range.
    fn ocean_framing(&self) -> Framing {
        let (min_zoom, max_zoom) = self.ocean_zoom_limits();
        Framing {
            padding: f64::from(self.config.ocean.nav.fit_padding),
            min_zoom,
            max_zoom: max_zoom.min(1.0).max(min_zoom),
        }
    }

    /// Frames every window on the primary output's canvas.
    pub(crate) fn run_ocean_fit_all(&mut self) {
        if !self.ocean_navigation_enabled() {
            return;
        }
        let Some(output) = self.primary_output() else {
            return;
        };
        let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
            return;
        };
        let name = output.name();
        let rects = self
            .spatial
            .ocean
            .world_layouts(self.config.gaps, self.config.bsp_split_bias)
            .into_iter()
            .filter_map(|(window, rect, _)| {
                let surface = window.toplevel()?.wl_surface().clone();
                (self.spatial.ocean.visible_on_output(&surface, &name)
                    && !self.spatial.ocean.is_screen_pinned(&surface))
                .then_some(rect)
            });
        let Some(all) = union_rects(rects) else {
            return;
        };
        let framing = self.ocean_framing();
        self.spatial.ocean.frame_rect(
            &name,
            viewport,
            all,
            framing,
            Duration::from_millis(self.config.ocean.camera_animation_ms),
        );
        self.queue_pointer_focus_refresh();
        self.request_redraw();
    }

    /// Frames the focused window.
    pub(crate) fn run_ocean_frame_window(&mut self) {
        if !self.ocean_navigation_enabled() {
            return;
        }
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        // The output the window lives on, so the camera that frames it is
        // the one that shows it; the usual focused/pointer output otherwise.
        let Some(output) = self
            .owner_output_of_surface(&surface)
            .or_else(|| self.primary_output())
        else {
            return;
        };
        let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
            return;
        };
        if self.spatial.ocean.is_screen_pinned(&surface) {
            return;
        }
        let Some(rect) =
            self.spatial
                .ocean
                .world_rect(&surface, self.config.gaps, self.config.bsp_split_bias)
        else {
            return;
        };
        let framing = self.ocean_framing();
        self.spatial.ocean.frame_rect(
            &output.name(),
            viewport,
            rect,
            framing,
            Duration::from_millis(self.config.ocean.camera_animation_ms),
        );
        self.queue_pointer_focus_refresh();
        self.request_redraw();
    }
}
