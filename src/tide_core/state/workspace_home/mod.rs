//! Tide integration for workspace home-output memory.

use smithay::{
    desktop::Window,
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point},
};

use crate::{config::SpatialOwnership, workspace_home::OutputIdentity};

use super::{output_heads::output_serial, Tide};

mod recall;
pub(in crate::tide_core::state) mod slots;

impl Tide {
    /// Identity of a connected output for workspace-home matching.
    /// Virtual outputs match by connector name only; physical outputs carry
    /// their make, model, and EDID serial when known.
    pub(crate) fn output_identity(&self, output: &Output) -> OutputIdentity {
        let name = output.name();
        if self.is_virtual_output(output) {
            return OutputIdentity::connector_only(&name);
        }
        let physical = output.physical_properties();
        let serial = output_serial(output);
        OutputIdentity::new(&name, &physical.make, &physical.model, serial.as_deref())
    }

    /// Remembers a departing monitor's identity and active workspace so it can
    /// restore its view when it reconnects.
    pub(crate) fn note_output_departing(&mut self, output: &Output) {
        // Ocean homes are design-pending; only Workspaces ownership tracks departure views.
        if self.spatial.engine.ownership() != SpatialOwnership::Workspaces {
            return;
        }
        let identity = self.output_identity(output);
        let view = self
            .spatial
            .workspaces
            .layout
            .active_workspace(&output.name());
        self.spatial
            .workspaces
            .homes
            .record_departure(identity, view);
    }

    /// Home connector name for `(output, workspace)` when any resident of that
    /// slot is displaced from another monitor, for IPC and `tidectl`.
    pub(crate) fn workspace_home_connector(&self, output: &str, workspace: u32) -> Option<String> {
        self.workspace_residents(output, workspace)
            .into_iter()
            .find_map(|(surface, _)| {
                self.spatial
                    .workspaces
                    .homes
                    .home_of(&surface)
                    .map(|identity| identity.connector.clone())
            })
    }

    /// Drops home memory for `surfaces` after an explicit user move or swap so
    /// their new output becomes their home.
    pub(crate) fn forget_workspace_home(&mut self, surfaces: &[WlSurface]) {
        self.spatial.workspaces.homes.forget(surfaces);
    }

    /// Records a workspace displaced onto `fallback`, noting `fallback`'s
    /// active workspace the first time displaced content lands on it.
    pub(crate) fn displace_workspace(
        &mut self,
        home: OutputIdentity,
        number: u32,
        members: Vec<WlSurface>,
        fallback: &str,
    ) {
        if members.is_empty() {
            return;
        }
        let fallback_view = self.spatial.workspaces.layout.active_workspace(fallback);
        self.spatial
            .workspaces
            .homes
            .note_fallback_view(fallback, fallback_view);
        self.spatial
            .workspaces
            .homes
            .displace(home, number, members);
    }

    /// Updates `output_name`'s active workspace without moving focus or
    /// warping the pointer. Always maps `workspace`'s non-pinned floaters so
    /// newly returned floaters become visible even when the slot number did
    /// not change.
    pub(super) fn set_workspace_view(&mut self, output_name: &str, workspace: u32) {
        let current = self.spatial.workspaces.layout.active_workspace(output_name);
        if current != workspace {
            for window in self
                .spatial
                .workspaces
                .layout
                .windows_in(output_name, current)
            {
                self.space.unmap_elem(&window);
            }
            let outgoing_floating: Vec<(WlSurface, Window)> = self
                .spatial
                .workspaces
                .floating_workspace
                .iter()
                .filter(|(s, tag)| {
                    tag.output == output_name
                        && tag.workspace == current
                        && !self.spatial.workspaces.pinned.contains(*s)
                })
                .map(|(s, tag)| (s.clone(), tag.window.clone()))
                .collect();
            for (surface, window) in outgoing_floating {
                let rect = (!self.fullscreen.contains_key(&surface)
                    && !self.maximized.contains_key(&surface))
                .then(|| self.space.element_geometry(&window))
                .flatten();
                if let (Some(rect), Some(tag)) = (
                    rect,
                    self.spatial.workspaces.floating_workspace.get_mut(&surface),
                ) {
                    tag.rect = rect;
                }
                self.space.unmap_elem(&window);
            }
            let ws = &mut self.spatial.workspaces;
            ws.layout.set_active_workspace(output_name, workspace);
            ws.workspace_previous
                .insert(output_name.to_string(), current);
        }

        let incoming_floating: Vec<(Window, Point<i32, Logical>)> = self
            .spatial
            .workspaces
            .floating_workspace
            .iter()
            .filter(|(s, tag)| {
                tag.output == output_name
                    && tag.workspace == workspace
                    && !self.spatial.workspaces.pinned.contains(*s)
            })
            .map(|(_, tag)| (tag.window.clone(), tag.rect.loc))
            .collect();
        for (window, loc) in incoming_floating {
            self.space.map_element(window, loc, false);
        }

        if current != workspace {
            self.emit_ipc_event(crate::ipc::IpcEvent::WorkspaceChanged {
                output: output_name.to_string(),
                from: current,
                to: workspace,
            });
        }
    }
}
