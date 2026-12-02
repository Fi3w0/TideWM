use smithay::{output::Output, reexports::wayland_server::protocol::wl_surface::WlSurface};

use crate::config::SpatialOwnership;

use super::{is_scratchpad_workspace, Tide};

impl Tide {
    /// Output targeted by workspace step/rename/reorder actions: follows a
    /// visible focused window, or reuses `workspace_step_output` on an empty
    /// workspace before falling back to `primary_output`.
    pub(super) fn workspace_action_output(&self) -> Option<Output> {
        if self.focused_window_surface().is_some() {
            self.primary_output()
        } else {
            self.spatial
                .workspaces
                .workspace_step_output
                .as_deref()
                .and_then(|name| self.output_by_name(name))
                .or_else(|| self.primary_output())
        }
    }

    /// `move-workspace-up` (`-1`) / `move-workspace-down` (`+1`).
    pub(crate) fn move_workspace_step(&mut self, delta: i32) {
        if delta == 0
            || self.spatial.engine.ownership() == SpatialOwnership::Ocean
            || self.monitor_action_blocked()
        {
            return;
        }
        let Some(output) = self.workspace_action_output() else {
            return;
        };
        let output_name = output.name();
        let current = self
            .spatial
            .workspaces
            .layout
            .active_workspace(&output_name);
        if is_scratchpad_workspace(current) {
            return;
        }
        let target = if delta < 0 {
            current.saturating_sub(delta.unsigned_abs()).max(1)
        } else {
            current.saturating_add(delta.unsigned_abs())
        };
        if target == current || is_scratchpad_workspace(target) {
            return;
        }
        self.swap_workspaces_on_output(&output, current, target);
    }

    /// `move-workspace-to-index <n>`.
    pub(crate) fn move_workspace_to_index(&mut self, target: u32) {
        if is_scratchpad_workspace(target)
            || self.spatial.engine.ownership() == SpatialOwnership::Ocean
            || self.monitor_action_blocked()
        {
            return;
        }
        let Some(output) = self.workspace_action_output() else {
            return;
        };
        let output_name = output.name();
        let current = self
            .spatial
            .workspaces
            .layout
            .active_workspace(&output_name);
        if is_scratchpad_workspace(current) || target == current {
            return;
        }
        self.swap_workspaces_on_output(&output, current, target);
    }

    /// Swaps `ws_a` (active) and `ws_b` on the same output: tiled trees,
    /// floating windows, parked Depth Deck entries, tab groups, swallowed
    /// windows, workspace names, per-workspace layout/Scroll state, and active
    /// workspace number move together.
    fn swap_workspaces_on_output(&mut self, output: &Output, ws_a: u32, ws_b: u32) {
        let output_name = output.name();
        self.close_depth_deck();
        self.render
            .motion
            .pending_workspace_transitions
            .remove(&output_name);
        self.render
            .motion
            .workspace_transitions
            .remove(&output_name);
        self.render.motion.workspace_glides.remove(&output_name);
        self.render.motion.depth_transitions.remove(&output_name);
        self.render
            .motion
            .workspace_scroll_cameras
            .remove(&output_name);
        self.render.motion.swim_cameras.remove(&output_name);

        let mut affected: Vec<WlSurface> = self
            .spatial
            .workspaces
            .layout
            .windows_in(&output_name, ws_a)
            .into_iter()
            .chain(
                self.spatial
                    .workspaces
                    .layout
                    .windows_in(&output_name, ws_b),
            )
            .filter_map(|w| w.toplevel().map(|t| t.wl_surface().clone()))
            .collect();
        affected.extend(
            self.spatial
                .workspaces
                .floating_workspace
                .iter()
                .filter(|(surface, tag)| {
                    tag.output == output_name
                        && (tag.workspace == ws_a || tag.workspace == ws_b)
                        && !self.spatial.workspaces.pinned.contains(*surface)
                })
                .map(|(surface, _)| surface.clone()),
        );
        affected.extend(
            self.spatial
                .workspaces
                .classic_depth
                .entries_for(&output_name, ws_a)
                .chain(
                    self.spatial
                        .workspaces
                        .classic_depth
                        .entries_for(&output_name, ws_b),
                )
                .map(|entry| entry.surface.clone()),
        );
        for group in &self.groups {
            if group.output == output_name && (group.workspace == ws_a || group.workspace == ws_b) {
                for member in &group.members {
                    if !affected.contains(&member.surface) {
                        affected.push(member.surface.clone());
                    }
                }
            }
        }

        self.spatial
            .workspaces
            .layout
            .swap_workspaces_on_output(&output_name, ws_a, ws_b);
        self.spatial.workspaces.classic_depth.swap_workspaces(
            &output_name,
            ws_a,
            &output_name,
            ws_b,
        );

        for (surface, tag) in &mut self.spatial.workspaces.floating_workspace {
            if tag.output != output_name || self.spatial.workspaces.pinned.contains(surface) {
                continue;
            }
            if tag.workspace == ws_a {
                tag.workspace = ws_b;
            } else if tag.workspace == ws_b {
                tag.workspace = ws_a;
            }
        }
        for group in &mut self.groups {
            if group.output != output_name {
                continue;
            }
            if group.workspace == ws_a {
                group.workspace = ws_b;
                group.strip = None;
            } else if group.workspace == ws_b {
                group.workspace = ws_a;
                group.strip = None;
            }
        }
        for swallowed in self.swallowed.values_mut() {
            if swallowed.output != output_name {
                continue;
            }
            if swallowed.workspace == ws_a {
                swallowed.workspace = ws_b;
            } else if swallowed.workspace == ws_b {
                swallowed.workspace = ws_a;
            }
        }

        let fired_a = self
            .spatial
            .workspaces
            .workspace_created_empty_fired
            .remove(&(output_name.clone(), ws_a));
        let fired_b = self
            .spatial
            .workspaces
            .workspace_created_empty_fired
            .remove(&(output_name.clone(), ws_b));
        if fired_b {
            self.spatial
                .workspaces
                .workspace_created_empty_fired
                .insert((output_name.clone(), ws_a));
        }
        if fired_a {
            self.spatial
                .workspaces
                .workspace_created_empty_fired
                .insert((output_name.clone(), ws_b));
        }

        for map in [
            &mut self.spatial.workspaces.workspace_previous,
            &mut self.spatial.workspaces.scratchpad_previous,
        ] {
            if let Some(prev) = map.get_mut(&output_name) {
                if *prev == ws_a {
                    *prev = ws_b;
                } else if *prev == ws_b {
                    *prev = ws_a;
                }
            }
        }

        self.swap_workspace_names(&output_name, ws_a, ws_b);
        self.spatial
            .workspaces
            .layout
            .set_active_workspace(&output_name, ws_b);
        self.spatial.workspaces.workspace_step_output = Some(output_name.clone());

        for surface in &affected {
            self.refresh_window_opacity_and_glass_for(surface);
        }
        self.retile();
        self.refresh_ext_workspaces();
        self.emit_ipc_event(crate::ipc::IpcEvent::WorkspaceChanged {
            output: output_name,
            from: ws_a,
            to: ws_b,
        });
        for surface in affected {
            self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
        }
        self.request_redraw();
    }
}
