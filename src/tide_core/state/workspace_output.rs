use smithay::{
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle},
};

use crate::config::WorkspaceRef;

use super::{clamp_rect_visible, Tide};

impl Tide {
    /// Finds the first connected output matching `selector` by exact connector
    /// name or (for physical outputs) `make model serial` description.
    pub(crate) fn output_matching_selector(&self, selector: &str) -> Option<Output> {
        self.space
            .outputs()
            .find(|output| self.output_matches_selector(output, selector))
            .cloned()
    }

    /// Connected output bound to `workspace` by `workspace_rule { output }`,
    /// or `None` when unbound or disconnected.
    pub(crate) fn workspace_rule_output(&self, workspace: u32) -> Option<Output> {
        let selector = self.config.resolve_workspace_rule(workspace).output?;
        self.output_matching_selector(&selector)
    }

    /// Output a window rule places a new window on: its own `output` when
    /// that is available, else the output its `workspace = N` is bound to by
    /// `workspace_rule { output }` (never under Ocean, which has no workspaces).
    pub(crate) fn rule_output_or_workspace(
        &self,
        output: Option<&str>,
        workspace: Option<u32>,
    ) -> Option<Output> {
        output
            .and_then(|name| self.initial_rule_output(name))
            .or_else(|| {
                let ocean =
                    self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean;
                workspace
                    .filter(|_| !ocean)
                    .and_then(|ws| self.workspace_rule_output(ws))
            })
    }

    /// `Action::SwitchWorkspace` for Classic/Scroll: honors
    /// `workspace_rule { output }` when that output is connected, otherwise
    /// falls back to the focused output.
    pub(crate) fn switch_workspace_action(&mut self, target: WorkspaceRef) {
        let Some(workspace) = self.resolve_workspace_ref(&target) else {
            return;
        };
        // A `workspace_rule { output }` binding wins below. Otherwise:
        // Always the currently-focused/pointer output -- same
        // resolution order `primary_output` uses everywhere else --
        // so the keybind acts on whichever monitor you're actually
        // looking at, not some fixed one.
        let focused = self.primary_output();
        if let Some(bound) = self.workspace_rule_output(workspace) {
            let switching_monitors = focused.as_ref() != Some(&bound);
            let already_active = self
                .spatial
                .workspaces
                .layout
                .active_workspace(&bound.name())
                == workspace;
            self.spatial.workspaces.workspace_step_output = Some(bound.name());
            if switching_monitors && already_active {
                self.focus_monitor(&bound);
                return;
            }
            self.switch_workspace(&bound, workspace);
            if switching_monitors && !self.monitor_action_blocked() {
                self.warp_pointer_to_monitor(&bound);
            }
            return;
        }
        if let Some(output) = focused {
            self.switch_workspace(&output, workspace);
        }
    }

    /// `Action::MoveToWorkspace` for Classic/Scroll: moves the focused window
    /// onto `workspace_rule { output }` when connected, else keeps its output.
    pub(crate) fn move_to_workspace_action(&mut self, target: WorkspaceRef) {
        let Some(workspace) = self.resolve_workspace_ref(&target) else {
            return;
        };
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        if let Some(bound) = self.workspace_rule_output(workspace) {
            let current_output = self
                .spatial
                .workspaces
                .layout
                .output_of(&surface)
                .map(str::to_string)
                .or_else(|| {
                    self.spatial
                        .workspaces
                        .floating_workspace
                        .get(&surface)
                        .map(|tag| tag.output.clone())
                });
            if current_output.as_deref() != Some(bound.name().as_str()) {
                self.move_window_to_output_workspace(&surface, &bound, workspace);
                return;
            }
        }
        self.move_to_workspace(&surface, workspace);
    }

    /// `Action::MoveToWorkspaceFollow`: `move_to_workspace_action`, then
    /// reveal the moved window's workspace and keep it focused. When the move
    /// crossed to another monitor (`workspace_rule { output }`) the pointer
    /// comes along, as in `focus_monitor`, so focus-follows-mouse does not
    /// hand focus back to the monitor the window left.
    pub(crate) fn move_to_workspace_follow_action(&mut self, target: WorkspaceRef) {
        if self.resolve_workspace_ref(&target).is_none() {
            return;
        }
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        let before = self.primary_output();
        self.move_to_workspace_action(target);
        self.activate_toplevel(&surface);
        if let Some(after) = self
            .focused_output()
            .filter(|after| Some(after) != before.as_ref())
        {
            if !self.monitor_action_blocked() {
                self.warp_pointer_to_monitor(&after);
            }
            self.note_monitor_visit();
        }
    }

