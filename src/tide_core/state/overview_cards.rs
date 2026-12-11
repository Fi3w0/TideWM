//! A workspace's window scene as non-interactive previews.
//!
//! Swim and the vertical workspace slide draw neighbouring workspaces from
//! this scene, and the live overview draws every row from it, so hidden
//! workspaces always look the same wherever they are shown.

use smithay::utils::{Logical, Point, Rectangle};

use super::Tide;

impl Tide {
    /// Appends one workspace's floating and tiled windows as non-interactive
    /// preview placements at `view_offset`. Shared by horizontal swim and the
    /// vertical workspace slide so both render the same live content.
    pub(super) fn append_workspace_previews(
        &self,
        output_name: &str,
        workspace: u32,
        area: Rectangle<i32, Logical>,
        output_geo: Rectangle<i32, Logical>,
        view_offset: Point<f64, Logical>,
        result: &mut Vec<crate::placement::PlacedWindow>,
    ) {
        // Floating windows are frontmost among ordinary windows. Their
        // relative order is already not retained while hidden (the
        // workspace-switch map pass reads this same bounded tag map),
        // so using its iteration order matches the existing model.
        result.extend(
            self.spatial
                .workspaces
                .floating_workspace
                .iter()
                .filter(|(surface, tag)| {
                    tag.output == output_name
                        && tag.workspace == workspace
                        && !self.spatial.workspaces.pinned.contains(*surface)
                })
                .map(|(surface, tag)| {
                    let mut rect = tag.rect;
                    if self
                        .fullscreen
                        .get(surface)
                        .is_some_and(|entry| entry.output == output_name)
                    {
                        rect = output_geo;
                    } else if self
                        .maximized
                        .get(surface)
                        .is_some_and(|entry| entry.output == output_name)
                    {
                        rect = crate::layout::inset(area, self.gaps_for(output_name, workspace));
                    }
                    let stack = if self
                        .fullscreen
                        .get(surface)
                        .is_some_and(|entry| entry.output == output_name)
                    {
                        crate::placement::PlacementStack::Fullscreen
                    } else {
                        crate::placement::PlacementStack::Normal
                    };
                    crate::placement::PlacedWindow::preview(tag.window.clone(), rect)
                        .with_view_offset(view_offset)
                        .with_kind(crate::placement::PlacementKind::Floating)
                        .with_stack(stack)
                }),
        );

        let mut tiled = self.spatial.workspaces.layout.layout(
            output_name,
            workspace,
            area,
            self.gaps_for(output_name, workspace),
        );
        // Mirror the active `Space` walk's front-to-back direction.
        // Tiled windows usually do not overlap, but cascade does.
        tiled.reverse();
        result.extend(tiled.into_iter().map(|(window, mut rect)| {
            let mut stack = crate::placement::PlacementStack::Normal;
            if let Some(surface) = window.toplevel().map(|toplevel| toplevel.wl_surface()) {
                if self
                    .fullscreen
                    .get(surface)
                    .is_some_and(|entry| entry.output == output_name)
                {
                    rect = output_geo;
                    stack = crate::placement::PlacementStack::Fullscreen;
                } else if self.spatial.workspaces.pseudo_tiled.contains(surface) {
                    rect = crate::layout::scale_centered(rect, self.config.pseudo_tile_scale);
                } else {
                    rect = self.group_tab_reserve(surface, rect);
                }
            }
            crate::placement::PlacedWindow::preview(window, rect)
                .with_view_offset(view_offset)
                .with_stack(stack)
        }));
    }
}
