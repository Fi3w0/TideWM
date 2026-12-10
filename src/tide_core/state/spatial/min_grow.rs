//! Making room for a tiled window that renders at its client minimum.

use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Size},
};

use super::super::Tide;
use crate::layout::Axis;

impl Tide {
    /// A tiled window renders at its XDG minimum on the flagged axes because
    /// its tile (`promised`) is smaller. Grows the nearest split toward
    /// `actual` where that helps the workspace overall, or retiles when the
    /// layout already has more room for it (a raised minimum), and returns
    /// whether it retiled. When neither helps the minimums cannot all fit:
    /// the window keeps its tile and nothing is reconfigured, so a crowded
    /// workspace settles instead of trading space between tiles forever.
    pub(crate) fn make_room_for_client_minimum(
        &mut self,
        surface: &WlSurface,
        actual: Size<i32, Logical>,
        promised: Size<i32, Logical>,
        width_at_min: bool,
        height_at_min: bool,
    ) -> bool {
        let layouts = &self.spatial.workspaces.layout;
        let Some((output, workspace)) = layouts
            .output_of(surface)
            .map(str::to_string)
            .zip(layouts.workspace_of(surface))
        else {
            return false;
        };
        let Some(area) = self
            .output_by_name(&output)
            .and_then(|output| self.output_tiling_area(&output))
        else {
            return false;
        };
        let gap = self.gaps_for(&output, workspace);
        let layouts = &mut self.spatial.workspaces.layout;
        let mut changed = false;
        for (constrained, axis, delta) in [
            (width_at_min, Axis::Horizontal, actual.w - promised.w),
            (height_at_min, Axis::Vertical, actual.h - promised.h),
        ] {
            if constrained {
                changed |= layouts.grow_for_client_minimum(
                    &output,
                    workspace,
                    area,
                    gap,
                    surface,
                    axis,
                    f64::from(delta),
                );
            }
        }
        changed = changed
            || layouts.tile_nearer_minimum(&output, workspace, area, gap, surface, promised);
        if changed {
            self.retile();
        }
        changed
    }
}
