//! Strip direction and its per-workspace resolution.

use super::WorkspaceMode;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Orientation {
    #[default]
    Horizontal,
    Vertical,
}

impl Orientation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        }
    }
}

/// Resolves the effective Scroll strip orientation for one workspace: the
/// workspace's own `workspace_rule { orientation }`, else the global
/// `scroll { orientation }`. With `scroll.workspaces = sections` a monitor's
/// workspaces share one strip and so one axis, so rules are ignored there,
/// except on scratchpad workspaces, which always keep their own strip.
pub fn resolve_orientation(
    global: Orientation,
    mode: WorkspaceMode,
    rule: Option<Orientation>,
    scratchpad: bool,
) -> Orientation {
    if mode == WorkspaceMode::Sections && !scratchpad {
        global
    } else {
        rule.unwrap_or(global)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Orientation::{Horizontal, Vertical};

    #[test]
    fn a_rule_beats_the_global_value() {
        let separate = WorkspaceMode::Separate;
        assert_eq!(
            resolve_orientation(Horizontal, separate, Some(Vertical), false),
            Vertical
        );
        assert_eq!(
            resolve_orientation(Vertical, separate, Some(Horizontal), false),
            Horizontal
        );
        assert_eq!(
            resolve_orientation(Vertical, separate, None, false),
            Vertical
        );
    }

    #[test]
    fn sections_share_one_axis_except_scratchpads() {
        let sections = WorkspaceMode::Sections;
        assert_eq!(
            resolve_orientation(Horizontal, sections, Some(Vertical), false),
            Horizontal
        );
        assert_eq!(
            resolve_orientation(Horizontal, sections, Some(Vertical), true),
            Vertical
        );
        assert_eq!(
            resolve_orientation(Vertical, sections, None, true),
            Vertical
        );
    }

    #[test]
    fn names_match_the_config_values() {
        assert_eq!(Horizontal.as_str(), "horizontal");
        assert_eq!(Vertical.as_str(), "vertical");
    }
}
