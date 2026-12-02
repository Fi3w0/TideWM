use smithay::reexports::wayland_protocols::ext::workspace::v1::server::ext_workspace_handle_v1;
use smithay::reexports::wayland_server::DisplayHandle;

use super::{ExtWorkspaceState, TrackedGroup, TrackedWorkspace};

pub struct DesiredWorkspace {
    pub number: u32,
    pub name: String,
    pub active: bool,
}

impl ExtWorkspaceState {
    /// Diffs tracked groups/workspaces against `desired` -- one entry per
    /// live output, each carrying its workspace numbers and which one is
    /// active -- and pushes exactly the changes to every bound manager,
    /// finishing with one `done()` per manager if anything changed at all.
    /// Mirrors `WlrOutputManagementState::refresh`'s per-output diff shape,
    /// generalized one level for workspaces-within-a-group. Called from
    /// output add/remove, workspace switch, and config reload (see
    /// `Tide::refresh_ext_workspaces` below).
    /// Each entry also carries the workspace name, so a rename or reorder
    /// is pushed as a `name` update.
    pub fn refresh(&mut self, dh: &DisplayHandle, desired: &[(String, Vec<DesiredWorkspace>)]) {
        let mut changed = false;

        // Remove groups for outputs no longer live.
        let mut i = 0;
        while i < self.groups.len() {
            if desired
                .iter()
                .any(|(name, _)| *name == self.groups[i].output_name)
            {
                i += 1;
                continue;
            }
            changed = true;
            let group = self.groups.remove(i);
            for workspace in &group.workspaces {
                for (_, instance) in &workspace.instances {
                    instance.removed();
                }
            }
            for (_, instance) in &group.instances {
                instance.removed();
            }
        }

        // Add groups for newly live outputs; their workspaces are filled
        // in by the per-group loop below, which runs for every group
        // whether just-added or pre-existing.
        for (output_name, _) in desired {
            if self.groups.iter().any(|g| &g.output_name == output_name) {
                continue;
            }
            changed = true;
            let mut group = TrackedGroup {
                output_name: output_name.clone(),
                instances: Vec::new(),
                workspaces: Vec::new(),
            };
            for (client, manager) in &self.managers {
                if let Some(group_handle) = Self::create_group(dh, client, manager) {
                    group.instances.push((client.clone(), group_handle));
                }
            }
            self.groups.push(group);
        }

        // Diff workspaces within each surviving/new group.
        for (output_name, workspaces) in desired {
            let Some(group_idx) = self
                .groups
                .iter()
                .position(|g| &g.output_name == output_name)
            else {
                continue;
            };

            // Remove workspaces no longer present.
            let mut wi = 0;
            while wi < self.groups[group_idx].workspaces.len() {
                let number = self.groups[group_idx].workspaces[wi].number;
                if workspaces.iter().any(|w| w.number == number) {
                    wi += 1;
                    continue;
                }
                changed = true;
                let tracked = self.groups[group_idx].workspaces.remove(wi);
                for (client, instance) in &tracked.instances {
                    if let Some((_, group_instance)) = self.groups[group_idx]
                        .instances
                        .iter()
                        .find(|(c, _)| c == client)
                    {
                        group_instance.workspace_leave(instance);
                    }
                    instance.removed();
                }
            }

            // Add workspaces newly present.
            for ws in workspaces {
                if self.groups[group_idx]
                    .workspaces
                    .iter()
                    .any(|w| w.number == ws.number)
                {
                    continue;
                }
                changed = true;
                let mut tracked = TrackedWorkspace {
                    number: ws.number,
                    name: ws.name.clone(),
                    instances: Vec::new(),
                    active: ws.active,
                };
                let group_instances = self.groups[group_idx].instances.clone();
                for (client, group_instance) in &group_instances {
                    let Some((_, manager)) = self.managers.iter().find(|(c, _)| c == client) else {
                        continue;
                    };
                    if let Some(ws_handle) = Self::create_workspace(
                        dh,
                        client,
                        manager,
                        group_instance,
                        output_name,
                        ws.number,
                        &ws.name,
                        ws.active,
                    ) {
                        tracked.instances.push((client.clone(), ws_handle));
                    }
                }
                self.groups[group_idx].workspaces.push(tracked);
            }

            // Update the active bit on survivors whose state changed.
            // A changed name is pushed the same way.
            for ws in workspaces {
                let Some(tracked) = self.groups[group_idx]
                    .workspaces
                    .iter_mut()
                    .find(|w| w.number == ws.number)
                else {
                    continue;
                };
                if tracked.name != ws.name {
                    changed = true;
                    tracked.name = ws.name.clone();
                    for (_, instance) in &tracked.instances {
                        instance.name(ws.name.clone());
                    }
                }
                if tracked.active != ws.active {
                    changed = true;
                    tracked.active = ws.active;
                    for (_, instance) in &tracked.instances {
                        instance.state(if ws.active {
                            ext_workspace_handle_v1::State::Active
                        } else {
                            ext_workspace_handle_v1::State::empty()
                        });
                    }
                }
            }
        }

        if changed {
            for (_, manager) in &self.managers {
                manager.done();
            }
        }
    }
}
