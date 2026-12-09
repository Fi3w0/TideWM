//! Edge and zone snapping of floating windows, with its previews.

use smithay::{
    backend::renderer::element::solid::SolidColorBuffer,
    desktop::Window,
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle},
};

use super::super::{SessionLock, SnapPreview, Tide};

impl Tide {
    pub(super) fn snap_eligible_surface(&self, surface: &WlSurface) -> bool {
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Workspaces
            || !self.config.snap.enabled
            || !matches!(self.session_lock, SessionLock::Unlocked)
            || self.spatial.workspaces.layout.contains(surface)
            || !self
                .spatial
                .workspaces
                .floating_workspace
                .contains_key(surface)
            || self.fullscreen.contains_key(surface)
            || self.maximized.contains_key(surface)
        {
            return false;
        }
        self.window_is_visible(surface)
    }

    pub(crate) fn snap_target_at(
        &self,
        surface: &WlSurface,
        point: Point<f64, Logical>,
    ) -> Option<crate::snap::SnapTarget> {
        if !self.snap_eligible_surface(surface) {
            return None;
        }
        let output = self.output_for_point(point)?;
        let output_geometry = self.space.output_geometry(&output)?;
        let zone = crate::snap::zone_at(point, output_geometry, &self.config.snap)?;
        self.snap_target_for_zone(surface, &output, zone)
    }

    /// Resolve policy and geometry at the destination for both input paths.
    /// Safe inside pointer callbacks: output and coordinates come from the
    /// caller, never from a query of the pointer handle.
    pub(super) fn snap_target_for_zone(
        &self,
        surface: &WlSurface,
        output: &Output,
        zone: crate::snap::SnapZone,
    ) -> Option<crate::snap::SnapTarget> {
        if !self.snap_eligible_surface(surface)
            || !crate::snap::zone_enabled(zone, &self.config.snap)
        {
            return None;
        }
        let output_name = output.name();
        let workspace = self
            .spatial
            .workspaces
            .layout
            .active_workspace(&output_name);
        let rule = self.resolve_window_rules_on_workspace(surface, Some(workspace));
        // A per-window decision keeps precedence over the destination
        // workspace. Otherwise, crossing an output must honor the active
        // workspace there rather than the workspace where the grab began.
        if !rule
            .snap
            .or(self.config.resolve_workspace_rule(workspace).snap)
            .unwrap_or(true)
        {
            return None;
        }
        let area = self.output_tiling_area(output)?;
        let gap = self
            .config
            .snap
            .gap
            .unwrap_or_else(|| self.gaps_for(&output_name, workspace));
        Some(crate::snap::SnapTarget {
            output: output_name,
            workspace,
            zone,
            rect: crate::snap::constrained_target_rect(
                area,
                zone,
                gap,
                self.floating_size_constraints_with_rule(surface, &rule),
            ),
        })
    }

    pub(crate) fn set_snap_preview(&mut self, target: Option<&crate::snap::SnapTarget>) {
        if !self.config.snap.preview {
            if self.render.motion.snap_preview.take().is_some() {
                self.request_redraw();
            }
            return;
        }
        let Some(target) = target else {
            if self.render.motion.snap_preview.take().is_some() {
                self.request_redraw();
            }
            return;
        };
        let color = [
            self.config.snap.preview_color[0],
            self.config.snap.preview_color[1],
            self.config.snap.preview_color[2],
            1.0,
        ];
        match &mut self.render.motion.snap_preview {
            Some(preview) => {
                preview.output.clone_from(&target.output);
                preview.rect = target.rect;
                preview.buffer.update(target.rect.size, color);
            }
            None => {
                self.render.motion.snap_preview = Some(SnapPreview {
                    output: target.output.clone(),
                    rect: target.rect,
                    buffer: SolidColorBuffer::new(target.rect.size, color),
                });
            }
        }
        self.request_redraw();
    }

    /// Shows (or with `None` hides) a drag hint rectangle through the
    /// snap-preview element, in the snap preview's color and opacity.
    pub(crate) fn set_drag_preview(&mut self, preview: Option<(String, Rectangle<i32, Logical>)>) {
        let Some((output, rect)) = preview else {
            if self.render.motion.snap_preview.take().is_some() {
                self.request_redraw();
            }
            return;
        };
        let color = [
            self.config.snap.preview_color[0],
            self.config.snap.preview_color[1],
            self.config.snap.preview_color[2],
            1.0,
        ];
        let unchanged = self
            .render
            .motion
            .snap_preview
            .as_ref()
            .is_some_and(|p| p.output == output && p.rect == rect);
        if unchanged {
            return;
        }
        match &mut self.render.motion.snap_preview {
            Some(preview) => {
                preview.output = output;
                preview.rect = rect;
                preview.buffer.update(rect.size, color);
            }
            None => {
                self.render.motion.snap_preview = Some(SnapPreview {
                    output,
                    rect,
                    buffer: SolidColorBuffer::new(rect.size, color),
                });
            }
        }
        self.request_redraw();
    }

    pub(crate) fn apply_snap_target(
        &mut self,
        window: &Window,
        target: &crate::snap::SnapTarget,
    ) -> bool {
        let Some(surface) = window
            .toplevel()
            .map(|toplevel| toplevel.wl_surface().clone())
        else {
            return false;
        };
        let Some(output) = self.output_by_name(&target.output) else {
            return false;
        };
        // Revalidate against current config, workspace, and output geometry.
        let Some(target) = self.snap_target_for_zone(&surface, &output, target.zone) else {
            return false;
        };
        if let Some(toplevel) = window.toplevel() {
            toplevel.with_pending_state(|state| state.size = Some(target.rect.size));
            toplevel.send_pending_configure();
        }
        self.set_window_fractional_scale(window, &output);
        self.space
            .map_element(window.clone(), target.rect.loc, false);
        if let Some(tag) = self.spatial.workspaces.floating_workspace.get_mut(&surface) {
            tag.output.clone_from(&target.output);
            tag.workspace = target.workspace;
            tag.rect = target.rect;
        }
        self.refresh_window_opacity_and_glass_for(&surface);
        self.retarget_window_viscosity(&surface, target.rect);
        self.request_redraw();
        true
    }

    /// Keyboard parity for Classic drag-to-snap. The focused floater uses
    /// the same usable-area, gap, rule, and target geometry as a pointer drop.
    pub fn keyboard_snap(&mut self, zone: crate::snap::SnapZone) {
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        if !self.snap_eligible_surface(&surface) {
            return;
        }
        let Some(window) = self.mapped_toplevel_window(&surface) else {
            return;
        };
        let Some(output) = self.output_for_window(&window) else {
            return;
        };
        let Some(target) = self.snap_target_for_zone(&surface, &output, zone) else {
            return;
        };
        self.apply_snap_target(&window, &target);
    }
}
