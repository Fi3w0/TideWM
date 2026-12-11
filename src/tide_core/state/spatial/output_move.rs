//! Moving windows to another output.

use std::time::Duration;

use smithay::{
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle, SERIAL_COUNTER},
};

use crate::config::Direction;

use super::super::{clamp_rect_visible, Tide};

impl Tide {
    pub(crate) fn move_focused_window_to_monitor_direction(&mut self, direction: Direction) {
        let Some(from) = self
            .focused_window_surface()
            .and_then(|surface| self.window_monitor(&surface))
        else {
            return;
        };
        if let Some(to) = self.monitor_in_direction_from(&from, direction) {
            self.move_focused_window_to_monitor(&to);
        }
    }

    /// Explicit keyboard/IPC transfer: destination active workspace, focus
    /// and pointer follow. Unlike hotplug recall, workspace numbers need not
    /// match. Fullscreen/maximize remain overrides over the moved normal slot.
    pub(crate) fn move_focused_window_to_monitor(&mut self, to: &Output) {
        if self.monitor_action_blocked() {
            return;
        }
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        let Some(from) = self.window_monitor(&surface) else {
            return;
        };
        if from == *to {
            return;
        }
        let (Some(from_geo), Some(to_geo), Some(window)) = (
            self.space.output_geometry(&from),
            self.space.output_geometry(to),
            self.mapped_toplevel_window(&surface),
        ) else {
            return;
        };
        let ocean = self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean;
        let tiled = self.spatial_is_tiled(&surface);
        let normal_rect = if ocean {
            self.spatial.ocean.floating_rect(&surface)
        } else {
            self.spatial
                .workspaces
                .floating_workspace
                .get(&surface)
                .map(|tag| {
                    if self.fullscreen.contains_key(&surface)
                        || self.maximized.contains_key(&surface)
                    {
                        tag.rect
                    } else {
                        self.space.element_geometry(&window).unwrap_or(tag.rect)
                    }
                })
        };
        if !tiled && normal_rect.is_none() {
            return;
        }
        let to_name = to.name();
        let workspace = self.spatial.workspaces.layout.active_workspace(&to_name);
        let area = self.output_tiling_area(to).unwrap_or(to_geo);
        let (from_origin, to_origin, bounds) = if ocean {
            let source = self.spatial.ocean.camera(&from.name());
            let target = self.spatial.ocean.camera(&to_name);
            let zoom = target.zoom.max(0.05);
            let bounds = Rectangle::new(
                (
                    (target.origin.x + (f64::from(area.loc.x) - f64::from(to_geo.loc.x)) / zoom)
                        .round() as i32,
                    (target.origin.y + (f64::from(area.loc.y) - f64::from(to_geo.loc.y)) / zoom)
                        .round() as i32,
                )
                    .into(),
                (
                    (f64::from(area.size.w) / zoom).round().max(1.0) as i32,
                    (f64::from(area.size.h) / zoom).round().max(1.0) as i32,
                )
                    .into(),
            );
            (
                (source.origin.x, source.origin.y),
                (target.origin.x, target.origin.y),
                bounds,
            )
        } else {
            (
                (f64::from(from_geo.loc.x), f64::from(from_geo.loc.y)),
                (f64::from(to_geo.loc.x), f64::from(to_geo.loc.y)),
                area,
            )
        };
        // Preserve logical size and camera/output-relative position. Widen
        // before subtracting arbitrary output coordinates; float casts saturate.
        let relocate = |mut rect: Rectangle<i32, Logical>| {
            rect.loc = (
                (f64::from(rect.loc.x) - from_origin.0 + to_origin.0).round() as i32,
                (f64::from(rect.loc.y) - from_origin.1 + to_origin.1).round() as i32,
            )
                .into();
            clamp_rect_visible(rect, bounds)
        };
        let scroll_width = self
            .spatial
            .workspaces
            .layout
            .output_of(&surface)
            .zip(self.spatial.workspaces.layout.workspace_of(&surface))
            .and_then(|(output, workspace)| {
                self.spatial
                    .workspaces
                    .layout
                    .scroll_columns(output, workspace)
                    .into_iter()
                    .find(|column| column.windows.contains(&surface))
                    .map(|column| column.width)
            });
        if self.fullscreen.contains_key(&surface)
            || self.spatial.engine.projection() != Some(crate::config::WorkspaceProjection::Scroll)
        {
            let previous = self
                .fullscreen
                .iter()
                .find(|(other, entry)| *other != &surface && entry.output == to_name)
                .map(|(other, _)| other.clone());
            if let Some(previous) = previous {
                if let Some(toplevel) = self
                    .mapped_toplevel_window(&previous)
                    .and_then(|window| window.toplevel().cloned())
                {
                    self.do_unfullscreen(&toplevel);
                } else {
                    self.fullscreen.remove(&previous);
                }
            }
        }
        if let Some(entry) = self.fullscreen.get_mut(&surface) {
            entry.output = to_name.clone();
            entry.restore_rect = entry.restore_rect.map(relocate);
        }
        if let Some(entry) = self.maximized.get_mut(&surface) {
            entry.output = to_name.clone();
            entry.restore_rect = relocate(entry.restore_rect);
        }
        let mut moved_surfaces = vec![surface.clone()];
        if tiled {
            // Validated above; this core also moves parked tabs and pins.
            if let Some(members) = self.transfer_tiled_window_to_output(&surface, to, None) {
                moved_surfaces = members;
            }
            if let Some(width) = scroll_width {
                self.spatial
                    .workspaces
                    .layout
                    .scroll
                    .resize(surface.clone(), width);
            }
        } else if let Some(rect) = normal_rect.map(relocate) {
            if ocean {
                self.spatial.ocean.transfer_floating_to_output(
                    &surface,
                    &to_name,
                    rect,
                    to_geo.size,
                );
            } else if let Some(tag) = self.spatial.workspaces.floating_workspace.get_mut(&surface) {
                tag.output = to_name.clone();
                tag.workspace = workspace;
                tag.rect = rect;
                self.space.map_element(window.clone(), rect.loc, false);
            }
            if let Some(pin) = self.spatial.workspaces.output_pins.get_mut(&surface) {
                *pin = to_name.clone();
            }
        }
        self.physics.window_float_bodies.remove(&surface);
        self.physics.window_viscosity.remove(&surface);
        self.render.motion.window_move_animations.remove(&surface);
        self.refresh_window_opacity_and_glass_for(&surface);
        // A floated override was mapped at its moved normal rect above.
        // Drop its old output membership before retile checks ownership.
        self.refresh_space();
        self.retile();
        // Classic hit-testing uses Space's cached output membership. Refresh
        // before the pointer handoff rather than waiting for the next frame.
        self.refresh_space();
        // Ocean may insert into an existing reef outside the destination's
        // current view. Follow the ordinary directional-focus policy: leave
        // a visible tile alone, reveal an off-camera tile on that camera only.
        if ocean && tiled && !self.fullscreen.contains_key(&surface) {
            let visible = self.render_placements(to).is_some_and(|placements| {
                placements.iter().any(|placement| {
                    placement.surface() == Some(&surface)
                        && self.placement_input_rect(placement).overlaps(to_geo)
                })
            });
            if !visible {
                if let Some(rect) = self.spatial.ocean.world_rect(
                    &surface,
                    self.config.gaps,
                    self.config.bsp_split_bias,
                ) {
                    self.spatial.ocean.center_on_rect(
                        &to_name,
                        to_geo.size,
                        rect,
                        Duration::from_millis(self.config.ocean.camera_animation_ms),
                        self.config.ocean.camera_sway,
                    );
                    self.retile();
                }
            }
        }
        // Ocean's normal floating world rect remains the restore geometry;
        // explicitly configure output-sized overrides at the destination.
        if let Some(toplevel) = window.toplevel() {
            let size = if self.fullscreen.contains_key(&surface) {
                Some(to_geo.size)
            } else if self.maximized.contains_key(&surface) {
                Some(crate::layout::inset(area, self.gaps_for(&to_name, workspace)).size)
            } else {
                normal_rect.map(|rect| rect.size)
            };
            if let Some(size) = size {
                toplevel.with_pending_state(|state| state.size = Some(size));
                toplevel.send_pending_configure();
            }
        }
        self.set_window_fractional_scale(&window, to);
        self.focus_window(Some(surface.clone()), SERIAL_COUNTER.next_serial());
        self.warp_pointer_to_monitor(to);
        self.refresh_ext_workspaces();
        for surface in moved_surfaces {
            self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
        }
    }

