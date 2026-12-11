use crate::config::{Action, SpatialOwnership, WorkspaceRef};

use super::{is_scratchpad_workspace, Tide};

/// Cap on session-only runtime workspace name overrides so IPC calls cannot
/// grow the map without bound.
pub(crate) const MAX_WORKSPACE_NAME_OVERRIDES: usize = 256;

impl Tide {
    /// Deterministic configured default name for `workspace`, if any.
    pub(crate) fn config_workspace_name(&self, workspace: u32) -> Option<&str> {
        self.config
            .workspace_names
            .iter()
            .filter_map(|(name, number)| (*number == workspace).then_some(name.as_str()))
            .min()
    }

    fn config_workspace_name_count(&self, workspace: u32) -> usize {
        self.config
            .workspace_names
            .values()
            .filter(|number| **number == workspace)
            .count()
    }

    /// Effective display name of `(output, workspace)`: runtime override (or
    /// explicit unset) first, then config `workspace_name`.
    pub(crate) fn workspace_name(&self, output: &str, workspace: u32) -> Option<&str> {
        if let Some(override_name) = self
            .spatial
            .workspaces
            .workspace_name_overrides
            .get(&(output.to_string(), workspace))
        {
            return override_name.as_deref();
        }
        self.config_workspace_name(workspace)
    }

    /// Resolves a workspace name alias on `output`, checking runtime overrides
    /// first and falling back to config `workspace_name` unless overridden.
    pub(crate) fn resolve_workspace_name_on(
        &self,
        output: Option<&str>,
        name: &str,
    ) -> Option<u32> {
        if let Some(output) = output {
            if let Some(ws) = self
                .spatial
                .workspaces
                .workspace_name_overrides
                .iter()
                .find_map(|((o, ws), override_name)| {
                    (o == output && override_name.as_deref() == Some(name)).then_some(*ws)
                })
            {
                return Some(ws);
            }
            if let Some(&ws) = self.config.workspace_names.get(name) {
                if !self
                    .spatial
                    .workspaces
                    .workspace_name_overrides
                    .contains_key(&(output.to_string(), ws))
                {
                    return Some(ws);
                }
            }
            // Also resolve a name bound to another connected output via workspace_rule.
            if let Some(&ws) = self.config.workspace_names.get(name) {
                if let Some(bound) = self.workspace_rule_output(ws) {
                    let bound_name = bound.name();
                    if bound_name != output
                        && !self
                            .spatial
                            .workspaces
                            .workspace_name_overrides
                            .contains_key(&(bound_name, ws))
                    {
                        return Some(ws);
                    }
                }
            }
            return None;
        }
        self.config.workspace_names.get(name).copied()
    }

    /// Resolves a `WorkspaceRef` on `output`, warning on unknown names.
    pub(crate) fn resolve_workspace_ref_on(
        &self,
        output: Option<&str>,
        r: &WorkspaceRef,
    ) -> Option<u32> {
        match r {
            WorkspaceRef::Number(n) => Some(*n),
            WorkspaceRef::Name(name) => {
                let resolved = self.resolve_workspace_name_on(output, name);
                if resolved.is_none() {
                    tracing::warn!(name, "Unknown workspace name, ignoring");
                }
                resolved
            }
        }
    }

    /// Stores or clears a runtime name override, dropping entries that match
    /// the config default so the map stays compact.
    pub(super) fn write_workspace_name_override(
        &mut self,
        output: &str,
        workspace: u32,
        name: Option<String>,
    ) -> Result<(), String> {
        let key = (output.to_string(), workspace);
        let matches_default = match &name {
            None => self.config_workspace_name_count(workspace) == 0,
            Some(name) => {
                self.config_workspace_name_count(workspace) == 1
                    && self.config_workspace_name(workspace) == Some(name.as_str())
            }
        };
        if matches_default {
            self.spatial
                .workspaces
                .workspace_name_overrides
                .remove(&key);
            return Ok(());
        }
        if !self
            .spatial
            .workspaces
            .workspace_name_overrides
            .contains_key(&key)
            && self.spatial.workspaces.workspace_name_overrides.len()
                >= MAX_WORKSPACE_NAME_OVERRIDES
        {
            return Err("workspace name limit reached".to_string());
        }
        self.spatial
            .workspaces
            .workspace_name_overrides
            .insert(key, name);
        Ok(())
    }

