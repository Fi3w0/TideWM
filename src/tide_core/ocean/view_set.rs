//! Reading and setting one output's camera as a whole view, for the Ocean
//! overview.
//!
//! The overview zooms the camera out to every window, then back to where it
//! was or onto a window it picked. It needs a way to send origin and zoom
//! together, kept small and local here; the camera model and its
//! `camera_target` live in the parent.

use std::time::Duration;

use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle},
};

use super::{OceanCamera, OceanSpace};
use crate::config::SplitBias;

impl OceanSpace {
    /// Sends the camera to `view`; a zero `duration` jumps, otherwise it chases at
    /// the configured camera pace.
    pub(crate) fn set_view(&mut self, output: &str, view: OceanCamera, duration: Duration) {
        self.set_camera(output, view, duration, None);
    }

    /// Every window `output` shows, front to back, with its world rectangle.
    /// A window pinned to the screen has none: it ignores the camera.
    pub(crate) fn windows_on_output(
        &self,
        output: &str,
        gap: i32,
        split_bias: SplitBias,
    ) -> Vec<(WlSurface, Option<Rectangle<i32, Logical>>)> {
        self.world_layouts(gap, split_bias)
            .into_iter()
            .filter_map(|(window, rect, _)| {
                let surface = window.toplevel()?.wl_surface().clone();
                if !self.visible_on_output(&surface, output) {
                    return None;
                }
                let rect = (!self.is_screen_pinned(&surface)).then_some(rect);
                Some((surface, rect))
            })
            .collect()
    }
}
