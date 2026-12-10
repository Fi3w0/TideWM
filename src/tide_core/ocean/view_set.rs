//! Reading and setting one output's camera as a whole view, for the Ocean
//! overview.
//!
//! The overview zooms the camera out to every window, then back to where it
//! was or onto a window it picked. It needs the camera's target (not the
//! middle of a motion) and a way to send origin and zoom together. Both
//! stay small and local here; the camera model itself lives in the parent.

use std::time::Duration;

use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle},
};

use super::{OceanCamera, OceanSpace};
use crate::config::SplitBias;

impl OceanSpace {
    /// Where `output`'s camera is heading: its target when a motion is in
    /// flight, its resting view otherwise.
    pub(crate) fn camera_target(&self, output: &str) -> OceanCamera {
        self.cameras
            .get(output)
            .copied()
            .unwrap_or_else(|| self.camera(output))
    }

    /// Sends the camera to `view`, over `duration` (zero is at once), along
    /// a straight path.
    pub(crate) fn set_view(&mut self, output: &str, view: OceanCamera, duration: Duration) {
        self.set_camera(output, view, duration, 0.0, None);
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
