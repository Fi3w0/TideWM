//! Making room for a tiled window that renders at its client minimum.

use std::collections::HashMap;

use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle, Size},
};

use super::super::Tide;
use crate::layout::MinimumRefusal;

/// How retile trims one tile's slot before configuring the client.
enum Trim {
    Fullscreen,
    Pseudo,
    Tabbed,
}

impl Tide {
    /// A tiled window renders at its XDG minimum (`minimum`) on the flagged
    /// axes because its tile (`promised`) is smaller. Lets the layout grow a
    /// split where that helps the workspace overall, retiles if it changed
    /// anything, and returns whether it did. When nothing helps, the
    /// minimums cannot all fit: the window keeps its tile and nothing is
    /// reconfigured, so a crowded workspace settles.
    pub(crate) fn make_room_for_client_minimum(
        &mut self,
        surface: &WlSurface,
        minimum: Size<i32, Logical>,
        actual: Size<i32, Logical>,
        promised: Size<i32, Logical>,
        (width_at_min, height_at_min): (bool, bool),
    ) -> bool {
        let layouts = &self.spatial.workspaces.layout;
        let Some((output, workspace)) = layouts
            .output_of(surface)
            .map(str::to_string)
            .zip(layouts.workspace_of(surface))
        else {
            return false;
        };
        // A hidden Classic workspace is laid out when it is shown; until
        // then its windows' promised sizes are stale and a retile would not
        // touch them.
        if self.spatial.engine.projection() != Some(crate::config::WorkspaceProjection::Scroll)
            && layouts.active_workspace(&output) != workspace
        {
            return false;
        }
        let Some(area) = self
            .output_by_name(&output)
            .and_then(|output| self.output_tiling_area(&output))
        else {
            return false;
        };
        let gap = self.gaps_for(&output, workspace);
        let present = self.tile_presentation(&output, workspace);
        let refusal = MinimumRefusal {
            output: &output,
            workspace,
            area,
            gap,
            surface,
            minimum,
            actual,
            promised,
            width_at_min,
            height_at_min,
            present: &present,
        };
        let changed = self
            .spatial
            .workspaces
            .layout
            .make_room_for_minimum(&refusal);
        if changed {
            self.retile();
        }
        changed
    }

    /// The trim retile applies to each tile of one workspace, so shortfall
    /// is judged on the rectangle a client is actually configured to:
    /// fullscreen tiles are skipped, pseudo-tiles scaled, the active tab of
    /// a group loses its outside tab band.
    #[allow(clippy::mutable_key_type)]
    fn tile_presentation(
        &self,
        output: &str,
        workspace: u32,
    ) -> impl Fn(&WlSurface, Rectangle<i32, Logical>) -> Option<Rectangle<i32, Logical>> {
        let probe = Rectangle::new((0, 0).into(), (1 << 16, 1 << 16).into());
        let mut trims = HashMap::new();
        for window in self.spatial.workspaces.layout.windows_in(output, workspace) {
            let Some(surface) = window.toplevel().map(|t| t.wl_surface().clone()) else {
                continue;
            };
            let trim = if self.fullscreen.contains_key(&surface) {
                Trim::Fullscreen
            } else if self.spatial.workspaces.pseudo_tiled.contains(&surface) {
                Trim::Pseudo
            } else if self.group_tab_reserve(&surface, probe) != probe {
                Trim::Tabbed
            } else {
                continue;
            };
            trims.insert(surface, trim);
        }
        let tabs = self.config.tabs.clone();
        let pseudo_scale = self.config.pseudo_tile_scale;
        move |surface, rect| match trims.get(surface) {
            None => Some(rect),
            Some(Trim::Fullscreen) => None,
            Some(Trim::Pseudo) => Some(crate::layout::scale_centered(rect, pseudo_scale)),
            Some(Trim::Tabbed) => Some(tabs.reserve(rect)),
        }
    }
}
