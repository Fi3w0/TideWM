//! Workspace slot occupancy, residents, transfer slot selection and output matching.

use smithay::{
    desktop::Window, output::Output, reexports::wayland_server::protocol::wl_surface::WlSurface,
};

use super::super::{is_scratchpad_workspace, output_heads::output_serial, Tide};

/// Transfer rule: keep the number if vacant, otherwise choose the lowest free
/// normal slot. Work is bounded by residents, not the ID range.
pub(crate) fn workspace_transfer_slot(preferred: u32, mut occupied: Vec<u32>) -> Option<u32> {
    if is_scratchpad_workspace(preferred) {
        return None;
    }
    occupied.retain(|workspace| !is_scratchpad_workspace(*workspace));
    if !occupied.contains(&preferred) {
        return Some(preferred);
    }
    occupied.sort_unstable();
    occupied.dedup();
    let mut next = 1_u32;
    for workspace in occupied {
        if workspace > next {
            break;
        }
        if workspace == next {
            next = next.checked_add(1)?;
        }
    }
    (!is_scratchpad_workspace(next)).then_some(next)
}

impl Tide {
    /// Normal and scratchpad workspace numbers on `output` holding tiled,
    /// non-pinned floating, Depth Deck, or tab-group residents.
    pub(crate) fn occupied_workspaces(&self, output: &str) -> Vec<u32> {
        let mut occupied: Vec<u32> = self
            .spatial
            .workspaces
            .layout
            .populated_workspaces()
            .into_iter()
            .filter(|(name, _)| name == output)
            .map(|(_, workspace)| workspace)
            .collect();
        occupied.extend(
            self.spatial
                .workspaces
                .floating_workspace
                .iter()
                .filter(|(surface, tag)| {
                    tag.output == output && !self.spatial.workspaces.pinned.contains(*surface)
                })
                .map(|(_, tag)| tag.workspace),
        );
        occupied.extend(
            self.spatial
                .workspaces
                .classic_depth
                .occupied_workspaces(output),
        );
        occupied.extend(
            self.groups
                .iter()
                .filter(|group| group.output == output)
                .map(|group| group.workspace),
        );
        occupied
    }

    /// Every resident of `(output, workspace)`: tiles, non-pinned floaters,
    /// Depth Deck entries, and parked tab-group members.
    pub(crate) fn workspace_residents(
        &self,
        output: &str,
        workspace: u32,
    ) -> Vec<(WlSurface, Window)> {
        let mut residents: Vec<(WlSurface, Window)> = self
            .spatial
            .workspaces
            .layout
            .windows_in(output, workspace)
            .into_iter()
            .filter_map(|window| Some((window.toplevel()?.wl_surface().clone(), window)))
            .collect();
        residents.extend(
            self.spatial
                .workspaces
                .floating_workspace
                .iter()
                .filter(|(surface, tag)| {
                    tag.output == output
                        && tag.workspace == workspace
                        && !self.spatial.workspaces.pinned.contains(*surface)
                })
                .map(|(surface, tag)| (surface.clone(), tag.window.clone())),
        );
        residents.extend(
            self.spatial
                .workspaces
                .classic_depth
                .entries_for(output, workspace)
                .map(|entry| (entry.surface.clone(), entry.window.clone())),
        );
        for group in self
            .groups
            .iter()
            .filter(|group| group.output == output && group.workspace == workspace)
        {
            residents.extend(group.members.iter().filter_map(|member| {
                member
                    .parked_window
                    .clone()
                    .map(|window| (member.surface.clone(), window))
            }));
        }
        residents
    }

    /// Tiled plus floating window count for `(output, workspace)` (IPC `workspaces`).
    pub(crate) fn workspace_window_count(&self, output: &str, workspace: u32) -> usize {
        let tiled = self
            .spatial
            .workspaces
            .layout
            .windows_in(output, workspace)
            .len();
        let floating = self
            .spatial
            .workspaces
            .floating_workspace
            .values()
            .filter(|tag| tag.output == output && tag.workspace == workspace)
            .count();
        tiled + floating
    }

    /// Whether `output` matches `selector` by exact connector name or (for
    /// physical outputs) `make model serial` description.
    pub(crate) fn output_matches_selector(&self, output: &Output, selector: &str) -> bool {
        let name = output.name();
        if self.is_virtual_output(output) {
            return name == selector;
        }
        let physical = output.physical_properties();
        let serial = output_serial(output);
        crate::config::output_selector_matches(
            selector,
            &name,
            &physical.make,
            &physical.model,
            serial.as_deref(),
        )
    }
}
