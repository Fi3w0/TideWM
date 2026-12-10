//! Live engine switching and fullscreen ownership across engines.

use std::collections::HashSet;

use smithay::{
    desktop::Window,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle},
};

use super::super::Tide;

impl Tide {
    /// Translates live ownership between Classic workspaces and Ocean reefs.
    /// Shared window/protocol tags survive; pins change representation. State
    /// with no counterpart is dropped after restoring any parked windows.
    pub(crate) fn migrate_spatial_engine(&mut self, target: crate::config::SpatialEngine) -> bool {
        match self.try_migrate_spatial_engine(target) {
            Ok(()) => true,
            Err(block) => {
                tracing::warn!(?target, reason = %block.reason(), "cannot change spatial engine");
                false
            }
        }
    }

    /// [`Self::migrate_spatial_engine`] that says why it refused. Silent on
    /// refusal, so a caller that retries does not flood the log.
    pub(crate) fn try_migrate_spatial_engine(
        &mut self,
        target: crate::config::SpatialEngine,
    ) -> Result<(), super::EngineSwitchBlock> {
        if target == self.spatial.engine {
            // Asking for the running engine by hand answers a reload request
            // still waiting for another one.
            self.engine_retry = None;
            return Ok(());
        }
        if let Some(block) = self.engine_switch_blocker() {
            return Err(block);
        }
        self.close_ocean_overview_at_once();
        tracing::info!(
            from = ?self.spatial.engine,
            to = ?target,
            "migrating spatial engine"
        );
        // `Space` is a render/input cache, not the ownership model. Clear
        // every old-engine placement first so the new engine can rebuild only
        // what should be visible; Classic retile intentionally does not walk
        // inactive workspaces to unmap stale Ocean placements.
        let mapped: Vec<Window> = self.space.elements().cloned().collect();
        // Floating stacking order, topmost first. Classic keeps it only in
        // `Space` (bottom to top), which the unmap below throws away.
        let float_stack: Vec<WlSurface> =
            if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
                self.spatial.ocean.floating_front_to_back().to_vec()
            } else {
                mapped
                    .iter()
                    .rev()
                    .filter_map(|window| window.toplevel().map(|t| t.wl_surface().clone()))
                    .filter(|surface| {
                        self.spatial
                            .workspaces
                            .floating_workspace
                            .contains_key(surface)
                    })
                    .collect()
            };
        // `rule { on_workspace }` is a live match criterion feeding cached
        // opacity/glass, and this migration is the one place a window's
        // workspace-number-or-lack-thereof changes wholesale (Classic
        // numbers vs. Ocean's no-workspace-concept) -- re-resolve everything
        // that was visible going in once the migration lands below.
        let migrated_surfaces: Vec<WlSurface> = mapped
            .iter()
            .filter_map(|window| window.toplevel().map(|t| t.wl_surface().clone()))
            .collect();
        for window in mapped {
            self.space.unmap_elem(&window);
        }
        self.refresh_space();
        match (self.spatial.engine.ownership(), target.ownership()) {
            (crate::config::SpatialOwnership::Ocean, _) => self.migrate_ocean_to_classic(),
            (_, crate::config::SpatialOwnership::Ocean) => {
                // Ocean homes are design-pending; drop displaced workspace memory.
                self.spatial.workspaces.homes.clear();
                self.migrate_classic_to_ocean(&float_stack);
            }
            _ => {} // Classic and Scroll share durable workspace membership.
        }
        self.spatial.engine = target;
        self.render.motion.pending_workspace_transitions.clear();
        self.render.motion.workspace_transitions.clear();
        self.render.motion.workspace_glides.clear();
        self.render.motion.swim_cameras.clear();
        self.render.motion.workspace_scroll_cameras.clear();
        self.reconcile_fullscreen_owners();
        // Rebuild Space as the new engine's render/input cache.
        self.retile_with_viscosity(false, None);
        // Classic retile maps trees only; restore visible migrated floaters.
        if target.ownership() == crate::config::SpatialOwnership::Workspaces {
            let mut floating: Vec<(WlSurface, Rectangle<i32, Logical>, Window)> = self
                .spatial
                .workspaces
                .floating_workspace
                .iter()
                .map(|(surface, tag)| (surface.clone(), tag.rect, tag.window.clone()))
                .collect();
            // Each map raises, so map bottom first to keep the old stacking;
            // floaters with no known position go underneath.
            floating.sort_by_key(|(surface, _, _)| {
                match float_stack.iter().position(|s| s == surface) {
                    None => (false, std::cmp::Reverse(0)),
                    Some(index) => (true, std::cmp::Reverse(index)),
                }
            });
            for (surface, rect, window) in floating {
                let Some(tag) = self.spatial.workspaces.floating_workspace.get(&surface) else {
                    continue;
                };
                if self.spatial.workspaces.pinned.contains(&surface)
                    || self.spatial.workspaces.layout.active_workspace(&tag.output) == tag.workspace
                {
                    self.space.map_element(window.clone(), rect.loc, false);
                    if let Some(output) = self.output_by_name(&tag.output) {
                        self.set_window_fractional_scale(&window, &output);
                    }
                }
            }
        }
        for surface in &migrated_surfaces {
            self.refresh_window_opacity_and_glass_for(surface);
        }
        if let Some(focus) = self.input.window_focus.clone() {
            self.reveal_scroll_window_unless_panned(&focus);
        }
        self.sync_tide();
        self.refresh_ext_workspaces();
        self.emit_ipc_event(crate::ipc::IpcEvent::ConfigReloaded);
        self.request_redraw();
        // Any switch that lands answers a reload request still waiting.
        self.engine_retry = None;
        Ok(())
    }

    /// After a migration has given every window its new owner, pairs each
    /// fullscreen override with that owner's output. A migration moves whole
    /// trees: a dormant tree re-homed from a disconnected output, or a shared
    /// Ocean reef holding fullscreen tiles from two outputs, can land a
    /// fullscreen window on an output its entry does not name. An entry that
    /// already matches a live owner stays. A mismatched one moves to its
    /// owner when that output is live and free; otherwise the window leaves
    /// fullscreen, so each output keeps at most one fullscreen window.
    pub(super) fn reconcile_fullscreen_owners(&mut self) {
        let live: HashSet<String> = self
            .space
            .outputs()
            .filter(|output| self.space.output_geometry(output).is_some())
            .map(|output| output.name())
            .collect();
        let mut claimed = HashSet::new();
        let mut mismatched = Vec::new();
        let mut entries: Vec<(WlSurface, String)> = self
            .fullscreen
            .iter()
            .map(|(surface, entry)| (surface.clone(), entry.output.clone()))
            .collect();
        // Map order is arbitrary; keep the outcome stable across runs.
        entries.sort_by_key(|(surface, _)| {
            smithay::reexports::wayland_server::Resource::id(surface).protocol_id()
        });
        for (surface, output) in entries {
            let owner = self.owned_output_for_toplevel(&surface);
            let matches = owner.as_ref().is_none_or(|owner| owner == &output);
            if matches && live.contains(&output) && claimed.insert(output.clone()) {
                continue;
            }
            mismatched.push((surface, owner));
        }
        for (surface, owner) in mismatched {
            if let Some(owner) = owner.filter(|owner| live.contains(owner)) {
                if claimed.insert(owner.clone()) {
                    if let Some(entry) = self.fullscreen.get_mut(&surface) {
                        tracing::debug!(output = %owner, "fullscreen follows its migrated owner");
                        entry.output = owner;
                    }
                    continue;
                }
            }
            let Some(toplevel) = self
                .mapped_toplevel_window(&surface)
                .and_then(|window| window.toplevel().cloned())
            else {
                self.fullscreen.remove(&surface);
                continue;
            };
            tracing::debug!(
                "fullscreen window lost its output in the migration; leaving fullscreen"
            );
            let before = self.sizing_state(&surface);
            self.do_unfullscreen(&toplevel);
            self.emit_sizing_change(&surface, before);
        }
    }
}
