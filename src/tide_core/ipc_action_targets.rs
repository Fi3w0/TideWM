//! IPC pre-checks for actions that name a target the compositor cannot find.

use crate::{config, state::Tide};

/// A named target the action would silently ignore: a workspace name with no
/// `workspace_names` entry, an Ocean bookmark that does not exist, or a mode
/// with no `mode { }` block. Keybinds keep logging and ignoring these; IPC
/// callers get an error instead of a false `ok`. Checked when the action
/// runs, so earlier actions in a batch have already taken effect.
/// The workspace rename and reorder actions are refused under Ocean here too.
pub(super) fn unresolved_action_target(state: &Tide, action: &config::Action) -> Option<String> {
    use config::{Action, WorkspaceRef};
    if let Some(err) = state.validate_workspace_ipc_action(action) {
        return Some(err);
    }
    let ocean = state.spatial.engine.ownership() == config::SpatialOwnership::Ocean;
    let workspace_lookup = match action {
        Action::MoveToWorkspaceFollow(_) if ocean => {
            return Some("Ocean has no workspaces".to_string())
        }
        Action::SwitchWorkspace(WorkspaceRef::Name(name)) if ocean => {
            return (!state.spatial.ocean.has_bookmark(name))
                .then(|| format!("unknown Ocean bookmark: {name}"));
        }
        // Outside the switch, Ocean gives workspace targets no meaning and
        // the engine reports that itself.
        _ if ocean => None,
        Action::SwitchWorkspaceOn(output, WorkspaceRef::Name(name)) => {
            Some((Some(output.clone()), name.as_str()))
        }
        Action::SwitchWorkspace(WorkspaceRef::Name(name))
        | Action::MoveToWorkspace(WorkspaceRef::Name(name))
        | Action::MoveToWorkspaceFollow(WorkspaceRef::Name(name))
        | Action::MoveColumnToWorkspace(WorkspaceRef::Name(name)) => {
            Some((state.primary_output().map(|o| o.name()), name.as_str()))
        }
        _ => None,
    };
    if let Some((output, name)) = workspace_lookup {
        return state
            .resolve_workspace_name_on(output.as_deref(), name)
            .is_none()
            .then(|| format!("unknown workspace name: {name}"));
    }
    match action {
        Action::EnterMode(name) if !state.config.modes.contains_key(name) => {
            Some(format!("unknown mode: {name}"))
        }
        Action::GlobalShortcut(target) => state.unknown_global_shortcut(target),
        Action::ToggleOutputShader(name) => state.output_shader_action_error(name.as_deref()),
        _ => None,
    }
}
