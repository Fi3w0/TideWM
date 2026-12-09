//! Retiling: placing every tiled window for the active engine and checking state invariants.

use std::collections::{HashMap, HashSet};

use smithay::{
    desktop::Window,
    output::Output,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::Rectangle,
};

use super::super::{clamp_rect_visible, CompositorGesture, Tide};

impl Tide {
    /// Recomputes the tiling layout for every output and applies it: sends
    /// each tiled window its new size (`send_pending_configure`) and
    /// updates its position in `space`. Position takes effect immediately;
    /// visible size catches up once the client commits a matching buffer,
    /// same one-frame-lag tradeoff `resize_grab` already makes.
    ///
    /// Each output tiles independently -- see `layout::Layouts` -- so this
    /// just loops every mapped output and applies that output's own tree
    /// into that output's own (exclusive-zone-adjusted) area.
    ///
    /// A fullscreen window (`self.fullscreen`) keeps its `Layouts` slot the
    /// whole time it's fullscreen -- see `handlers/xdg_shell.rs` -- so this
    /// is also where that's reconciled: its slot's rect gets overridden to
    /// the *full* output geometry (ignoring gaps and exclusive zones, unlike
    /// every other rect here) rather than removed from the tree and
    /// reinserted later. A pseudo-tiled window (`self.spatial.workspaces.pseudo_tiled`, see
    /// `toggle_pseudo_tile`) gets the same treatment on a smaller scale:
    /// its slot's rect is shrunk to `config.pseudo_tile_scale` of itself,
    /// centered, rather than filling the tile. Fullscreen always wins if a
    /// window is somehow both.
    pub fn retile(&mut self) {
        self.retile_with_viscosity(false, None);
    }

    /// Interactive tiled resize/drop path. It shares every layout and
    /// protocol-state operation with `retile`, changing only the short-lived
    /// render follower chosen for geometry that moved under the pointer.
    pub(crate) fn retile_viscous(&mut self) {
        self.retile_with_viscosity(true, None);
    }

    /// Same as `retile`, but withholds the tiled-size configure for one
    /// surface. `map_toplevel` calls this instead of `retile` when a
    /// window rule (float/pin/maximize/pseudo-tile/the auto-float
    /// heuristic) is about to immediately re-tile it again: without this,
    /// the client received a tiled-size configure here and a
    /// differently-sized one moments later from that conversion, and a
    /// terminal visibly re-flows its text grid between the two. Bookkeeping
    /// (`space.map_element`, staged pending state) still runs as normal --
    /// `toggle_floating`/`toggle_pseudo_tile` need the former to find the
    /// window at all, and the latter is harmless since the conversion's own
    /// `with_pending_state` call overwrites it before anything is sent.
    pub(crate) fn retile_skip_first_configure(&mut self, skip: &WlSurface) {
        self.retile_with_viscosity(false, Some(skip));
    }