    /// Swaps the effective names of `ws_a` and `ws_b` on `output`.
    pub(super) fn swap_workspace_names(&mut self, output: &str, ws_a: u32, ws_b: u32) {
        let name_a = self.workspace_name(output, ws_a).map(str::to_string);
        let name_b = self.workspace_name(output, ws_b).map(str::to_string);
        let _ = self.write_workspace_name_override(output, ws_a, name_b);
        let _ = self.write_workspace_name_override(output, ws_b, name_a);
    }

    fn resolve_rename_target(&self, target: Option<&WorkspaceRef>) -> Option<(String, u32)> {
        let output = self.workspace_action_output()?;
        let output_name = output.name();
        let ws = match target {
            Some(r) => self.resolve_workspace_ref_on(Some(&output_name), r)?,
            None => self
                .spatial
                .workspaces
                .layout
                .active_workspace(&output_name),
        };
        Some((output_name, ws))
    }

    /// Session-only runtime rename of the focused (or targeted) workspace.
    pub(crate) fn set_workspace_name(
        &mut self,
        target: Option<&WorkspaceRef>,
        name: String,
    ) -> Result<(), String> {
        if self.spatial.engine.ownership() == SpatialOwnership::Ocean {
            return Err("Ocean has no workspaces".to_string());
        }
        if !crate::config::valid_workspace_name(&name) {
            return Err("invalid workspace name".to_string());
        }
        let Some((output_name, ws)) = self.resolve_rename_target(target) else {
            return Ok(());
        };
        if is_scratchpad_workspace(ws) {
            return Err("cannot rename a scratchpad workspace".to_string());
        }
        // Keep names unique on this output so `workspace:<name>` stays unambiguous.
        if let Some(other_ws) = self.resolve_workspace_name_on(Some(&output_name), &name) {
            if other_ws != ws {
                self.write_workspace_name_override(&output_name, other_ws, None)?;
            }
        }
        self.write_workspace_name_override(&output_name, ws, Some(name))?;
        let active = self
            .spatial
            .workspaces
            .layout
            .active_workspace(&output_name);
        self.refresh_ext_workspaces();
        self.emit_ipc_event(crate::ipc::IpcEvent::WorkspaceChanged {
            output: output_name,
            from: active,
            to: active,
        });
        self.request_redraw();
        Ok(())
    }

    /// Clears the runtime or config name of the focused (or targeted) workspace
    /// for the rest of the session (config wins again on reload).
    pub(crate) fn unset_workspace_name(
        &mut self,
        target: Option<&WorkspaceRef>,
    ) -> Result<(), String> {
        if self.spatial.engine.ownership() == SpatialOwnership::Ocean {
            return Err("Ocean has no workspaces".to_string());
        }
        let Some((output_name, ws)) = self.resolve_rename_target(target) else {
            return Ok(());
        };
        if is_scratchpad_workspace(ws) {
            return Err("cannot rename a scratchpad workspace".to_string());
        }
        self.write_workspace_name_override(&output_name, ws, None)?;
        let active = self
            .spatial
            .workspaces
            .layout
            .active_workspace(&output_name);
        self.refresh_ext_workspaces();
        self.emit_ipc_event(crate::ipc::IpcEvent::WorkspaceChanged {
            output: output_name,
            from: active,
            to: active,
        });
        self.request_redraw();
        Ok(())
    }

    /// Config reload: runtime renames are session-only, so the config
    /// `workspace_name` wins again; then re-advertises the workspaces.
    pub(crate) fn reset_workspace_names_and_refresh(&mut self) {
        self.spatial.workspaces.workspace_name_overrides.clear();
        self.refresh_ext_workspaces();
    }