    /// Completes a cross-monitor tile drop onto the destination's visible
    /// tree. Group tabs travel together; pointer callbacks supply the target
    /// and never need to lock/query the pointer again during release.
    pub(crate) fn move_tiled_window_to_output(
        &mut self,
        surface: &WlSurface,
        to: &Output,
        target: Option<&WlSurface>,
    ) -> bool {
        if !self.window_is_visible(surface)
            || self.fullscreen.contains_key(surface)
            || self.maximized.contains_key(surface)
        {
            return false;
        }
        let Some(members) = self.transfer_tiled_window_to_output(surface, to, target) else {
            return false;
        };
        self.refresh_ext_workspaces();
        for surface in members {
            self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
        }
        true
    }

    /// Ownership transfer shared by pointer drops, window and column moves.
    /// Callers publish returned members; column moves first rebuild the whole
    /// destination column. Pointer-drop eligibility stays in its wrapper.
    pub(in crate::tide_core::state) fn transfer_tiled_window_to_output(
        &mut self,
        surface: &WlSurface,
        to: &Output,
        target: Option<&WlSurface>,
    ) -> Option<Vec<WlSurface>> {
        let geometry = self.space.output_geometry(to)?;
        let name = to.name();
        let workspace = self.spatial.workspaces.layout.active_workspace(&name);
        let window = match self.spatial.engine.ownership() {
            crate::config::SpatialOwnership::Workspaces => {
                let window = self.spatial.workspaces.layout.window_of(surface)?;
                let target = target.filter(|target| {
                    self.spatial.workspaces.layout.output_of(target) == Some(name.as_str())
                        && self.spatial.workspaces.layout.workspace_of(target) == Some(workspace)
                });
                self.spatial.workspaces.layout.remove(surface);
                self.spatial
                    .workspaces
                    .layout
                    .insert(&name, workspace, window.clone(), target);
                window
            }
            crate::config::SpatialOwnership::Ocean => {
                self.spatial
                    .ocean
                    .move_tiled_to_output(surface, &name, geometry.size, target)?
            }
        };
        let members = if let Some(index) = self.group_of(surface) {
            let group = &mut self.groups[index];
            group.output = name.clone();
            group.workspace = workspace;
            group.strip = None;
            group
                .members
                .iter()
                .map(|member| (member.surface.clone(), member.parked_window.clone()))
                .collect::<Vec<_>>()
        } else {
            vec![(surface.clone(), None)]
        };
        self.set_window_fractional_scale(&window, to);
        let mut moved = Vec::with_capacity(members.len());
        for (member, parked) in members {
            if let Some(pin) = self.spatial.workspaces.output_pins.get_mut(&member) {
                *pin = name.clone();
            }
            if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
                self.spatial.ocean.set_entry_output(&member, name.clone());
            }
            if let Some(parked) = parked {
                self.set_window_fractional_scale(&parked, to);
            }
            self.refresh_window_opacity_and_glass_for(&member);
            moved.push(member);
        }
        Some(moved)
    }

    /// Moves exactly `surface` to `to`, wherever it currently lives --
    /// the single-surface counterpart to `migrate_output_windows`'s bulk
    /// per-output move, reusing the same idioms (tiled: `Layouts::remove`
    /// and `insert`, letting the caller's `retile()` reconcile Space the same
    /// way `move_to_workspace` does; floating: retag + translate by the
    /// output-origin delta + explicit map/unmap; fullscreen/maximized:
    /// `move_to_output` plus the same per-output exclusivity demotion
    /// `migrate_output_windows`/`swap_workspaces` already take). Used by
    /// `recall_pinned_windows_to`. No-op if `surface` isn't currently tiled
    /// or floating anywhere, or is already on `to`. Acknowledged gap: unlike
    /// `migrate_output_windows`, this doesn't re-send a fullscreen client's
    /// configure at the destination output's exact size -- a recalled
    /// fullscreen-pinned window keeps its old buffer size until some later
    /// event (focus change, an explicit fullscreen toggle) triggers a
    /// resize. Narrow enough (pinned *and* fullscreen *and* mid-recall) not
    /// to be worth the extra plumbing here; revisit if it's ever hit for
    /// real.
    pub(in crate::tide_core::state) fn move_window_to_output(
        &mut self,
        surface: &WlSurface,
        to: &Output,
    ) {
        let to_name = to.name();
        let from_name = self
            .spatial
            .workspaces
            .layout
            .output_of(surface)
            .map(str::to_string)
            .or_else(|| {
                self.spatial
                    .workspaces
                    .floating_workspace
                    .get(surface)
                    .map(|tag| tag.output.clone())
            });
        let Some(from_name) = from_name else {
            return;
        };
        if from_name == to_name {
            return;
        }
        let from_geometry = self
            .output_by_name(&from_name)
            .and_then(|output| self.space.output_geometry(&output));
        let to_geometry = self.space.output_geometry(to);
        let to_bounds = self.output_tiling_area(to).or(to_geometry);
        let delta = match (from_geometry, to_geometry) {
            (Some(from), Some(geo)) => Some(geo.loc - from.loc),
            _ => None,
        };

        // Fullscreen is exclusive per output -- demote whatever's already
        // fullscreen on the destination first, same precaution
        // `migrate_output_windows`/`swap_workspaces` take.
        if self.fullscreen.contains_key(surface) {
            let destination_owner = self
                .fullscreen
                .iter()
                .find(|(other, entry)| *other != surface && entry.output == to_name)
                .map(|(other, _)| other.clone());
            if let Some(owner) = destination_owner {
                let toplevel = self
                    .mapped_toplevel_window(&owner)
                    .and_then(|window| window.toplevel().cloned());
                if let Some(toplevel) = toplevel {
                    self.do_unfullscreen(&toplevel);
                } else {
                    self.fullscreen.remove(&owner);
                }
            }
        }
        if let Some(entry) = self.fullscreen.get_mut(surface) {
            entry.move_to_output(to_name.clone(), delta);
            if let (Some(rect), Some(bounds)) = (&mut entry.restore_rect, to_bounds) {
                *rect = clamp_rect_visible(*rect, bounds);
            }
        }
        if let Some(entry) = self.maximized.get_mut(surface) {
            entry.move_to_output(to_name.clone(), delta);
            if let Some(bounds) = to_bounds {
                entry.restore_rect = clamp_rect_visible(entry.restore_rect, bounds);
            }
        }

        if let Some(window) = self.spatial.workspaces.layout.window_of(surface) {
            let workspace = self
                .spatial
                .workspaces
                .layout
                .workspace_of(surface)
                .unwrap_or_else(|| self.spatial.workspaces.layout.active_workspace(&from_name));
            self.spatial.workspaces.layout.remove(surface);
            self.spatial
                .workspaces
                .layout
                .insert(&to_name, workspace, window.clone(), None);
            if workspace == self.spatial.workspaces.layout.active_workspace(&to_name) {
                self.set_window_fractional_scale(&window, to);
            } else {
                self.space.unmap_elem(&window);
            }
        } else if self
            .spatial
            .workspaces
            .floating_workspace
            .contains_key(surface)
        {
            let was_visible = self.window_is_visible(surface);
            let live_rect = was_visible
                .then(|| {
                    let window = self
                        .spatial
                        .workspaces
                        .floating_workspace
                        .get(surface)?
                        .window
                        .clone();
                    self.space.element_geometry(&window)
                })
                .flatten();
            let (window, workspace, loc) = {
                let tag = self
                    .spatial
                    .workspaces
                    .floating_workspace
                    .get_mut(surface)
                    .unwrap();
                if !self.fullscreen.contains_key(surface) && !self.maximized.contains_key(surface) {
                    if let Some(rect) = live_rect {
                        tag.rect = rect;
                    }
                }
                tag.output = to_name.clone();
                if let Some(delta) = delta {
                    tag.rect.loc += delta;
                }
                if let Some(bounds) = to_bounds {
                    tag.rect = clamp_rect_visible(tag.rect, bounds);
                }
                (tag.window.clone(), tag.workspace, tag.rect.loc)
            };
            if self.spatial.workspaces.pinned.contains(surface)
                || workspace == self.spatial.workspaces.layout.active_workspace(&to_name)
            {
                self.space.map_element(window.clone(), loc, false);
                self.set_window_fractional_scale(&window, to);
            } else {
                self.space.unmap_elem(&window);
            }
        }
        #[cfg(feature = "screencast")]
        self.refresh_screencast_windows();
    }
}
