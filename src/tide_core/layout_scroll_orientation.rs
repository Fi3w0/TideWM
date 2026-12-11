//! Per-workspace Scroll orientation: which axis a workspace's strip runs
//! along (`workspace_rule { orientation }` over `scroll { orientation }`).

use super::*;

#[cfg(test)]
#[path = "layout_scroll_orientation_tests.rs"]
mod tests;

impl Layouts {
    /// The axis `workspace`'s strip runs along: its own rule when it has
    /// one, else the global setting, with sections mode sharing one axis.
    pub(crate) fn scroll_orientation(&self, workspace: u32) -> Orientation {
        let cfg = self.scroll.config.unwrap_or_default();
        scroll::resolve_orientation(
            cfg.orientation,
            cfg.workspaces,
            self.scroll.orientation_overrides.get(&workspace).copied(),
            crate::state::is_scratchpad_workspace(workspace),
        )
    }

    /// Length of `workspace`'s strip viewport along its axis, inside the gaps.
    pub(crate) fn scroll_viewport(
        &self,
        workspace: u32,
        area: Rectangle<i32, Logical>,
        gap: i32,
    ) -> f64 {
        let gap = gap
            .max(0)
            .min(area.size.w.min(area.size.h).saturating_sub(1) / 2);
        f64::from(
            match self.scroll_orientation(workspace) {
                Orientation::Horizontal => area.size.w,
                Orientation::Vertical => area.size.h,
            }
            .saturating_sub(2 * gap)
            .max(1),
        )
    }
}
