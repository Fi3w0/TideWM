//! Floating window size limits and placement: initial placement, rescue, keyboard move and centering.

use smithay::{
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, Size},
};

use crate::config::Direction;

use super::super::{
    direction_delta, fit_floating_rect_visible, initial_floating_rect, saturating_translate, Tide,
};

impl Tide {
    /// Safe during a pointer grab: rules and committed hints require no
    /// pointer-handle query or backend/output assumption.
    pub(crate) fn floating_size_constraints_for(
        &self,
        surface: &WlSurface,
    ) -> crate::window_size::FloatingSizeConstraints {
        self.floating_size_constraints_with_rule(surface, &self.resolve_window_rules_for(surface))
    }

    pub(super) fn floating_size_constraints_with_rule(
        &self,
        surface: &WlSurface,
        rule: &crate::config::WindowRule,
    ) -> crate::window_size::FloatingSizeConstraints {
        let (min, max) = smithay::wayland::compositor::with_states(surface, |states| {
            use smithay::wayland::shell::xdg::SurfaceCachedState;
            let mut guard = states.cached_state.get::<SurfaceCachedState>();
            let data = guard.current();
            (data.min_size, data.max_size)
        });
        crate::window_size::FloatingSizeConstraints::from_hints(min, max, rule)
    }

    pub(crate) fn enforce_floating_size_constraints(&mut self, surface: &WlSurface) {
        self.enforce_floating_size_constraints_with_rule(
            surface,
            &self.resolve_window_rules_for(surface),
        );
    }

    pub(in crate::tide_core::state) fn enforce_floating_size_constraints_with_rule(
        &mut self,
        surface: &WlSurface,
        rule: &crate::config::WindowRule,
    ) {
        if !self.is_floating(surface)
            || self.fullscreen.contains_key(surface)
            || self.maximized.contains_key(surface)
            || crate::grabs::resize_grab::ongoing(surface)
        {
            return;
        }
        let Some(window) = self.mapped_toplevel_window(surface) else {
            return;
        };
        let current = self
            .spatial
            .ocean
            .floating_rect(surface)
            .map(|rect| rect.size)
            .or_else(|| {
                self.spatial
                    .workspaces
                    .floating_workspace
                    .get(surface)
                    .map(|tag| tag.rect.size)
            })
            .unwrap_or_else(|| window.geometry().size);
        let requested = window
            .toplevel()
            .and_then(|toplevel| toplevel.with_pending_state(|state| state.size))
            .unwrap_or(current);
        let constrained = self
            .floating_size_constraints_with_rule(surface, rule)
            .clamp(requested);
        if constrained != requested {
            self.apply_floating_placement(surface, None, Some((constrained.w, constrained.h)));
        }
    }

