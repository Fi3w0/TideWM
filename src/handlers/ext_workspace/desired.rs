//! The workspace list `ext-workspace-v1` advertises: Classic and Scroll
//! numbered workspaces, or Ocean's open app slots.

use super::sync::DesiredWorkspace;
use crate::Tide;

/// Longest workspace name sent to a client. Under Ocean the name is a
/// client-controlled window title.
const MAX_NAME_BYTES: usize = 256;

impl Tide {
    /// One entry per live output. Classic and Scroll advertise
    /// `advertised_workspaces`. Ocean has no workspaces, so it advertises
    /// its app slots, numbered from 1 in the order `jump_to_app_slot`
    /// counts them and named after the window title (then app id, then the
    /// number). The slot holding keyboard focus is the active one.
    pub(super) fn desired_ext_workspaces(&self) -> Vec<(String, Vec<DesiredWorkspace>)> {
        let ocean = self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean;
        self.space
            .outputs()
            .map(|output| output.name())
            .map(|name| {
                let workspaces = if ocean {
                    self.ocean_slot_workspaces(&name)
                } else {
                    self.classic_workspaces(&name)
                };
                (name, workspaces)
            })
            .collect()
    }

    fn classic_workspaces(&self, output: &str) -> Vec<DesiredWorkspace> {
        let active = self.spatial.workspaces.layout.active_workspace(output);
        self.advertised_workspaces(output)
            .into_iter()
            .map(|number| DesiredWorkspace {
                number,
                name: self
                    .workspace_name(output, number)
                    .map(str::to_string)
                    .unwrap_or_else(|| number.to_string()),
                active: number == active,
            })
            .collect()
    }

    fn ocean_slot_workspaces(&self, output: &str) -> Vec<DesiredWorkspace> {
        let focused = self.focused_window_surface();
        (1..)
            .map_while(|index| {
                let surface = self.spatial.ocean.app_slot_on_output(output, index)?;
                let (app_id, title) = self.toplevel_identity(surface);
                let name = [title, app_id]
                    .into_iter()
                    .flatten()
                    .find(|name| !name.is_empty())
                    .map(|name| truncate_name(&name))
                    .unwrap_or_else(|| index.to_string());
                Some(DesiredWorkspace {
                    number: index as u32,
                    name,
                    active: focused.as_ref() == Some(surface),
                })
            })
            .collect()
    }

    /// Tells the in-process listeners of one compositor event: Wave `on
    /// "event"` handlers, and `ext-workspace-v1` when Ocean's app slots may
    /// have changed. Classic and Scroll workspaces are refreshed by their own
    /// switch paths, so only Ocean listens for window events here.
    pub(crate) fn notify_event_listeners(&mut self, event: &crate::ipc::IpcEvent) {
        use crate::ipc::IpcEvent;
        self.run_lua_handlers(event);
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
            && matches!(
                event,
                IpcEvent::WindowOpened { .. }
                    | IpcEvent::WindowClosed { .. }
                    | IpcEvent::WindowChanged { .. }
                    | IpcEvent::FocusChanged { .. }
            )
        {
            self.refresh_ext_workspaces();
        }
    }
}

fn truncate_name(name: &str) -> String {
    let mut end = name.len().min(MAX_NAME_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_names_are_cut_on_a_char_boundary() {
        assert_eq!(truncate_name("short"), "short");
        let long = "é".repeat(MAX_NAME_BYTES);
        let cut = truncate_name(&long);
        assert!(cut.len() <= MAX_NAME_BYTES);
        assert!(cut.chars().all(|c| c == 'é'));
    }
}