    /// Prunes per-output workspace bookkeeping when an output disconnects.
    pub(crate) fn prune_workspace_output(&mut self, output_name: &str) {
        self.spatial
            .workspaces
            .layout
            .clear_active_workspace(output_name);
        self.spatial
            .workspaces
            .workspace_created_empty_fired
            .retain(|(o, _)| o != output_name);
        self.spatial
            .workspaces
            .workspace_name_overrides
            .retain(|(o, _), _| o != output_name);
    }

    /// IPC pre-validation for workspace rename/reorder actions and named refs.
    pub(crate) fn validate_workspace_ipc_action(&self, action: &Action) -> Option<String> {
        let ocean = self.spatial.engine.ownership() == SpatialOwnership::Ocean;
        match action {
            Action::SetWorkspaceName { .. }
            | Action::UnsetWorkspaceName { .. }
            | Action::MoveWorkspaceUp
            | Action::MoveWorkspaceDown
            | Action::MoveWorkspaceToIndex(_)
                if ocean =>
            {
                return Some("Ocean has no workspaces".to_string());
            }
            _ => {}
        }
        if ocean {
            return None;
        }
        match action {
            Action::SetWorkspaceName { workspace, name } => {
                if !crate::config::valid_workspace_name(name) {
                    return Some("invalid workspace name".to_string());
                }
                let output = self.workspace_action_output().map(|o| o.name());
                let ws = match workspace {
                    Some(WorkspaceRef::Name(ref_name)) => {
                        match self.resolve_workspace_name_on(output.as_deref(), ref_name) {
                            Some(n) => n,
                            None => return Some(format!("unknown workspace name: {ref_name}")),
                        }
                    }
                    Some(WorkspaceRef::Number(n)) => *n,
                    None => output
                        .as_deref()
                        .map(|o| self.spatial.workspaces.layout.active_workspace(o))
                        .unwrap_or(1),
                };
                if is_scratchpad_workspace(ws) {
                    return Some("cannot rename a scratchpad workspace".to_string());
                }
                if let Some(output_name) = output {
                    let key = (output_name, ws);
                    let overrides = &self.spatial.workspaces.workspace_name_overrides;
                    if !overrides.contains_key(&key)
                        && overrides.len() >= MAX_WORKSPACE_NAME_OVERRIDES
                    {
                        return Some("workspace name limit reached".to_string());
                    }
                }
                None
            }
            Action::UnsetWorkspaceName { workspace } => {
                let output = self.workspace_action_output().map(|o| o.name());
                let ws = match workspace {
                    Some(WorkspaceRef::Name(ref_name)) => {
                        match self.resolve_workspace_name_on(output.as_deref(), ref_name) {
                            Some(n) => n,
                            None => return Some(format!("unknown workspace name: {ref_name}")),
                        }
                    }
                    Some(WorkspaceRef::Number(n)) => *n,
                    None => output
                        .as_deref()
                        .map(|o| self.spatial.workspaces.layout.active_workspace(o))
                        .unwrap_or(1),
                };
                if is_scratchpad_workspace(ws) {
                    return Some("cannot rename a scratchpad workspace".to_string());
                }
                None
            }
            Action::MoveWorkspaceUp | Action::MoveWorkspaceDown => {
                if let Some(output) = self.workspace_action_output() {
                    let current = self
                        .spatial
                        .workspaces
                        .layout
                        .active_workspace(&output.name());
                    if is_scratchpad_workspace(current) {
                        return Some("cannot reorder a scratchpad workspace".to_string());
                    }
                }
                None
            }
            Action::MoveWorkspaceToIndex(target) => {
                if is_scratchpad_workspace(*target) {
                    return Some("invalid workspace index".to_string());
                }
                if let Some(output) = self.workspace_action_output() {
                    let current = self
                        .spatial
                        .workspaces
                        .layout
                        .active_workspace(&output.name());
                    if is_scratchpad_workspace(current) {
                        return Some("cannot reorder a scratchpad workspace".to_string());
                    }
                }
                None
            }
            _ => None,
        }
    }
}