    /// Tiling work area expressed in the active engine's placement coordinates.
    pub(super) fn floating_placement_area(
        &self,
        output: &Output,
    ) -> Option<Rectangle<i32, Logical>> {
        let area = self.output_tiling_area(output)?;
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
            return Some(area);
        }
        let geometry = self.space.output_geometry(output)?;
        let camera = self.spatial.ocean.camera(&output.name());
        let zoom = camera.zoom.max(0.05);
        Some(Rectangle::new(
            (
                (camera.origin.x + f64::from(area.loc.x - geometry.loc.x) / zoom).round() as i32,
                (camera.origin.y + f64::from(area.loc.y - geometry.loc.y) / zoom).round() as i32,
            )
                .into(),
            (
                (f64::from(area.size.w) / zoom).round().max(1.0) as i32,
                (f64::from(area.size.h) / zoom).round().max(1.0) as i32,
            )
                .into(),
        ))
    }

    /// New floats are placed in visible output coordinates, never at their
    /// transient tile/Scroll-strip location. A dialog centers over its
    /// parent, anything else over the work area. Interactive toggles do not
    /// use this centering policy.
    pub(crate) fn place_initial_floating(
        &mut self,
        surface: &WlSurface,
        output: &Output,
        workspace: u32,
        rule: &crate::config::WindowRule,
        size: Option<(i32, i32)>,
    ) {
        let Some(bounds) = self.floating_placement_area(output) else {
            return;
        };
        let Some(window) = self.mapped_toplevel_window(surface) else {
            return;
        };
        let constraints = self.floating_size_constraints_with_rule(surface, rule);
        // Keep explicit geometry exact wherever it fits the work area. Only
        // automatic natural-size placement reserves the usual workspace gap.
        let area = if rule.position.is_some() || rule.size.is_some() {
            bounds
        } else {
            crate::layout::inset(bounds, self.gaps_for(&output.name(), workspace))
        };
        // A dialog opens over its parent when the parent is on screen here.
        // A parent on another output or scrolled out of view leaves the
        // usual output centering, so the dialog never hugs a screen edge.
        // Ocean reports the parent in canvas coordinates, Classic and Scroll
        // in the Space geometry they project (a Scroll tile's strip position).
        let anchor = rule
            .position
            .is_none()
            .then(|| self.dialog_parent(surface))
            .flatten()
            .and_then(|parent| {
                if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
                    self.spatial.ocean.world_rect(
                        &parent,
                        self.config.gaps,
                        self.config.bsp_split_bias,
                    )
                } else {
                    self.mapped_toplevel_window(&parent)
                        .and_then(|window| self.space.element_geometry(&window))
                }
            })
            .filter(|parent| parent.overlaps(area));
        let rect = initial_floating_rect(
            area,
            rule.position.map(Point::from),
            anchor,
            size.map(Size::from).unwrap_or(window.geometry().size),
            constraints,
        );
        self.apply_floating_placement(
            surface,
            Some((rect.loc.x, rect.loc.y)),
            Some((rect.size.w, rect.size.h)),
        );
    }

    /// Rescue only an off-screen interactive untile. A visible window keeps
    /// its existing location and size.
    pub(super) fn rescue_toggled_floating(&mut self, surface: &WlSurface) {
        if self.fullscreen.contains_key(surface) || self.maximized.contains_key(surface) {
            return;
        }
        let owner = self
            .spatial
            .workspaces
            .floating_workspace
            .get(surface)
            .map(|tag| tag.output.as_str())
            .or_else(|| self.spatial.ocean.entry_output(surface));
        let Some(output) = owner.and_then(|name| self.output_by_name(name)) else {
            return;
        };
        let Some(bounds) = self.floating_placement_area(&output) else {
            return;
        };
        let current = self.spatial.ocean.floating_rect(surface).or_else(|| {
            self.spatial
                .workspaces
                .floating_workspace
                .get(surface)
                .map(|tag| tag.rect)
        });
        if let Some(current) = current {
            // A tile entirely within the output must not jump on toggle.
            let rect = fit_floating_rect_visible(current, bounds);
            if rect != current {
                self.apply_floating_placement(
                    surface,
                    Some((rect.loc.x, rect.loc.y)),
                    Some((rect.size.w, rect.size.h)),
                );
            }
        }
    }

    /// Applies a `[[rule]]`-specified exact position/size to a floating
    /// window, either of which may be unset (keep whatever `toggle_floating`
    /// already placed it at for that axis). No-op if `surface` isn't
    /// actually floating -- position/size only mean something once it is,
    /// same restriction `pseudo_tile` has in reverse for tiled. Mirrors the
    /// same configure+`map_element` shape `retile()`'s own tiled-window loop
    /// and the interactive resize/move grabs already use, not a new pattern.
    pub(crate) fn apply_floating_placement(
        &mut self,
        surface: &WlSurface,
        position: Option<(i32, i32)>,
        size: Option<(i32, i32)>,
    ) {
        let Some(window) = self.mapped_toplevel_window(surface) else {
            return;
        };
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            let Some(current) = self.spatial.ocean.floating_rect(surface) else {
                return;
            };
            let rect = Rectangle::new(
                position.map(Point::from).unwrap_or(current.loc),
                self.floating_size_constraints_for(surface)
                    .clamp(size.map(Size::from).unwrap_or(current.size)),
            );
            let pending = window
                .toplevel()
                .and_then(|toplevel| toplevel.with_pending_state(|state| state.size));
            if rect.loc == current.loc
                && !crate::window_size::needs_size_configure(current.size, rect.size, pending)
            {
                return;
            }
            if let Some(toplevel) = window.toplevel() {
                toplevel.with_pending_state(|state| state.size = Some(rect.size));
                toplevel.send_pending_configure();
            }
            self.spatial.ocean.set_floating_rect(surface, rect);
            self.space.map_element(window, rect.loc, false);
            self.request_redraw();
            return;
        }
        if !self
            .spatial
            .workspaces
            .floating_workspace
            .contains_key(surface)
        {
            return;
        }
        // A floating window on a hidden workspace isn't in `Space`; its
        // durable tag rect is the only geometry it has.
        let Some(current) = self.space.element_geometry(&window).or_else(|| {
            self.spatial
                .workspaces
                .floating_workspace
                .get(surface)
                .map(|tag| tag.rect)
        }) else {
            return;
        };
        let loc = position.map(Point::from).unwrap_or(current.loc);
        let size = self
            .floating_size_constraints_for(surface)
            .clamp(size.map(Size::from).unwrap_or(current.size));
        let rect = Rectangle::new(loc, size);
        let pending = window
            .toplevel()
            .and_then(|toplevel| toplevel.with_pending_state(|state| state.size));
        if rect.loc == current.loc
            && !crate::window_size::needs_size_configure(current.size, rect.size, pending)
        {
            return;
        }

        if let Some(toplevel) = window.toplevel() {
            toplevel.with_pending_state(|state| {
                state.size = Some(rect.size);
            });
            toplevel.send_pending_configure();
        }
        if self.window_is_visible(surface) {
            self.space.map_element(window, rect.loc, false);
        }
        if let Some(tag) = self.spatial.workspaces.floating_workspace.get_mut(surface) {
            tag.rect = rect;
        }
        self.request_redraw();
    }

    /// Puts the focused floating window in the middle of its output's usable
    /// area (already minus layer-shell exclusive zones). A no-op on a tiled
    /// window, a fullscreen or maximized one, and under Ocean, which has no
    /// single fixed viewport to center against.
    pub fn center_floating_window(&mut self) {
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            tracing::debug!("center-window has no effect in Ocean, use ocean-center-focused");
            return;
        }
        if self.spatial.workspaces.layout.contains(&surface) {
            return;
        }
        if self.fullscreen.contains_key(&surface) || self.maximized.contains_key(&surface) {
            return;
        }
        let Some(window) = self.mapped_toplevel_window(&surface) else {
            return;
        };
        // A Scroll floater can overlap a neighboring monitor while still
        // belonging to its own, which is the one that clips it when
        // rendering. Center against the owner, not whichever output the
        // rect overlaps most.
        let owner = (self.spatial.engine.projection()
            == Some(crate::config::WorkspaceProjection::Scroll))
        .then(|| {
            self.spatial
                .workspaces
                .floating_workspace
                .get(&surface)
                .and_then(|tag| self.output_by_name(&tag.output))
        })
        .flatten();
        let Some(output) = owner.or_else(|| self.output_for_window(&window)) else {
            return;
        };
        let Some(area) = self.output_tiling_area(&output) else {
            return;
        };
        let Some(mut rect) = self.space.element_geometry(&window) else {
            return;
        };
        // A window larger than the usable area cannot be centered: pin its
        // top-left corner to the area instead of pushing it off the edge.
        let loc = (
            area.loc.x + (area.size.w - rect.size.w).max(0) / 2,
            area.loc.y + (area.size.h - rect.size.h).max(0) / 2,
        )
            .into();
        // `map_element` raises the window even without activating it, so an
        // already centered floater must not reach it.
        if loc == rect.loc {
            return;
        }
        rect.loc = loc;
        self.space.map_element(window, rect.loc, false);
        if let Some(tag) = self.spatial.workspaces.floating_workspace.get_mut(&surface) {
            tag.rect = rect;
        }
        self.retile();
    }

    /// Keyboard-driven move for the focused *floating* window only (spatial
    /// roadmap Phase 4's escape hatch alongside `toggle-floating`; see
    /// `Action::MoveFloating`). A no-op on a tiled window, mirroring
    /// `keyboard_resize`'s per-engine floating/tiled split just above.
    pub fn keyboard_move_floating(&mut self, direction: Direction) {
        const STEP: i32 = 24;
        let Some(surface) = self.focused_window_surface() else {
            return;
        };

        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            let Some(mut rect) = self.spatial.ocean.floating_rect(&surface) else {
                return;
            };
            rect.loc = saturating_translate(rect.loc, direction_delta(direction, STEP));
            self.spatial.ocean.set_floating_rect(&surface, rect);
            self.retile();
            return;
        }

        if self.spatial.workspaces.layout.contains(&surface) {
            return;
        }
        let Some(window) = self.mapped_toplevel_window(&surface) else {
            return;
        };
        // Same reasoning `translate_floating_windows_on_output` documents:
        // the live `Space` rect (not `Window::geometry().loc`, surface-local
        // and usually `0,0`) is the window's real global position, and
        // `floating_workspace`'s own `rect` must move with it or a later
        // hidden-workspace/restore read (workspace switch, fullscreen
        // restore) would snap the window back to its pre-move position.
        let Some(mut rect) = self.space.element_geometry(&window) else {
            return;
        };
        rect.loc = saturating_translate(rect.loc, direction_delta(direction, STEP));
        self.space.map_element(window, rect.loc, false);
        if let Some(tag) = self.spatial.workspaces.floating_workspace.get_mut(&surface) {
            tag.rect = rect;
        }
        self.retile();
    }
}
