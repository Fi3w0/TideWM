//! Floating windows: toggling, pseudo-tiling, hidden tiles and following their output.

use smithay::{
    desktop::Window,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Point, Rectangle},
};

use super::super::{is_window, saturating_translate, stable_output_by_name, FloatingTag, Tide};

impl Tide {
    pub(in crate::tide_core::state) fn is_floating(&self, surface: &WlSurface) -> bool {
        self.spatial
            .workspaces
            .floating_workspace
            .contains_key(surface)
            || self.spatial.ocean.floating_rect(surface).is_some()
    }

    pub(in crate::tide_core::state) fn has_floating_windows(&self) -> bool {
        !self.spatial.workspaces.floating_workspace.is_empty()
            || self.spatial.ocean.floating_surfaces().next().is_some()
    }

    /// Toggles `surface` between tiled and floating. A window not tracked by
    /// `self.spatial.workspaces.layout` is, by definition, floating (this is also what gates
    /// `move_request`/`resize_request` in `handlers/xdg_shell.rs`), so there's
    /// no separate floating-window set to keep in sync.
    ///
    /// Untiling keeps the window's current geometry (no jump); retiling
    /// snaps it into whatever slot the layout gives it, same as any other
    /// tiled window.
    pub fn toggle_floating(&mut self, surface: &WlSurface) {
        let is_tiled = if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
        {
            self.spatial.ocean.is_tiled(surface)
        } else {
            self.spatial.workspaces.layout.contains(surface)
        };
        if is_tiled && self.group_of(surface).is_some() {
            // Groups live in tiled leaves; leave the group first so parked
            // tabs promote into the slot instead of becoming orphaned.
            self.ungroup(surface);
        }
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            let was_tiled = self.spatial.ocean.is_tiled(surface);
            let changed = if was_tiled {
                self.spatial.ocean.make_floating(
                    surface,
                    self.config.gaps,
                    self.config.bsp_split_bias,
                )
            } else {
                let Some(output) = self.primary_output() else {
                    return;
                };
                let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
                    return;
                };
                let focused = self.focused_window_surface();
                self.spatial.ocean.make_tiled(
                    surface,
                    &output.name(),
                    viewport,
                    focused.as_ref(),
                    self.config.gaps,
                    self.config.bsp_split_bias,
                )
            };
            if changed {
                self.physics.buoyancy_dirty = true;
                if !was_tiled {
                    self.physics.window_float_ambient.remove(surface);
                    self.physics.window_currents.remove(surface);
                    self.input.floating_dragging.remove(surface);
                    self.physics.window_buoyancy.remove(surface);
                }
                self.retile();
                if was_tiled {
                    self.enforce_floating_size_constraints(surface);
                    self.rescue_toggled_floating(surface);
                }
                self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged {
                    surface: surface.clone(),
                });
            }
            return;
        }
        let Some(window) = self
            .space
            .elements()
            .find(|w| {
                w.toplevel()
                    .map(|t| t.wl_surface() == surface)
                    .unwrap_or(false)
            })
            .cloned()
        else {
            return;
        };

        let was_tiled = self.spatial.workspaces.layout.contains(surface);
        if was_tiled {
            // `space` currently contains the fullscreen override geometry,
            // not the underlying tile geometry. If this is the first time a
            // tiled fullscreen window becomes floating, recover its normal
            // tile rect before removing it from the tree. Niri likewise
            // preserves separate windowed/floating geometry instead of
            // treating the fullscreen viewport as a restoration size.
            let normal_tile_rect =
                self.spatial
                    .workspaces
                    .layout
                    .output_of(surface)
                    .and_then(|output_name| {
                        let workspace = self.spatial.workspaces.layout.workspace_of(surface)?;
                        let output = self.output_by_name(output_name)?;
                        let area = self.output_tiling_area(&output)?;
                        self.spatial
                            .workspaces
                            .layout
                            .layout(
                                output_name,
                                workspace,
                                area,
                                self.gaps_for(output_name, workspace),
                            )
                            .into_iter()
                            .find_map(|(candidate, rect)| {
                                is_window(&candidate, surface).then_some(rect)
                            })
                    });

            // It's tiled, so by construction it's on its output's *active*
            // workspace (a hidden workspace's windows are never mapped) --
            // tag it with that before removing it from the tree, since
            // `switch_workspace` needs this tag for a floating window (a
            // tiled one's workspace is implicit in tree membership instead).
            if let Some(output) = self
                .spatial
                .workspaces
                .layout
                .output_of(surface)
                .map(str::to_string)
            {
                let workspace = self.spatial.workspaces.layout.active_workspace(&output);
                // Prefer an existing pre-fullscreen floating rect (it may be
                // surviving a floating -> tiled -> floating round trip), then
                // the underlying tile, and only finally the mapped geometry.
                // The final fallback can be fullscreen-sized, but is better
                // than losing the window entirely if output geometry vanished.
                let rect = self
                    .fullscreen
                    .get(surface)
                    .and_then(|entry| entry.restore_rect)
                    .or_else(|| {
                        (self.spatial.workspaces.pseudo_tiled.contains(surface)
                            && !self.fullscreen.contains_key(surface))
                        .then(|| self.space.element_geometry(&window))
                        .flatten()
                    })
                    .or(normal_tile_rect)
                    .or_else(|| self.space.element_geometry(&window))
                    .unwrap_or_else(|| Rectangle::new(Point::default(), window.geometry().size));
                if let Some(entry) = self.fullscreen.get_mut(surface) {
                    entry.remember_restore_rect(rect);
                }
                self.spatial.workspaces.floating_workspace.insert(
                    surface.clone(),
                    FloatingTag {
                        window: window.clone(),
                        output,
                        workspace,
                        rect,
                    },
                );
            }
            // Pseudo-tiling is a tiled placement mode, not a dormant flag to
            // report on a floating/pinned window or silently reactivate later.
            self.spatial.workspaces.pseudo_tiled.remove(surface);
            self.spatial.workspaces.layout.remove(surface);
            self.space.raise_element(&window, false);
        } else {
            // Tile on the output containing the floater, with the action
            // output as fallback when it is fully outside all outputs.
            let Some(output) = self
                .output_for_window(&window)
                .or_else(|| self.primary_output())
            else {
                return;
            };
            let focused = self.focused_window_surface();
            let workspace = self
                .spatial
                .workspaces
                .layout
                .active_workspace(&output.name());
            // Pinning requires floating state. Explicitly unpin before the
            // inverse transition so `pinned => floating` remains true even
            // when toggle_floating is invoked directly on a pinned window.
            self.spatial.workspaces.pinned.remove(surface);
            if let Some(entry) = self.fullscreen.get_mut(surface) {
                entry.was_pinned = false;
            }
            let was_maximized = self.maximized.remove(surface).is_some();
            crate::grabs::resize_grab::cancel(surface);
            if let Some(toplevel) = window.toplevel() {
                toplevel.with_pending_state(|state| {
                    if was_maximized {
                        state.states.unset(xdg_toplevel::State::Maximized);
                    }
                    state.states.unset(xdg_toplevel::State::Resizing);
                });
            }
            self.spatial.workspaces.layout.insert(
                &output.name(),
                workspace,
                window,
                focused.as_ref(),
            );
            // No longer floating, so no longer needs its own workspace tag.
            self.spatial.workspaces.floating_workspace.remove(surface);
            self.physics.window_float_ambient.remove(surface);
            self.physics.window_currents.remove(surface);
            self.input.floating_dragging.remove(surface);
            self.physics.window_buoyancy.remove(surface);
            self.physics.buoyancy_dirty = true;
        }

        self.physics.buoyancy_dirty = true;
        self.retile();
        if was_tiled {
            self.enforce_floating_size_constraints(surface);
            self.rescue_toggled_floating(surface);
        }
        self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged {
            surface: surface.clone(),
        });
    }

    /// Converts a just-mapped tiled window on a *hidden* Classic workspace
    /// to floating. The interactive `toggle_floating` path cannot do this:
    /// it looks the window up in `space.elements()` (a hidden workspace's
    /// windows are never mapped) and tags the float with the output's
    /// *active* workspace rather than the tree it actually came from. The
    /// window handle comes from `Layouts`, the rect from the slot the tree
    /// would have given it, and nothing touches `Space` -- the window
    /// becomes visible through `apply_workspace_switch`'s ordinary
    /// incoming-floating map when its workspace is shown.
    pub(crate) fn float_hidden_tiled_window(
        &mut self,
        surface: &WlSurface,
        output_name: &str,
        workspace: u32,
    ) {
        let Some(window) = self.spatial.workspaces.layout.window_of(surface) else {
            return;
        };
        let rect = self
            .output_by_name(output_name)
            .and_then(|output| self.output_tiling_area(&output))
            .and_then(|area| {
                self.spatial
                    .workspaces
                    .layout
                    .layout(
                        output_name,
                        workspace,
                        area,
                        self.gaps_for(output_name, workspace),
                    )
                    .into_iter()
                    .find_map(|(candidate, rect)| is_window(&candidate, surface).then_some(rect))
            })
            .unwrap_or_else(|| Rectangle::new(Point::default(), window.geometry().size));
        self.spatial.workspaces.pseudo_tiled.remove(surface);
        self.spatial.workspaces.layout.remove(surface);
        self.spatial.workspaces.floating_workspace.insert(
            surface.clone(),
            FloatingTag {
                window,
                output: output_name.to_string(),
                workspace,
                rect,
            },
        );
        self.physics.buoyancy_dirty = true;
        self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged {
            surface: surface.clone(),
        });
    }

    /// Toggles `surface` pseudo-tiled: stays in its `Layouts` slot (unlike
    /// floating), but `retile()` shrinks the rect it actually renders at
    /// to `config.pseudo_tile_scale` of the tile, centered within it,
    /// instead of filling it. No-op for a window that isn't tiled --
    /// pseudo-tiling only has meaning as a rect override on a real tile.
    pub fn toggle_pseudo_tile(&mut self, surface: &WlSurface) {
        if !self.spatial.workspaces.layout.contains(surface) {
            return;
        }
        if !self.spatial.workspaces.pseudo_tiled.remove(surface) {
            self.spatial.workspaces.pseudo_tiled.insert(surface.clone());
        }
        self.retile();
        self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged {
            surface: surface.clone(),
        });
    }

    /// Commits a visible floating window's live Space placement back into
    /// its durable ownership tag after an interactive move. In particular,
    /// crossing an output transfers it to that output's active workspace;
    /// otherwise later workspace actions would still treat it as belonging
    /// to the output where the drag began.
    ///
    /// `dropped` is true only at the end of an interactive move. A
    /// strip-anchored Scroll floater otherwise keeps its output: scrolling
    /// can leave its rect mostly over a neighbor's coordinates without it
    /// being shown there, and a plain commit must not hand it over.
    pub(crate) fn sync_visible_floating_window(&mut self, window: &Window, dropped: bool) {
        let Some(surface) = window
            .toplevel()
            .map(|toplevel| toplevel.wl_surface().clone())
        else {
            return;
        };
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            if self.fullscreen.contains_key(&surface)
                || self.maximized.contains_key(&surface)
                || self.spatial.ocean.floating_rect(&surface).is_none()
                || !self.window_is_visible(&surface)
            {
                return;
            }
            let Some(rect) = self.space.element_geometry(window) else {
                return;
            };
            self.spatial.ocean.set_floating_rect(&surface, rect);
            // Grab teardown already holds the pointer borrow; resolve output
            // from window geometry instead of calling `primary_output()`.
            if let Some(output) = self.output_for_window(window) {
                self.set_window_fractional_scale(window, &output);
                self.spatial.ocean.set_entry_output(&surface, output.name());
            }
            self.enforce_floating_size_constraints(&surface);
            return;
        }
        if self.fullscreen.contains_key(&surface)
            || self.maximized.contains_key(&surface)
            || !self
                .spatial
                .workspaces
                .floating_workspace
                .contains_key(&surface)
            || !self.window_is_visible(&surface)
        {
            return;
        }
        let Some(rect) = self.space.element_geometry(window) else {
            return;
        };
        // Grab teardown holds the pointer mutex. If the window overlaps no
        // output, retain its live owner or use a stable remaining output;
        // primary_output() would re-enter that mutex through its fallback.
        let keep_strip_owner = !dropped && self.scroll_strip_floater(&surface);
        let owner = (!keep_strip_owner)
            .then(|| self.output_for_window(window))
            .flatten()
            .or_else(|| {
                self.spatial
                    .workspaces
                    .floating_workspace
                    .get(&surface)
                    .and_then(|tag| self.output_by_name(&tag.output))
            })
            .or_else(|| stable_output_by_name(self.space.outputs()).cloned())
            .map(|output| {
                // The window may have just been dragged onto a different
                // output; its surfaces need to hear about that output's scale.
                self.set_window_fractional_scale(window, &output);
                let name = output.name();
                let workspace = self.spatial.workspaces.layout.active_workspace(&name);
                (name, workspace)
            });

        // A strip floater is drawn only on its owner, so a drop straddling
        // two outputs would leave part of it clipped: slide it fully onto
        // the owner (as far as it fits).
        let mut rect = rect;
        if dropped && self.scroll_strip_floater(&surface) {
            if let Some(bounds) = owner
                .as_ref()
                .and_then(|(name, _)| self.output_by_name(name))
                .and_then(|output| self.space.output_geometry(&output))
            {
                let fit = |loc: i32, size: i32, origin: i32, extent: i32| {
                    loc.clamp(origin, (origin + extent - size).max(origin))
                };
                let loc = Point::from((
                    fit(rect.loc.x, rect.size.w, bounds.loc.x, bounds.size.w),
                    fit(rect.loc.y, rect.size.h, bounds.loc.y, bounds.size.h),
                ));
                if loc != rect.loc {
                    rect.loc = loc;
                    self.space.map_element(window.clone(), loc, false);
                }
            }
        }
        let Some(tag) = self.spatial.workspaces.floating_workspace.get_mut(&surface) else {
            // The floating tag can vanish mid-commit if an unmap raced this
            // sync; never crash the compositor over a stale rect write.
            return;
        };
        tag.rect = rect;
        if let Some((output, workspace)) = owner {
            tag.output = output;
            tag.workspace = workspace;
        }
        self.refresh_window_opacity_and_glass_for(&surface);
    }

    /// Translates every floating window tagged to `output_name` by `delta`
    /// -- called when wlr-output-management (kanshi, wdisplays, ...) moves
    /// an output's logical position. `retile()` already repositions tiled
    /// windows for free (their tree is recomputed against the output's
    /// fresh area on the very next call); floating windows have no such
    /// automatic step, so without this they'd keep their old absolute
    /// coordinates after the output moved out from under them -- possibly
    /// landing on a different output, or off-screen entirely -- even
    /// though the client requesting the move was told it succeeded.
    ///
    /// Mirrors `swap_workspaces`' own visible-vs-hidden handling: a visible
    /// window's real position lives in `space` right now (`tag.rect` is
    /// stale until the next hide, same as `sync_visible_floating_window`'s
    /// doc comment explains), so that's what gets read and re-mapped; a
    /// hidden window has no `space` presence to read, so `tag.rect` itself
    /// -- the only place its position survives -- is what moves.
    pub(crate) fn translate_floating_windows_on_output(
        &mut self,
        output_name: &str,
        delta: Point<i32, Logical>,
    ) {
        let surfaces: Vec<WlSurface> = self
            .spatial
            .workspaces
            .floating_workspace
            .iter()
            .filter(|(_, tag)| tag.output == output_name)
            .map(|(surface, _)| surface.clone())
            .collect();
        for surface in surfaces {
            self.translate_floating_window(&surface, delta);
        }
    }

    /// Moves one floating window by `delta`, live position if visible,
    /// remembered one if hidden; see `translate_floating_windows_on_output`.
    pub(in crate::tide_core::state) fn translate_floating_window(
        &mut self,
        surface: &WlSurface,
        delta: Point<i32, Logical>,
    ) {
        let surface = surface.clone();
        let output_override =
            self.fullscreen.contains_key(&surface) || self.maximized.contains_key(&surface);
        if output_override {
            // The live Space rect is the fullscreen/maximized override,
            // not windowed geometry. Retile will derive that override
            // again from the output's new live geometry; only translate
            // the durable windowed restore records here.
            if let Some(tag) = self.spatial.workspaces.floating_workspace.get_mut(&surface) {
                tag.rect.loc = saturating_translate(tag.rect.loc, delta);
            }
        } else if self.window_is_visible(&surface) {
            let window = self
                .spatial
                .workspaces
                .floating_workspace
                .get(&surface)
                .unwrap()
                .window
                .clone();
            let Some(mut rect) = self.space.element_geometry(&window) else {
                return;
            };
            rect.loc = saturating_translate(rect.loc, delta);
            self.space.map_element(window, rect.loc, false);
            self.spatial
                .workspaces
                .floating_workspace
                .get_mut(&surface)
                .unwrap()
                .rect = rect;
        } else if let Some(tag) = self.spatial.workspaces.floating_workspace.get_mut(&surface) {
            tag.rect.loc = saturating_translate(tag.rect.loc, delta);
        }
        if let Some(entry) = self.fullscreen.get_mut(&surface) {
            if let Some(rect) = &mut entry.restore_rect {
                rect.loc = saturating_translate(rect.loc, delta);
            }
        }
        if let Some(entry) = self.maximized.get_mut(&surface) {
            entry.restore_rect.loc = saturating_translate(entry.restore_rect.loc, delta);
        }
    }
}