    /// Moves a single window across outputs into `(to, workspace)` when a
    /// `workspace_rule { output }` binds the target workspace to another monitor.
    fn move_window_to_output_workspace(
        &mut self,
        surface: &WlSurface,
        to: &Output,
        workspace: u32,
    ) {
        let to_name = to.name();
        let Some(to_geo) = self.space.output_geometry(to) else {
            return;
        };
        let to_bounds = self.output_tiling_area(to).unwrap_or(to_geo);
        let to_active = self.spatial.workspaces.layout.active_workspace(&to_name);

        if let Some(from_name) = self
            .spatial
            .workspaces
            .layout
            .output_of(surface)
            .map(str::to_string)
        {
            let from_active = self.spatial.workspaces.layout.active_workspace(&from_name);
            let current = self
                .spatial
                .workspaces
                .layout
                .workspace_of(surface)
                .unwrap_or(from_active);
            let Some(window) = self.spatial.workspaces.layout.window_of(surface) else {
                return;
            };
            self.retag_cross_output_overrides(surface, &from_name, &to_name, to_bounds);
            self.spatial.workspaces.layout.remove(surface);
            self.spatial
                .workspaces
                .layout
                .insert(&to_name, workspace, window.clone(), None);
            if let Some(idx) = self.group_of(surface) {
                self.groups[idx].output = to_name.clone();
                self.groups[idx].workspace = workspace;
                self.groups[idx].strip = None;
            }
            self.set_window_fractional_scale(&window, to);
            self.refresh_window_opacity_and_glass_for(surface);
            if current == from_active {
                self.space.unmap_elem(&window);
                self.retile();
                self.refocus_after_hide(&from_name);
            } else {
                self.retile();
            }
            self.refresh_ext_workspaces();
            self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged {
                surface: surface.clone(),
            });
            self.request_redraw();
            return;
        }

        if self.spatial.workspaces.pinned.contains(surface) {
            return;
        }
        let Some((from_name, current, window, live_rect)) = self
            .spatial
            .workspaces
            .floating_workspace
            .get(surface)
            .map(|tag| {
                let rect = if self.fullscreen.contains_key(surface)
                    || self.maximized.contains_key(surface)
                {
                    tag.rect
                } else {
                    self.space.element_geometry(&tag.window).unwrap_or(tag.rect)
                };
                (tag.output.clone(), tag.workspace, tag.window.clone(), rect)
            })
        else {
            return;
        };
        let from_active = self.spatial.workspaces.layout.active_workspace(&from_name);
        let from_origin = self
            .output_by_name(&from_name)
            .and_then(|o| self.space.output_geometry(&o))
            .map(|g| g.loc)
            .unwrap_or_else(|| (0, 0).into());
        let mut rect = live_rect;
        rect.loc = (
            rect.loc.x - from_origin.x + to_geo.loc.x,
            rect.loc.y - from_origin.y + to_geo.loc.y,
        )
            .into();
        rect = clamp_rect_visible(rect, to_bounds);
        self.retag_cross_output_overrides(surface, &from_name, &to_name, to_bounds);
        if let Some(tag) = self.spatial.workspaces.floating_workspace.get_mut(surface) {
            tag.output = to_name.clone();
            tag.workspace = workspace;
            tag.rect = rect;
        }
        self.set_window_fractional_scale(&window, to);
        self.refresh_window_opacity_and_glass_for(surface);
        if workspace == to_active {
            self.space.map_element(window, rect.loc, false);
            if self.fullscreen.contains_key(surface) || self.maximized.contains_key(surface) {
                self.retile();
            }
        } else {
            self.space.unmap_elem(&window);
        }
        if current == from_active {
            self.refocus_after_hide(&from_name);
        }
        self.refresh_ext_workspaces();
        self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged {
            surface: surface.clone(),
        });
        self.request_redraw();
    }

    pub(super) fn retag_cross_output_overrides(
        &mut self,
        surface: &WlSurface,
        from_name: &str,
        to_name: &str,
        to_bounds: Rectangle<i32, Logical>,
    ) {
        if self.fullscreen.contains_key(surface) {
            let existing = self
                .fullscreen
                .iter()
                .find(|(s, e)| *s != surface && e.output == to_name)
                .map(|(s, _)| s.clone());
            if let Some(owner) = existing {
                if let Some(toplevel) = self
                    .mapped_toplevel_window(&owner)
                    .and_then(|w| w.toplevel().cloned())
                {
                    self.do_unfullscreen(&toplevel);
                } else {
                    self.fullscreen.remove(&owner);
                }
            }
            if let Some(entry) = self.fullscreen.get_mut(surface) {
                entry.output = to_name.to_string();
                entry.restore_rect = entry
                    .restore_rect
                    .map(|rect| clamp_rect_visible(rect, to_bounds));
            }
        }
        if let Some(entry) = self.maximized.get_mut(surface) {
            entry.output = to_name.to_string();
            entry.restore_rect = clamp_rect_visible(entry.restore_rect, to_bounds);
        }
        if let Some(pin) = self.spatial.workspaces.output_pins.get_mut(surface) {
            if pin == from_name {
                *pin = to_name.to_string();
            }
        }
        self.physics.window_float_bodies.remove(surface);
        self.physics.window_viscosity.remove(surface);
        self.render.motion.window_move_animations.remove(surface);
    }
}