    pub(in crate::tide_core::state) fn retile_filtered(
        &mut self,
        interactive: bool,
        skip_configure_for: Option<&WlSurface>,
        scoped_output: Option<&str>,
    ) {
        self.spatial.workspaces.layout.scroll.config = (self.spatial.engine.projection()
            == Some(crate::config::WorkspaceProjection::Scroll))
        .then_some(self.config.scroll);
        self.spatial.workspaces.layout.scroll.fullscreen_extents =
            if self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll)
            {
                self.fullscreen
                    .iter()
                    .filter_map(|(surface, entry)| {
                        if !self.spatial.workspaces.layout.contains(surface) {
                            return None;
                        }
                        let output = self.output_by_name(&entry.output)?;
                        let geometry = self.space.output_geometry(&output)?;
                        let extent = match self.config.scroll.orientation {
                            crate::scroll::Orientation::Horizontal => geometry.size.w,
                            crate::scroll::Orientation::Vertical => geometry.size.h,
                        };
                        Some((surface.clone(), f64::from(extent)))
                    })
                    .collect()
            } else {
                HashMap::new()
            };
        self.physics.buoyancy_dirty = true;
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            self.retile_ocean(skip_configure_for);
            return;
        }
        let outputs: Vec<Output> = self
            .space
            .outputs()
            .filter(|output| scoped_output.is_none_or(|name| output.name() == name))
            .cloned()
            .collect();
        for output in &outputs {
            let Some(area) = self.output_tiling_area(output) else {
                continue;
            };
            let full_output_geo = self.space.output_geometry(output);
            let workspace = self
                .spatial
                .workspaces
                .layout
                .active_workspace(&output.name());

            let gaps = self.gaps_for(&output.name(), workspace);
            // A touchpad strip swipe pans freely; it settles on release.
            let swiping = matches!(
                &self.input.compositor_gesture,
                Some(super::CompositorGesture::Scroll { output: name, .. }) if *name == output.name()
            );
            self.spatial.workspaces.layout.prepare_scroll(
                &output.name(),
                workspace,
                area,
                gaps,
                !swiping,
            );
            self.anchor_scroll_floaters(&output.name(), workspace);
            self.rescue_scroll_floaters(&output.name(), workspace, area, gaps);
            let window_count = self
                .spatial
                .workspaces
                .layout
                .window_count(&output.name(), workspace);
            let target_aspect = area.size.w as f32 / (area.size.h as f32).max(1.0);
            self.spatial.workspaces.layout.refresh_cascade_state(
                &output.name(),
                workspace,
                window_count,
                target_aspect,
            );
            for (window, mut rect) in
                self.spatial
                    .workspaces
                    .layout
                    .layout(&output.name(), workspace, area, gaps)
            {
                if let Some(surface) = window.toplevel().map(|t| t.wl_surface().clone()) {
                    if let (Some(entry), Some(full)) =
                        (self.fullscreen.get(&surface), full_output_geo)
                    {
                        if entry.output == output.name() {
                            if self.spatial.engine.projection()
                                == Some(crate::config::WorkspaceProjection::Scroll)
                            {
                                let gap = gaps
                                    .max(0)
                                    .min(area.size.w.min(area.size.h).saturating_sub(1) / 2);
                                let translation = match self.config.scroll.orientation {
                                    crate::scroll::Orientation::Horizontal => (
                                        i64::from(rect.loc.x)
                                            - i64::from(area.loc.x)
                                            - i64::from(gap),
                                        0,
                                    ),
                                    crate::scroll::Orientation::Vertical => (
                                        0,
                                        i64::from(rect.loc.y)
                                            - i64::from(area.loc.y)
                                            - i64::from(gap),
                                    ),
                                };
                                let x = (i64::from(full.loc.x) + translation.0).clamp(
                                    i64::from(i32::MIN),
                                    i64::from(i32::MAX - full.size.w.max(1)),
                                ) as i32;
                                let y = (i64::from(full.loc.y) + translation.1).clamp(
                                    i64::from(i32::MIN),
                                    i64::from(i32::MAX - full.size.h.max(1)),
                                ) as i32;
                                rect = Rectangle::new((x, y).into(), full.size);
                            } else {
                                rect = full;
                            }
                        }
                    } else if self.spatial.workspaces.pseudo_tiled.contains(&surface) {
                        rect = crate::layout::scale_centered(rect, self.config.pseudo_tile_scale);
                    } else {
                        rect = self.group_tab_reserve(&surface, rect);
                    }
                }
                tracing::trace!(?rect, output = output.name(), "Tiling window");
                if let Some(toplevel) = window.toplevel() {
                    toplevel.with_pending_state(|state| {
                        state.size = Some(rect.size);
                    });
                    if skip_configure_for != Some(toplevel.wl_surface()) {
                        toplevel.send_pending_configure();
                    }
                    // Remember the size this tile promises the client, so
                    // `note_tiled_size_refusal` can tell a client that is
                    // still catching up to it from one that will never take
                    // it. A changed expected size also resets any running
                    // refusal streak: a fresh configure deserves a fresh
                    // grace period.
                    let surface = toplevel.wl_surface().clone();
                    let changed = self
                        .expected_tiled_size
                        .insert(surface.clone(), rect.size)
                        .is_some_and(|old| old != rect.size);
                    if changed {
                        self.tiled_size_refusals.remove(&surface);
                    }
                }
                if let Some(surface) = window.toplevel().map(|t| t.wl_surface().clone()) {
                    if let Some(old_location) = self.space.element_location(&window) {
                        let old_rect = Rectangle::new(old_location, window.geometry().size);
                        if old_rect != rect {
                            let viscous = (interactive
                                || self.physics.window_viscosity.contains_key(&surface))
                                && self.retarget_window_viscosity(&surface, rect);
                            if matches!(
                                self.input.compositor_gesture,
                                Some(CompositorGesture::Scroll { .. })
                            ) {
                                self.render.motion.window_move_animations.remove(&surface);
                            } else if !viscous {
                                self.start_window_move_animation(&surface, old_rect, rect);
                            }
                        }
                    }
                }
                self.set_window_fractional_scale(&window, output);
                self.space.map_element(window, rect.loc, false);
            }

            // A *floating* fullscreen window isn't in `self.spatial.workspaces.layout` at all,
            // so the loop above never sees it -- map it to the full output
            // geometry directly.
            if let Some(full) = full_output_geo {
                let floating_fullscreen: Vec<Window> = self
                    .space
                    .elements()
                    .filter(|w| {
                        w.toplevel().is_some_and(|t| {
                            let surface = t.wl_surface();
                            !self.spatial.workspaces.layout.contains(surface)
                                && self
                                    .fullscreen
                                    .get(surface)
                                    .is_some_and(|e| e.output == output.name())
                        })
                    })
                    .cloned()
                    .collect();
                for window in floating_fullscreen {
                    if let Some(toplevel) = window.toplevel() {
                        toplevel.with_pending_state(|state| {
                            state.states.set(xdg_toplevel::State::Fullscreen);
                            state.states.unset(xdg_toplevel::State::Maximized);
                            state.states.unset(xdg_toplevel::State::Resizing);
                            state.size = Some(full.size);
                        });
                        toplevel.send_pending_configure();
                    }
                    self.set_window_fractional_scale(&window, output);
                    self.space.map_element(window, full.loc, false);
                }
            }

            // Floating maximized windows also live outside Layouts. Keep
            // them reconciled to the current non-exclusive tiling area so a
            // bar/output geometry change cannot leave stale size/location.
            let maximized_rect = crate::layout::inset(area, gaps);
            let floating_maximized: Vec<Window> = self
                .space
                .elements()
                .filter(|window| {
                    window.toplevel().is_some_and(|toplevel| {
                        let surface = toplevel.wl_surface();
                        !self.spatial.workspaces.layout.contains(surface)
                            && !self.fullscreen.contains_key(surface)
                            && self
                                .maximized
                                .get(surface)
                                .is_some_and(|entry| entry.output == output.name())
                    })
                })
                .cloned()
                .collect();
            for window in floating_maximized {
                if let Some(toplevel) = window.toplevel() {
                    // Windowed fullscreen keeps the client-facing Fullscreen
                    // state; only the size follows the maximize area.
                    let windowed = self.windowed_fullscreen.contains(toplevel.wl_surface());
                    toplevel.with_pending_state(|state| {
                        if windowed {
                            state.states.set(xdg_toplevel::State::Fullscreen);
                            state.states.unset(xdg_toplevel::State::Maximized);
                        } else {
                            state.states.set(xdg_toplevel::State::Maximized);
                            state.states.unset(xdg_toplevel::State::Fullscreen);
                        }
                        state.states.unset(xdg_toplevel::State::Resizing);
                        state.size = Some(maximized_rect.size);
                    });
                    toplevel.send_pending_configure();
                }
                self.set_window_fractional_scale(&window, output);
                self.space.map_element(window, maximized_rect.loc, false);
            }

            // Floating ownership survives inactive workspaces, unlike
            // `Space`. Reconcile every tagged window so hidden floaters and
            // saved fullscreen/maximize geometry cannot retain a stale scale
            // or become unreachable after the logical output shrinks.
            if let Some(full) = full_output_geo {
                let floating: Vec<(WlSurface, Window)> = self
                    .spatial
                    .workspaces
                    .floating_workspace
                    .iter()
                    .filter(|(_, tag)| tag.output == output.name())
                    .map(|(surface, tag)| (surface.clone(), tag.window.clone()))
                    .collect();
                for (surface, window) in floating {
                    // A shown window takes the scale of the output it is
                    // actually displayed on. A pinned window's tag can
                    // still name the output it was pinned on (see
                    // `toggle_pin`), and using it made a pinned window on
                    // another monitor flip to that monitor's scale on
                    // every retile -- visible as content briefly drawn
                    // too small during workspace switches.
                    let scale_output = self
                        .output_for_window(&window)
                        .unwrap_or_else(|| output.clone());
                    self.set_window_fractional_scale(&window, &scale_output);
                    let bounds = self.floating_bounds(&surface, full);
                    let restore_bounds = if self
                        .fullscreen
                        .get(&surface)
                        .is_some_and(|entry| entry.was_pinned)
                    {
                        full
                    } else {
                        bounds
                    };

                    if let Some(tag) = self.spatial.workspaces.floating_workspace.get_mut(&surface)
                    {
                        tag.rect = clamp_rect_visible(tag.rect, bounds);
                    }
                    if let Some(entry) = self.fullscreen.get_mut(&surface) {
                        if let Some(rect) = &mut entry.restore_rect {
                            *rect = clamp_rect_visible(*rect, restore_bounds);
                        }
                    }
                    if let Some(entry) = self.maximized.get_mut(&surface) {
                        entry.restore_rect = clamp_rect_visible(entry.restore_rect, restore_bounds);
                    }

                    if !self.fullscreen.contains_key(&surface)
                        && !self.maximized.contains_key(&surface)
                        && self.window_is_visible(&surface)
                    {
                        let current = self.space.element_geometry(&window).or_else(|| {
                            self.spatial
                                .workspaces
                                .floating_workspace
                                .get(&surface)
                                .map(|tag| tag.rect)
                        });
                        if let Some(current) = current {
                            let clamped = clamp_rect_visible(current, bounds);
                            if let Some(tag) =
                                self.spatial.workspaces.floating_workspace.get_mut(&surface)
                            {
                                tag.rect = clamped;
                            }
                            if clamped.loc != current.loc {
                                self.space.map_element(window, clamped.loc, false);
                            }
                        }
                    }
                }
            }
        }

        // Space::map_element always re-raises the element it touches (even
        // with activate: false), so the loop above just knocked every
        // floating window behind the tiled layer it re-stacked. Floating
        // windows should stay on top, normal WM convention, so restore that
        // (preserving floating windows' own relative order) every time.
        let floating: Vec<Window> = self
            .space
            .elements()
            .filter(|w| {
                w.toplevel()
                    .map(|t| !self.spatial.workspaces.layout.contains(t.wl_surface()))
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        for window in floating {
            self.space.raise_element(&window, false);
        }

        // Same invariant one level up: a fullscreen window (tiled or
        // floating) should sit above every other window on its output,
        // including floating ones, so it needs its own re-raise pass after
        // the one above.
        let fullscreen: Vec<Window> = self
            .space
            .elements()
            .filter(|w| {
                w.toplevel()
                    .is_some_and(|t| self.fullscreen.contains_key(t.wl_surface()))
            })
            .cloned()
            .collect();
        for window in fullscreen {
            self.space.raise_element(&window, false);
        }

        self.queue_scroll_pointer_refresh();
        #[cfg(debug_assertions)]
        self.assert_state_invariants();
        self.request_redraw();
    }

    #[cfg(debug_assertions)]
    pub(super) fn assert_state_invariants(&self) {
        for surface in &self.spatial.workspaces.pinned {
            debug_assert!(
                self.spatial
                    .workspaces
                    .floating_workspace
                    .contains_key(surface),
                "pinned window must remain floating"
            );
            debug_assert!(
                !self.fullscreen.contains_key(surface),
                "fullscreen must suspend actual pin membership"
            );
        }
        for surface in &self.spatial.workspaces.pseudo_tiled {
            debug_assert!(
                self.spatial.workspaces.layout.contains(surface),
                "pseudo-tiled window must remain in Layouts"
            );
        }
        for (surface, maximized) in &self.maximized {
            debug_assert!(
                self.spatial
                    .workspaces
                    .floating_workspace
                    .contains_key(surface),
                "maximized restore state only applies to floating windows"
            );
            debug_assert_eq!(
                self.spatial
                    .workspaces
                    .floating_workspace
                    .get(surface)
                    .map(|tag| &tag.output),
                Some(&maximized.output),
                "maximized output must match floating ownership"
            );
        }

        for surface in self.foreign_toplevels.keys() {
            debug_assert!(
                !self.unmapped_toplevels.contains_key(surface),
                "foreign-toplevel handle must not outlive the mapped state"
            );
        }

        let mut fullscreen_outputs = HashSet::new();
        for (surface, entry) in &self.fullscreen {
            debug_assert!(
                fullscreen_outputs.insert(&entry.output),
                "at most one fullscreen window may own an output"
            );
            if !self.unmapped_toplevels.contains_key(surface) {
                if let Some(owner) = self.preferred_output_for_toplevel(surface) {
                    debug_assert_eq!(
                        owner, entry.output,
                        "fullscreen output must match mapped ownership"
                    );
                }
            }
        }
    }
}
