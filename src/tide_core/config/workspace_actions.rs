use super::{warnings, Action, WorkspaceRef, WorkspaceRule};

/// Byte-length cap for runtime workspace names, matching named scratchpads
/// and virtual output names.
pub(crate) const MAX_WORKSPACE_NAME_BYTES: usize = 64;

/// A runtime workspace name must be non-empty, within the byte cap, and free
/// of control characters.
pub(crate) fn valid_workspace_name(name: &str) -> bool {
    !name.is_empty()
        && !name.trim().is_empty()
        && name.len() <= MAX_WORKSPACE_NAME_BYTES
        && name.chars().all(|c| !c.is_control())
}

/// A named scratchpad is a permanent workspace slot, so its name is bounded.
pub(crate) fn valid_scratchpad_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.chars().all(|c| !c.is_control())
}

/// The `N` in `"workspace:N"`/`"move-to-workspace:N"` -- a plain number
/// parses as-is, anything else is deferred as a `workspace_name` alias to
/// resolve later (`Tide::resolve_workspace_ref`), since parsing here
/// has no `Config` to check a name against yet.
pub(super) fn parse_workspace_ref(n: &str) -> WorkspaceRef {
    match n.parse::<u32>() {
        Ok(n) => WorkspaceRef::Number(n),
        Err(_) => WorkspaceRef::Name(n.to_string()),
    }
}

/// Matches an output selector (`output { }` header or `workspace_rule { output }`)
/// against a monitor's connector name or `make model serial` description
/// (ASCII case-insensitive, missing serial read as `Unknown`).
pub fn output_selector_matches(
    selector: &str,
    connector: &str,
    make: &str,
    model: &str,
    serial: Option<&str>,
) -> bool {
    if selector == connector {
        return true;
    }
    selector.eq_ignore_ascii_case(&format!("{make} {model} {}", serial.unwrap_or("Unknown")))
}

pub(super) fn parse_workspace_action(action: &str) -> Option<Action> {
    if action == "move-workspace-up" {
        return Some(Action::MoveWorkspaceUp);
    }
    if action == "move-workspace-down" {
        return Some(Action::MoveWorkspaceDown);
    }
    if let Some(rest) = action
        .strip_prefix("move-workspace-to-index:")
        .or_else(|| action.strip_prefix("move-workspace-to-index "))
    {
        if !rest.chars().all(|c| !c.is_control()) {
            return None;
        }
        return rest
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|n| *n >= 1 && !crate::state::is_scratchpad_workspace(*n))
            .map(Action::MoveWorkspaceToIndex);
    }
    if action == "unset-workspace-name" {
        return Some(Action::UnsetWorkspaceName { workspace: None });
    }
    if let Some(rest) = action.strip_prefix("unset-workspace-name:") {
        if !rest.chars().all(|c| !c.is_control()) {
            return None;
        }
        let target = rest.trim();
        return (!target.is_empty()).then(|| Action::UnsetWorkspaceName {
            workspace: Some(parse_workspace_ref(target)),
        });
    }
    if let Some(rest) = action.strip_prefix("unset-workspace-name ") {
        if !rest.chars().all(|c| !c.is_control()) {
            return None;
        }
        let rest = rest.trim();
        let target = rest
            .strip_prefix("--workspace=")
            .or_else(|| rest.strip_prefix("--workspace "))?
            .trim();
        return (!target.is_empty()).then(|| Action::UnsetWorkspaceName {
            workspace: Some(parse_workspace_ref(target)),
        });
    }
    if let Some(raw) = action.strip_prefix("set-workspace-name:") {
        return parse_set_workspace_name(None, raw);
    }
    if let Some(raw) = action.strip_prefix("set-workspace-name ") {
        if !raw.chars().all(|c| !c.is_control()) {
            return None;
        }
        let trimmed = raw.trim_start();
        if trimmed == "--workspace" {
            return None;
        }
        if let Some(after_flag) = trimmed
            .strip_prefix("--workspace=")
            .or_else(|| trimmed.strip_prefix("--workspace "))
        {
            let after_flag = after_flag.trim_start();
            let (ws_ref, name) = after_flag.split_once(char::is_whitespace)?;
            if ws_ref.is_empty() {
                return None;
            }
            return parse_set_workspace_name(Some(parse_workspace_ref(ws_ref)), name);
        }
        return parse_set_workspace_name(None, raw);
    }
    None
}

/// IPC error text for an action string `parse_action` rejected: a
/// `set-workspace-name` with arguments names the bad workspace name instead
/// of reporting an unknown action.
pub(crate) fn unparsed_action_error(action: &str) -> String {
    if let Some(Err(reason)) = super::window_scope::parse_scoped(action) {
        return reason;
    }
    let bad_name = ["set-workspace-name:", "set-workspace-name "]
        .iter()
        .any(|prefix| action.starts_with(prefix));
    if bad_name {
        "invalid workspace name".to_string()
    } else if super::is_layer_visibility_action(action) {
        "usage: hide-layer|show-layer|toggle-layer <namespace> [output]".to_string()
    } else if let Some(usage) = super::actions::window_action::usage_error(action) {
        usage
    } else {
        format!("unknown action: {action}")
    }
}

fn parse_set_workspace_name(workspace: Option<WorkspaceRef>, raw: &str) -> Option<Action> {
    // Reject control chars before trimming so trailing `\n`/`\r`/`\t` never slips past.
    if !raw.chars().all(|c| !c.is_control()) {
        tracing::warn!(len = raw.len(), "Invalid workspace name, skipping");
        return None;
    }
    let name = raw.trim();
    if !valid_workspace_name(name) {
        tracing::warn!(len = name.len(), "Invalid workspace name, skipping");
        return None;
    }
    Some(Action::SetWorkspaceName {
        workspace,
        name: name.to_string(),
    })
}

pub(super) fn apply_workspace_rule_output(
    rule: &mut WorkspaceRule,
    value: &str,
    warnings_out: &mut Vec<String>,
) {
    let target = value.trim();
    if target.is_empty() {
        warnings::report(
            warnings_out,
            "workspace_rule: output cannot be empty; ignored".into(),
        );
    } else {
        rule.output = Some(target.to_string());
    }
}

pub(super) fn merge_workspace_rule(effective: &mut WorkspaceRule, rule: &WorkspaceRule) {
    if rule.output.is_some() {
        effective.output = rule.output.clone();
    }
    if rule.layout.is_some() {
        effective.layout = rule.layout;
    }
    if rule.orientation.is_some() {
        effective.orientation = rule.orientation;
    }
    if rule.border.is_some() {
        effective.border = rule.border.clone();
    }
    if rule.rounding.is_some() {
        effective.rounding = rule.rounding.clone();
    }
    if rule.shadow.is_some() {
        effective.shadow = rule.shadow.clone();
    }
    if rule.snap.is_some() {
        effective.snap = rule.snap;
    }
    if rule.shader.is_some() {
        effective.shader = rule.shader.clone();
    }
    if rule.on_created_empty.is_some() {
        effective.on_created_empty = rule.on_created_empty.clone();
    }
}
