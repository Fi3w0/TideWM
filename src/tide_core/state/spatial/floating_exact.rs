//! Exact floating placement for `move-window-to` and `resize-window-to`.
//! Classic and Scroll only: Ocean windows live in canvas coordinates under a
//! zoomable camera, so "pixels from the output's corner" names no stable
//! place there and the actions refuse instead of guessing.

use smithay::{
    desktop::Window,
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle, Size},
};

use super::super::Tide;

/// The size a floating window is meant to have: the pending configure when
/// one is outstanding (an earlier resize the client has not committed yet),
/// else the committed `fallback`.
pub(super) fn intended_size(window: &Window, fallback: Size<i32, Logical>) -> Size<i32, Logical> {
    window
        .toplevel()
        .and_then(|toplevel| toplevel.with_pending_state(|state| state.size))
        .unwrap_or(fallback)
}

impl Tide {
    /// The output a floating window belongs to. A Scroll floater can overlap
    /// a neighboring monitor while still belonging to its own, which is the
    /// one that clips it when rendering; elsewhere the output holding most of
    /// the window wins.
    pub(super) fn floating_owner_output(
        &self,
        surface: &WlSurface,
        window: &Window,
    ) -> Option<Output> {
        let owner = (self.spatial.engine.projection()
            == Some(crate::config::WorkspaceProjection::Scroll))
        .then(|| {
            self.spatial
                .workspaces
                .floating_workspace
                .get(surface)
                .and_then(|tag| self.output_by_name(&tag.output))
        })
        .flatten();
        owner.or_else(|| self.output_for_window(window))
    }

    /// `surface` when an exact floating action may act on it, with its owning
    /// output and current rect, or the reason it may not.
    fn exact_floating_subject(
        &self,
        action: &str,
        surface: &WlSurface,
    ) -> Result<(WlSurface, Window, Output, Rectangle<i32, Logical>), String> {
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            return Err(format!(
                "{action} does not apply in Ocean: its windows sit in canvas coordinates, not output pixels"
            ));
        }
        let surface = surface.clone();
        if !self.is_floating(&surface) {
            return Err(format!(
                "{action} needs a floating window, this one is tiled"
            ));
        }
        if self.fullscreen.contains_key(&surface) || self.maximized.contains_key(&surface) {
            return Err(format!(
                "{action} does not apply to a fullscreen or maximized window"
            ));
        }
        let window = self
            .mapped_toplevel_window(&surface)
            .ok_or_else(|| "the window is not mapped".to_string())?;
        let output = self
            .floating_owner_output(&surface, &window)
            .ok_or_else(|| "the window is on no output".to_string())?;
        let rect = self
            .space
            .element_geometry(&window)
            .ok_or_else(|| "the window is not on screen".to_string())?;
        Ok((surface, window, output, rect))
    }

    /// `move-window-to:<x>,<y>`: puts a floating window's top-left
    /// corner `x`,`y` logical pixels from its output's top-left corner.
    /// Refused when no part of the window would stay on the output, so a typo
    /// cannot lose a window; a partly off-screen target is allowed.
    pub(crate) fn move_floating_to(
        &mut self,
        surface: &WlSurface,
        x: i32,
        y: i32,
    ) -> Result<(), String> {
        let (surface, window, output, current) =
            self.exact_floating_subject("move-window-to", surface)?;
        let size = intended_size(&window, current.size);
        let area = self
            .space
            .output_geometry(&output)
            .ok_or_else(|| format!("output {} has no geometry", output.name()))?;
        let target = Rectangle::new(
            (area.loc.x.saturating_add(x), area.loc.y.saturating_add(y)).into(),
            size,
        );
        if !target.overlaps(area) {
            return Err(format!(
                "{x},{y} puts the {}x{} window entirely outside output {} ({}x{}); keep part of it on the output",
                size.w,
                size.h,
                output.name(),
                area.size.w,
                area.size.h
            ));
        }
        // No `retile`, for the reason `resize_floating_to` gives.
        self.apply_floating_placement(&surface, Some((target.loc.x, target.loc.y)), None);
        Ok(())
    }

    /// `resize-window-to:<w>x<h>`: sets a floating window's size in
    /// logical pixels and keeps its top-left corner. The window's own size
    /// hints and the `min_size`/`max_size` rules still clamp the result, the
    /// same as any other floating resize.
    pub(crate) fn resize_floating_to(
        &mut self,
        surface: &WlSurface,
        width: i32,
        height: i32,
    ) -> Result<(), String> {
        let (surface, ..) = self.exact_floating_subject("resize-window-to", surface)?;
        // No `retile` here: it re-reads the window's committed geometry, which
        // still has the old size until the client answers the configure, and
        // would write that back over the new rect. The same goes for a move
        // that follows a resize.
        self.apply_floating_placement(&surface, None, Some((width, height)));
        Ok(())
    }
}
