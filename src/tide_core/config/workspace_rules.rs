//! `workspace_rule { }`: per-workspace overrides and their lowering.

use super::rules::rule_warn;
use super::*;

/// Every key `lower_workspace_rule_block_with` accepts.
const WORKSPACE_RULE_KEYS: &[&str] = &[
    "workspace",
    "output",
    "layout",
    "orientation",
    "on_created_empty",
    "snap",
    "shader",
    "shadow",
    "rounding",
    "border",
];

/// Per-workspace overrides, matched by raw workspace number (numeric-only
/// for now -- `workspace_name` aliases are a possible follow-up, not
/// wired here). Hyprland's `workspace_rule` block is the closest analog;
/// TideWM's numbered-per-output model has no discrete create/destroy
/// lifecycle to hang Hyprland's `default_name` on (`workspace_name`
/// already covers naming a workspace, unconditionally, so it isn't
/// duplicated here), which leaves the remaining pieces this covers:
/// appearance overrides, a default layout algorithm, and
/// `on_created_empty`. Applies to the workspace number on any output --
/// same convention `workspace_gaps` already established, not a second
/// addressing scheme.
/// `output` additionally binds the workspace to a monitor.
#[derive(Debug, Clone, Default)]
pub struct WorkspaceRule {
    pub workspace: Option<u32>,
    /// Output connector name or `make model serial` description this workspace
    /// opens on when connected; falls back to the focused output otherwise.
    pub output: Option<String>,
    /// Default tiling algorithm for this workspace. Loses to an explicit
    /// runtime `layout:<algo>` action on the same (output, workspace) --
    /// see `Layouts::algorithm`'s fallback chain -- since that's the user
    /// actively choosing something for *this* output's instance of the
    /// workspace, not the workspace's own resting default.
    pub layout: Option<LayoutAlgorithm>,
    /// Per-workspace Scroll strip orientation override. Ignored when
    /// `scroll.workspaces = sections`, except on scratchpad workspaces.
    pub orientation: Option<crate::scroll::Orientation>,
    /// Layered as a base underneath any matching `rule { }`
    /// override for a window that happens to live on this workspace (see
    /// `Tide::border_config_for_surface`), not merged field-by-field
    /// against other matching `workspace_rule` blocks -- only one
    /// `workspace_rule` block is expected to name a given workspace
    /// number, so last-match-wins is the whole story.
    pub border: Option<BorderOverrides>,
    pub rounding: Option<RoundingOverrides>,
    pub shadow: Option<ShadowOverrides>,
    /// Per-workspace snap opt-in or opt-out. Window rules take precedence.
    pub snap: Option<bool>,
    /// Default custom effect for windows on this workspace. A window rule's
    /// own `shader` (including `none`) takes precedence.
    pub shader: Option<ShaderAssignment>,
    /// Command run the first time this workspace becomes active while
    /// having zero windows, once per (output, workspace) pair for the
    /// process lifetime (`WorkspaceState::workspace_created_empty_fired`) --
    /// the closest honest analog to Hyprland's real create/destroy
    /// lifecycle event given TideWM's workspaces always exist as
    /// addressable numbers rather than being created on first reference.
    /// Does not repeat on every later empty-workspace visit.
    pub on_created_empty: Option<String>,
}

