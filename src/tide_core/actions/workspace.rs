//! Workspace, layout-switch and virtual-output actions.

use std::time::Duration;

use smithay::input::keyboard::Layout;

use crate::{
    config::{LayoutSwitch, WorkspaceRef},
    state::Tide,
};

impl Tide {
    /// Switches workspaces, or jumps to an Ocean app-slot / bookmark.
    pub(super) fn run_switch_workspace(&mut self, workspace: WorkspaceRef) {
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            let Some(output) = self.primary_output() else {
                return;
            };
            match workspace {
                // Numbered keys are app-slots ("like focus but
                // faster"), not bookmark jumps -- see
                // `jump_to_app_slot`. A named ref (nothing binds
                // one by default, but nothing stops a custom
                // config from doing so) keeps the old bookmark
                // behavior, since app-slots are inherently numbered.
                crate::config::WorkspaceRef::Number(number) => {
                    self.jump_to_app_slot(&output, number as usize);
                }
                crate::config::WorkspaceRef::Name(name) => {
                    if self.spatial.ocean.animate_to_bookmark(
                        &output.name(),
                        &name,
                        Duration::from_millis(self.config.ocean.camera_animation_ms),
                        self.config.ocean.camera_sway,
                    ) {
                        self.request_redraw();
                    } else {
                        tracing::warn!(bookmark = %name, "Ocean bookmark not found");
                    }
                }
            }
            return;
        }
        self.switch_workspace_action(workspace);
    }

    /// Switches to a workspace (or Ocean app-slot) on the named output.
    pub(super) fn run_switch_workspace_on(&mut self, name: String, workspace: WorkspaceRef) {
        let Some(output) = self.output_by_name(&name) else {
            tracing::warn!(output = %name, "workspace-on: no such output");
            return;
        };
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            // Same app-slot meaning `workspace:N` has under Ocean.
            if let crate::config::WorkspaceRef::Number(number) = workspace {
                self.jump_to_app_slot(&output, number as usize);
            }
            return;
        }
        let Some(workspace) = self.resolve_workspace_ref_on(Some(&name), &workspace) else {
            return;
        };
        self.switch_workspace(&output, workspace);
    }

    /// Moves the focused window to another workspace (no-op under Ocean).
    pub(super) fn run_move_to_workspace(&mut self, workspace: WorkspaceRef) {
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            tracing::warn!(
                ?workspace,
                "move-to-workspace has no Ocean meaning; window dredge belongs to S4"
            );
            return;
        }
        self.move_to_workspace_action(workspace);
    }

    /// `move-to-workspace-follow`: moves the focused window like
    /// `move-to-workspace`, then reveals its workspace and keeps it focused.
    /// The switch is immediate, as `focus-window` does it.
    pub(super) fn run_move_to_workspace_follow(&mut self, workspace: WorkspaceRef) {
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            tracing::warn!(
                ?workspace,
                "move-to-workspace-follow has no Ocean meaning; window dredge belongs to S4"
            );
            return;
        }
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        if self.resolve_workspace_ref(&workspace).is_none() {
            return;
        }
        self.move_to_workspace_action(workspace);
        self.activate_toplevel(&surface);
    }

    /// Swaps the active workspace on the primary output with another named output.
    pub(super) fn run_swap_workspaces_with_output(&mut self, name: String) {
        let Some(this_output) = self.primary_output() else {
            return;
        };
        let Some(other_output) = self.output_by_name(&name) else {
            tracing::warn!(output = %name, "swap-workspaces: no such output");
            return;
        };
        self.swap_workspaces(&this_output, &other_output);
    }

    /// Switches the active XKB keyboard layout by direction, index, or name/code.
    pub(super) fn run_switch_layout(&mut self, target: LayoutSwitch) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let codes = self.keyboard_layout_codes();
        keyboard.with_xkb_state(self, |mut context| match &target {
            LayoutSwitch::Next => context.cycle_next_layout(),
            LayoutSwitch::Previous => context.cycle_prev_layout(),
            LayoutSwitch::Index(index) => {
                let count = context.xkb().lock().unwrap().layouts().count();
                if (*index as usize) < count {
                    context.set_layout(Layout(*index));
                } else {
                    tracing::warn!(
                        index,
                        count,
                        "switch-layout: index is out of range, ignoring"
                    );
                }
            }
            LayoutSwitch::Name(name) => {
                let needle = name.to_ascii_lowercase();
                let found = {
                    let xkb = context.xkb().lock().unwrap();
                    xkb.layouts()
                        .find(|layout| xkb.layout_name(*layout).to_ascii_lowercase() == needle)
                        .map(|layout| layout.0)
                }
                .or_else(|| {
                    codes
                        .iter()
                        .position(|code| *code == *name || *code == needle)
                        .map(|index| index as u32)
                });
                match found {
                    Some(index) => context.set_layout(Layout(index)),
                    None => tracing::warn!(
                        %name,
                        "switch-layout: no layout with that code or name, ignoring"
                    ),
                }
            }
        });
        self.notify_keyboard_layout_changed();
    }

    /// Creates a runtime virtual output with the given dimensions and refresh rate.
    pub(super) fn run_create_virtual_output(
        &mut self,
        name: Option<String>,
        width: i32,
        height: i32,
        refresh_mhz: Option<u32>,
    ) {
        if let Err(error) = self.create_virtual_output(
            name,
            (width, height),
            refresh_mhz,
            crate::state::VirtualOutputOrigin::Runtime,
        ) {
            tracing::warn!(%error, "Could not create virtual output");
        }
    }
}
