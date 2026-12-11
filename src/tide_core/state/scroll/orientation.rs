//! Which way a workspace's Scroll strip runs, and the movement decisions that
//! depend on it. The value comes from `workspace_rule { orientation }` over
//! the global `scroll { orientation }`.

use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

use crate::{config::Direction, scroll::Orientation};

use super::Tide;

impl Tide {
    /// The axis `workspace`'s strip runs along.
    pub(crate) fn scroll_orientation(&self, workspace: u32) -> Orientation {
        self.config.scroll_orientation(workspace)
    }

    /// `scroll_orientation` for the workspace holding `surface`, falling
    /// back to the global setting for a window the layout does not know.
    pub(in crate::tide_core::state) fn surface_scroll_orientation(
        &self,
        surface: &WlSurface,
    ) -> Orientation {
        self.spatial
            .workspaces
            .layout
            .workspace_of(surface)
            .map_or(self.config.scroll.orientation, |workspace| {
                self.scroll_orientation(workspace)
            })
    }

    /// The axis drop zones and their preview bars are measured along. A
    /// page splits its windows along the strip, so pages swap the axes:
    /// the strip-direction quarters join a page, the cross quarters open a
    /// new page.
    pub(crate) fn scroll_drop_orientation(&self, workspace: u32) -> Orientation {
        match (self.config.scroll.pages, self.scroll_orientation(workspace)) {
            (false, orientation) => orientation,
            (true, Orientation::Horizontal) => Orientation::Vertical,
            (true, Orientation::Vertical) => Orientation::Horizontal,
        }
    }

    /// Whether `direction` runs along the strip holding `surface`, and its
    /// step (-1/1).
    pub(in crate::tide_core::state) fn scroll_axis_step(
        &self,
        surface: &WlSurface,
        direction: Direction,
    ) -> (bool, isize) {
        let along = matches!(
            (self.surface_scroll_orientation(surface), direction),
            (Orientation::Horizontal, Direction::Left | Direction::Right)
                | (Orientation::Vertical, Direction::Up | Direction::Down)
        );
        let step = if matches!(direction, Direction::Left | Direction::Up) {
            -1
        } else {
            1
        };
        (along, step)
    }

    /// The effective orientation as IPC reports it; `None` outside Scroll.
    pub(crate) fn scroll_orientation_name(&self, workspace: u32) -> Option<&'static str> {
        (self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll))
            .then(|| self.scroll_orientation(workspace).as_str())
    }

    /// Whether strip-anchored floaters keep their place on the strip when a
    /// whole workspace moves from `from` to `to`. A strip offset along one
    /// axis means nothing on a strip running along the other.
    pub(in crate::tide_core::state) fn strip_anchor_survives_transfer(
        &self,
        from: u32,
        to: u32,
    ) -> bool {
        self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll)
            && self.config.scroll.float_anchor == crate::scroll::FloatAnchor::Strip
            && self.scroll_orientation(from) == self.scroll_orientation(to)
    }
}
