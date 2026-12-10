//! Spatial coordination shared by every engine: placement, floating, output ownership and moves.

mod engine_switch;
mod engine_switch_block;
pub(crate) use engine_switch_block::EngineSwitchBlock;
mod float_body;
mod floating;
mod floating_exact;
mod floating_place;
mod min_grow;
mod output_adopt;
mod output_migrate;
mod output_move;
mod output_owner;
mod resize;
mod retile;
#[cfg(debug_assertions)]
mod retile_invariants;
mod retile_scroll;
mod snap;

use smithay::{desktop::Window, reexports::wayland_server::protocol::wl_surface::WlSurface};

use super::{CompositorGesture, Tide};

impl Tide {
    /// Gathers every fact `WindowRule::matches`/`matches_initial` need for
    /// one surface (identity, PID, XWayland-ness, current urgency, spawn-time
    /// identity, startup-window-ness) and folds the matching
    /// `rule { }` entries into one effective rule. The single
    /// chokepoint every other resolver in this file goes through, so a new
    /// match criterion only needs wiring here once instead of at each call
    /// site.
    pub(crate) fn resolve_window_rules_for(
        &self,
        surface: &WlSurface,
    ) -> crate::config::WindowRule {
        self.resolve_window_rules_on_workspace(surface, self.workspace_of_surface(surface))
    }

    // -- Spatial-engine migration (S6) -----------------------------------------

    pub(super) fn spatial_is_tiled(&self, surface: &WlSurface) -> bool {
        match self.spatial.engine.ownership() {
            crate::config::SpatialOwnership::Workspaces => {
                self.spatial.workspaces.layout.contains(surface)
            }
            crate::config::SpatialOwnership::Ocean => self.spatial.ocean.is_tiled(surface),
        }
    }

    pub(super) fn spatial_tiled_window(&self, surface: &WlSurface) -> Option<Window> {
        match self.spatial.engine.ownership() {
            crate::config::SpatialOwnership::Workspaces => {
                self.spatial.workspaces.layout.window_of(surface)
            }
            crate::config::SpatialOwnership::Ocean => self.spatial.ocean.window(surface),
        }
    }

    pub(super) fn spatial_tiles_share_owner(&self, first: &WlSurface, second: &WlSurface) -> bool {
        match self.spatial.engine.ownership() {
            crate::config::SpatialOwnership::Workspaces => {
                self.spatial.workspaces.layout.output_of(first)
                    == self.spatial.workspaces.layout.output_of(second)
                    && self.spatial.workspaces.layout.workspace_of(first)
                        == self.spatial.workspaces.layout.workspace_of(second)
            }
            crate::config::SpatialOwnership::Ocean => {
                self.spatial.ocean.tiled_same_reef(first, second)
            }
        }
    }

    pub(super) fn allocate_ui_node_id(&mut self) -> u64 {
        let id = self.next_ui_node_id;
        self.next_ui_node_id = self.next_ui_node_id.wrapping_add(1).max(1_000);
        id
    }

    /// Looks up protocol-mapped windows without depending on current visibility.
    pub(crate) fn window_surface_by_id(&self, id: u64) -> Option<WlSurface> {
        self.foreign_toplevel_numeric_ids
            .iter()
            .find(|(surface, candidate)| {
                **candidate == id && self.mapped_toplevel_window(surface).is_some()
            })
            .map(|(surface, _)| surface.clone())
    }

    /// Invalidates every compositor-owned texture whose pixels include this
    /// toplevel's title. Called only when the authoritative xdg-shell title
    /// differs from the value already announced to foreign-toplevel clients.
    pub(crate) fn invalidate_window_title_ui(&mut self, surface: &WlSurface) {
        for group in &mut self.groups {
            if group
                .members
                .iter()
                .any(|member| &member.surface == surface)
            {
                group.strip = None;
            }
        }
    }
}
