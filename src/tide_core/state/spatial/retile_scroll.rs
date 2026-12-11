//! The scroll layout's per-retile inputs.

use std::collections::HashMap;

use super::super::Tide;

impl Tide {
    /// Hands the workspace layout the scroll config and the fullscreen extents of
    /// its fullscreen windows, or clears both when the running engine is not Scroll.
    pub(super) fn sync_scroll_layout_inputs(&mut self) {
        let scroll =
            self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll);
        self.spatial.workspaces.layout.scroll.config = scroll.then_some(self.config.scroll);
        self.spatial.workspaces.layout.scroll.orientation_overrides =
            self.config.workspace_orientation_overrides();
        self.spatial.workspaces.layout.scroll.fullscreen_extents = if scroll {
            self.fullscreen
                .iter()
                .filter_map(|(surface, entry)| {
                    if !self.spatial.workspaces.layout.contains(surface) {
                        return None;
                    }
                    let output = self.output_by_name(&entry.output)?;
                    let geometry = self.space.output_geometry(&output)?;
                    let orientation = self
                        .spatial
                        .workspaces
                        .layout
                        .workspace_of(surface)
                        .map(|workspace| self.scroll_orientation(workspace))
                        .unwrap_or(self.config.scroll.orientation);
                    let extent = match orientation {
                        crate::scroll::Orientation::Horizontal => geometry.size.w,
                        crate::scroll::Orientation::Vertical => geometry.size.h,
                    };
                    Some((surface.clone(), f64::from(extent)))
                })
                .collect()
        } else {
            HashMap::new()
        };
    }
}