pub(super) fn lower_workspace_rule_block_with(
    body: &[waves::Entry],
    warnings: &mut Vec<String>,
) -> WorkspaceRule {
    let mut rule = WorkspaceRule::default();
    for (entry, _source) in warnings::located(body) {
        match entry {
            waves::Entry::Assign(key, value) => match key.as_str() {
                "workspace" => match value.parse() {
                    Ok(n) => rule.workspace = Some(n),
                    Err(_) => rule_warn(
                        warnings,
                        "workspace_rule",
                        format!("workspace {value:?} is not a workspace number; ignored"),
                    ),
                },
                "output" => apply_workspace_rule_output(&mut rule, value, warnings),
                "layout" => match parse_layout_algorithm(value) {
                    Some(algo) => rule.layout = Some(algo),
                    None => rule_warn(
                        warnings,
                        "workspace_rule",
                        format!("layout {value:?} is not bsp/master/cascade/floating; ignored"),
                    ),
                },
                "orientation" => match value.trim().to_ascii_lowercase().as_str() {
                    "horizontal" => rule.orientation = Some(crate::scroll::Orientation::Horizontal),
                    "vertical" => rule.orientation = Some(crate::scroll::Orientation::Vertical),
                    _ => rule_warn(
                        warnings,
                        "workspace_rule",
                        format!("orientation {value:?} is not horizontal/vertical; ignored"),
                    ),
                },
                "on_created_empty" => rule.on_created_empty = Some(value.clone()),
                "snap" => set_opt_bool(&mut rule.snap, key, value),
                "shader" => match ShaderAssignment::parse(value) {
                    Some(assignment) => rule.shader = Some(assignment),
                    None => rule_warn(
                        warnings,
                        "workspace_rule",
                        format!("shader {value:?} is not a definition name or none; ignored"),
                    ),
                },
                "shadow" => match value.as_str() {
                    "true" | "on" => {
                        rule.shadow
                            .get_or_insert_with(ShadowOverrides::default)
                            .enabled = Some(true);
                    }
                    "false" | "off" | "none" => {
                        rule.shadow
                            .get_or_insert_with(ShadowOverrides::default)
                            .enabled = Some(false);
                    }
                    _ => rule_warn(
                        warnings,
                        "workspace_rule",
                        format!("shadow {value:?} is not true/false/on/off/none; ignored"),
                    ),
                },
                "rounding" => {
                    let overrides = rule.rounding.get_or_insert_with(RoundingOverrides::default);
                    match value.trim().to_ascii_lowercase().as_str() {
                        "true" | "on" => overrides.enabled = Some(true),
                        "false" | "off" | "none" => overrides.enabled = Some(false),
                        _ => match parse_corner_radii(value) {
                            Some([tl, tr, br, bl]) => {
                                overrides.enabled = Some(true);
                                overrides.top_left = Some(tl);
                                overrides.top_right = Some(tr);
                                overrides.bottom_right = Some(br);
                                overrides.bottom_left = Some(bl);
                            }
                            None => rule_warn(
                                warnings,
                                "workspace_rule",
                                format!(
                                    "rounding {value:?} is not on/off or one/four radii; ignored"
                                ),
                            ),
                        },
                    }
                }
                "border" => match value.as_str() {
                    "true" | "on" => {
                        rule.border
                            .get_or_insert_with(BorderOverrides::default)
                            .enabled = Some(true);
                    }
                    "false" | "off" | "none" => {
                        rule.border
                            .get_or_insert_with(BorderOverrides::default)
                            .enabled = Some(false);
                    }
                    _ => rule_warn(
                        warnings,
                        "workspace_rule",
                        format!("border {value:?} is not true/false/on/off/none; ignored"),
                    ),
                },
                other => {
                    let hint = warnings::suggestion(other, WORKSPACE_RULE_KEYS);
                    rule_warn(
                        warnings,
                        "workspace_rule",
                        format!("unknown key {other:?}{hint}; ignored"),
                    );
                }
            },
            waves::Entry::Block(keyword, _, shadow_body) if keyword == "shadow" => {
                let mut overrides = ShadowOverrides::default();
                apply_shadow_override_block(&mut overrides, shadow_body);
                rule.shadow = Some(overrides);
            }
            waves::Entry::Block(keyword, _, rounding_body)
                if keyword == "rounding" || keyword == "corners" =>
            {
                let mut overrides = RoundingOverrides::default();
                apply_rounding_override_block(&mut overrides, rounding_body);
                rule.rounding = Some(overrides);
            }
            waves::Entry::Block(keyword, _, border_body) if keyword == "border" => {
                let mut overrides = BorderOverrides::default();
                apply_border_override_block(&mut overrides, border_body);
                rule.border = Some(overrides);
            }
            _ => warnings::unexpected_entry(
                entry,
                "workspace_rule",
                &["shadow", "rounding", "corners", "border"],
            ),
        }
    }
    rule
}

/// Tests drive the lowering directly, without a warnings sink: those
/// diagnostics land in the log only, as before the `_with` form existed.
#[cfg(test)]
pub(super) fn lower_workspace_rule_block(body: &[waves::Entry]) -> WorkspaceRule {
    lower_workspace_rule_block_with(body, &mut Vec::new())
}

/// The lowered rules, after warning about orientations that cannot apply:
/// workspaces share one strip under `scroll.workspaces = sections`, so a
/// rule's orientation is ignored there instead of silently. Scratchpad
/// workspaces keep their own strip and their rule.
pub(super) fn checked(
    rules: Vec<WorkspaceRule>,
    scroll: &crate::scroll::ScrollConfig,
) -> Vec<WorkspaceRule> {
    let ignored = rules.iter().any(|rule| {
        rule.orientation.is_some()
            && !rule
                .workspace
                .is_some_and(crate::state::is_scratchpad_workspace)
    });
    if ignored && scroll.workspaces == crate::scroll::WorkspaceMode::Sections {
        tracing::warn!("workspace_rule orientation is ignored with scroll.workspaces = sections");
    }
    rules
}

impl Config {
    /// Per-workspace Scroll orientation overrides, last rule wins per workspace.
    pub(crate) fn workspace_orientation_overrides(
        &self,
    ) -> HashMap<u32, crate::scroll::Orientation> {
        let mut map = HashMap::new();
        for rule in &self.workspace_rules {
            if let (Some(workspace), Some(orientation)) = (rule.workspace, rule.orientation) {
                map.insert(workspace, orientation);
            }
        }
        map
    }

    /// Effective Scroll orientation for `workspace`: its `workspace_rule`
    /// over the global `scroll.orientation`, with sections mode sharing one
    /// axis (see `scroll::resolve_orientation`).
    pub(crate) fn scroll_orientation(&self, workspace: u32) -> crate::scroll::Orientation {
        let rule = self
            .workspace_rules
            .iter()
            .rev()
            .filter(|rule| rule.workspace == Some(workspace))
            .find_map(|rule| rule.orientation);
        crate::scroll::resolve_orientation(
            self.scroll.orientation,
            self.scroll.workspaces,
            rule,
            crate::state::is_scratchpad_workspace(workspace),
        )
    }
}
