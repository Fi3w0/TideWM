//! Windows leaving a removed output.

use std::collections::HashMap;

use smithay::reexports::{
    wayland_protocols::xdg::shell::server::xdg_toplevel,
    wayland_server::protocol::wl_surface::WlSurface,
};

use crate::{config::SpatialOwnership, workspace_home::OutputIdentity};

use super::super::{
    clamp_rect_visible, is_scratchpad_workspace, workspace_home::slots::workspace_transfer_slot,
    Tide,
};

impl Tide {
    /// Moves every window owned by `from_output` onto `to_output`. This runs
    /// while both outputs are still mapped, so floating restore rectangles
    /// can be translated between their global logical origins before the
    /// disconnected output disappears.
    ///
    /// Under Workspaces ownership (Classic and Scroll) each non-scratchpad
    /// workspace moves whole into a free slot on `to_output` (its own number
    /// when vacant, else the lowest free one), never merging into a populated
    /// workspace, so tree shape, Scroll metadata, floaters, Depth Deck entries
    /// and groups survive and can return when `from_output` reconnects (see
    /// `WorkspaceHomes`). Scratchpad workspaces and Ocean keep today's
    /// merge-by-number behaviour; Ocean homes are design-pending.
    ///
    /// A migrated workspace is not necessarily `to_output`'s active one. In
    /// that case its windows are explicitly unmapped here and remain
    /// reachable via `workspace:<N>`; leaving an element mapped at the dead
    /// output's old coordinates would make it visible on the wrong workspace
    /// and could leave keyboard focus pointing at unreachable content.
    pub(crate) fn migrate_output_windows(&mut self, from_output: &str, to_output: &str) {
        #[cfg(feature = "screencast")]
        if self
            .screencast_picker
            .as_ref()
            .is_some_and(|picker| picker.output_name() == from_output)
        {
            // The modal UI cannot remain usable after its output vanishes.
            // Dropping it sends a portal cancellation response.
            self.screencast_picker.take();
        }
        self.region_pick_output_removed(from_output);
        let from_output_handle = self.output_by_name(from_output);
        let from_geometry = from_output_handle
            .as_ref()
            .and_then(|output| self.space.output_geometry(output));
        let to_output_handle = self.output_by_name(to_output);
        let to_geometry = to_output_handle
            .as_ref()
            .and_then(|output| self.space.output_geometry(output));
        let to_bounds = to_output_handle
            .as_ref()
            .and_then(|output| self.output_tiling_area(output))
            .or(to_geometry);
        let delta = match (from_geometry, to_geometry) {
            (Some(from), Some(to)) => Some(to.loc - from.loc),
            _ => None,
        };
        let active_workspace = self.spatial.workspaces.layout.active_workspace(to_output);
        let workspaces_ownership = self.spatial.engine.ownership() == SpatialOwnership::Workspaces;

        let mut moved_surfaces: Vec<WlSurface> = Vec::new();
        let push_moved = |list: &mut Vec<WlSurface>, surface: &WlSurface| {
            if !list.contains(surface) {
                list.push(surface.clone());
            }
        };

        // Fullscreen is exclusive per output. If content from the removed
        // output is arriving, demote the destination's current owner before
        // retagging the source; otherwise debug builds trip the invariant and
        // release builds retain two contradictory protocol owners.
        let moving_fullscreen = self
            .fullscreen
            .iter()
            .find(|(_, entry)| entry.output == from_output)
            .map(|(surface, _)| surface.clone());
        if let Some(moving_surface) = moving_fullscreen.as_ref() {
            push_moved(&mut moved_surfaces, moving_surface);
            let destination_owner = self
                .fullscreen
                .iter()
                .find(|(surface, entry)| *surface != moving_surface && entry.output == to_output)
                .map(|(surface, _)| surface.clone());
            if let Some(surface) = destination_owner {
                let toplevel = self
                    .mapped_toplevel_window(&surface)
                    .and_then(|window| window.toplevel().cloned());
                if let Some(toplevel) = toplevel {
                    self.do_unfullscreen(&toplevel);
                } else {
                    self.fullscreen.remove(&surface);
                }
            }
        }
        if let Some(surface) = moving_fullscreen.as_ref() {
            if let Some(entry) = self.fullscreen.get_mut(surface) {
                entry.move_to_output(to_output.to_string(), delta);
                if let (Some(rect), Some(bounds)) = (&mut entry.restore_rect, to_bounds) {
                    *rect = clamp_rect_visible(*rect, bounds);
                }
            }
        }

        let moving_maximized: Vec<WlSurface> = self
            .maximized
            .iter()
            .filter(|(_, entry)| entry.output == from_output)
            .map(|(surface, _)| surface.clone())
            .collect();
        for surface in &moving_maximized {
            push_moved(&mut moved_surfaces, surface);
            if let Some(entry) = self.maximized.get_mut(surface) {
                entry.move_to_output(to_output.to_string(), delta);
                if let Some(bounds) = to_bounds {
                    entry.restore_rect = clamp_rect_visible(entry.restore_rect, bounds);
                }
            }
        }

        // Only Workspaces ownership moves whole workspaces and records homes.
        let mut slot_map: HashMap<u32, u32> = HashMap::new();
        if workspaces_ownership {
            let from_identity = from_output_handle
                .as_ref()
                .map(|output| self.output_identity(output))
                .or_else(|| {
                    self.spatial
                        .workspaces
                        .homes
                        .departed_identity(from_output)
                        .cloned()
                })
                .unwrap_or_else(|| OutputIdentity::connector_only(from_output));
            let native = to_output_handle
                .as_ref()
                .is_some_and(|to_out| from_identity.matches(&self.output_identity(to_out)));

            let mut source_workspaces: Vec<u32> = self
                .occupied_workspaces(from_output)
                .into_iter()
                .filter(|ws| !is_scratchpad_workspace(*ws))
                .collect();
            source_workspaces.sort_unstable();
            source_workspaces.dedup();

            let mut occupied = self.occupied_workspaces(to_output);
            let mut deferred = Vec::new();
            for number in source_workspaces {
                if !occupied.contains(&number) {
                    slot_map.insert(number, number);
                    occupied.push(number);
                } else {
                    deferred.push(number);
                }
            }
            for number in deferred {
                if let Some(slot) = workspace_transfer_slot(number, occupied.clone()) {
                    slot_map.insert(number, slot);
                    occupied.push(slot);
                }
            }

            let mut planned: Vec<(u32, u32)> = slot_map.iter().map(|(&n, &s)| (n, s)).collect();
            planned.sort_unstable_by_key(|(number, _)| *number);
            for (number, slot) in planned {
                let members: Vec<WlSurface> = self
                    .workspace_residents(from_output, number)
                    .into_iter()
                    .map(|(surface, _)| surface)
                    .collect();
                for surface in &members {
                    push_moved(&mut moved_surfaces, surface);
                }
                if !native {
                    self.displace_workspace(from_identity.clone(), number, members, to_output);
                }
                if self.spatial.workspaces.layout.move_workspace_to(
                    from_output,
                    number,
                    to_output,
                    slot,
                ) {
                    for window in self.spatial.workspaces.layout.windows_in(to_output, slot) {
                        if slot != active_workspace {
                            self.space.unmap_elem(&window);
                        } else if let Some(output) = &to_output_handle {
                            self.set_window_fractional_scale(&window, output);
                        }
                    }
                }
                self.spatial.workspaces.classic_depth.move_workspace(
                    from_output,
                    number,
                    to_output,
                    slot,
                );
                for group in &mut self.groups {
                    if group.output == from_output && group.workspace == number {
                        group.output = to_output.to_string();
                        if slot != number {
                            group.workspace = slot;
                            group.strip = None;
                        }
                    }
                }
            }
        }

        // A deck entry has neither a Space placement nor a Layouts leaf.
        self.spatial
            .workspaces
            .classic_depth
            .migrate_output(from_output, to_output);

        // Leftover tiled workspaces (scratchpad or Ocean).
        let workspaces: Vec<u32> = self
            .spatial
            .workspaces
            .layout
            .populated_workspaces()
            .into_iter()
            .filter(|(name, _)| name == from_output)
            .map(|(_, workspace)| workspace)
            .collect();
        for workspace in workspaces {
            for window in self
                .spatial
                .workspaces
                .layout
                .windows_in(from_output, workspace)
            {
                let Some(surface) = window.toplevel().map(|t| t.wl_surface().clone()) else {
                    continue;
                };
                push_moved(&mut moved_surfaces, &surface);
                self.spatial.workspaces.layout.remove(&surface);
                self.spatial
                    .workspaces
                    .layout
                    .insert(to_output, workspace, window.clone(), None);

                if workspace == active_workspace {
                    if let Some(output) = &to_output_handle {
                        self.set_window_fractional_scale(&window, output);
                    }
                } else {
                    self.space.unmap_elem(&window);
                }
            }
        }

        // Parked group members need their durable ownership moved explicitly.
        for group in &mut self.groups {
            if group.output == from_output {
                group.output = to_output.to_string();
            }
        }

        let floating_surfaces: Vec<WlSurface> = self
            .spatial
            .workspaces
            .floating_workspace
            .iter()
            .filter(|(_, tag)| tag.output == from_output)
            .map(|(surface, _)| surface.clone())
            .collect();
        for surface in floating_surfaces {
            push_moved(&mut moved_surfaces, &surface);
            let pinned = self.spatial.workspaces.pinned.contains(&surface);
            let was_visible = self.window_is_visible(&surface);
            let live_rect = was_visible
                .then(|| {
                    let window = self
                        .spatial
                        .workspaces
                        .floating_workspace
                        .get(&surface)?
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
                    .get_mut(&surface)
                    .unwrap();
                if !self.fullscreen.contains_key(&surface) && !self.maximized.contains_key(&surface)
                {
                    if let Some(rect) = live_rect {
                        tag.rect = rect;
                    }
                }
                tag.output = to_output.to_string();
                if let Some(&slot) = (!pinned).then(|| slot_map.get(&tag.workspace)).flatten() {
                    tag.workspace = slot;
                }
                if let Some(delta) = delta {
                    tag.rect.loc += delta;
                }
                if let Some(bounds) = to_bounds {
                    tag.rect = clamp_rect_visible(tag.rect, bounds);
                }
                (tag.window.clone(), tag.workspace, tag.rect.loc)
            };

            if pinned || workspace == active_workspace {
                self.space.map_element(window.clone(), loc, false);
                if let Some(output) = &to_output_handle {
                    self.set_window_fractional_scale(&window, output);
                }
            } else {
                self.space.unmap_elem(&window);
            }
        }

        self.spatial
            .workspaces
            .scratchpad_previous
            .remove(from_output);
        self.spatial
            .workspaces
            .workspace_previous
            .remove(from_output);

        // Retile reconciles Classic placements. Ocean's camera renderer also
        // needs the client-side protocol size updated immediately because its
        // visual fit can otherwise hide the stale buffer size after hotplug.
        if let (Some(surface), Some(output_geo)) = (moving_fullscreen, to_geometry) {
            if let Some(toplevel) = self
                .mapped_toplevel_window(&surface)
                .and_then(|window| window.toplevel().cloned())
            {
                toplevel.with_pending_state(|state| {
                    state.states.set(xdg_toplevel::State::Fullscreen);
                    state.states.unset(xdg_toplevel::State::Maximized);
                    state.states.unset(xdg_toplevel::State::Resizing);
                    state.size = Some(output_geo.size);
                });
                toplevel.send_pending_configure();
            }
        }
        if let Some(area) = to_bounds {
            let gaps = if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
            {
                self.config.gaps
            } else {
                self.gaps_for(to_output, active_workspace)
            };
            let rect = crate::layout::inset(area, gaps);
            for surface in moving_maximized {
                if self.fullscreen.contains_key(&surface) {
                    continue;
                }
                if let Some(toplevel) = self
                    .mapped_toplevel_window(&surface)
                    .and_then(|window| window.toplevel().cloned())
                {
                    let windowed = self.windowed_fullscreen.contains(&surface);
                    toplevel.with_pending_state(|state| {
                        if windowed {
                            state.states.set(xdg_toplevel::State::Fullscreen);
                            state.states.unset(xdg_toplevel::State::Maximized);
                        } else {
                            state.states.set(xdg_toplevel::State::Maximized);
                            state.states.unset(xdg_toplevel::State::Fullscreen);
                        }
                        state.states.unset(xdg_toplevel::State::Resizing);
                        state.size = Some(rect.size);
                    });
                    toplevel.send_pending_configure();
                }
            }
        }
        #[cfg(feature = "screencast")]
        self.refresh_screencast_windows();
        for surface in moved_surfaces {
            self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
        }
    }
}
