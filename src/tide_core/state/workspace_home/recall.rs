//! Returning displaced workspaces when their home monitor reconnects.

use smithay::{
    desktop::Window,
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{IsAlive, Logical, Rectangle},
};

use crate::{config::SpatialOwnership, workspace_home::Returning};

use super::{
    super::{
        clamp_rect_visible, is_scratchpad_workspace, workspace::WorkspaceState, Tide, WindowGroup,
    },
    slots::workspace_transfer_slot,
};

fn locate_surface(
    workspaces: &WorkspaceState,
    groups: &[WindowGroup],
    surface: &WlSurface,
) -> Option<(String, u32)> {
    let (layout, deck) = (&workspaces.layout, &workspaces.classic_depth);
    if let (Some(output), Some(workspace)) =
        (layout.output_of(surface), layout.workspace_of(surface))
    {
        return Some((output.to_string(), workspace));
    }
    if let Some(tag) = workspaces.floating_workspace.get(surface) {
        return Some((tag.output.clone(), tag.workspace));
    }
    if let Some(entry) = deck.entry(surface) {
        return Some((entry.output.clone(), entry.workspace));
    }
    groups
        .iter()
        .find(|group| {
            group
                .members
                .iter()
                .any(|member| &member.surface == surface)
        })
        .map(|group| (group.output.clone(), group.workspace))
}

impl Tide {
    /// Returns displaced workspaces whose home monitor just arrived, then
    /// recalls individually output-pinned windows.
    pub(crate) fn recall_output_residents(&mut self, output_name: &str) {
        self.recall_home_workspaces(output_name);
        self.recall_pinned_windows_to(output_name);
    }

    fn workspace_slot_of(&self, surface: &WlSurface) -> Option<(String, u32)> {
        let ws = &self.spatial.workspaces;
        locate_surface(ws, &self.groups, surface)
    }

    /// Moves every workspace displaced from the newly connected `output_name`
    /// back home without stealing focus or warping the pointer.
    fn recall_home_workspaces(&mut self, output_name: &str) {
        // Ocean homes are design-pending; only Workspaces ownership returns workspaces.
        if self.spatial.engine.ownership() != SpatialOwnership::Workspaces {
            return;
        }
        let Some(arrived_output) = self.output_by_name(output_name) else {
            return;
        };
        let Some(to_geo) = self.space.output_geometry(&arrived_output) else {
            return;
        };

        self.spatial.workspaces.homes.prune(IsAlive::alive);

        let arrived = self.output_identity(&arrived_output);
        let view = self.spatial.workspaces.homes.take_departed_view(&arrived);
        let returning = {
            // The memory lives next to the state `locate` reads, so lift it
            // out for the call instead of borrowing both at once.
            let mut homes = std::mem::take(&mut self.spatial.workspaces.homes);
            let ws = &self.spatial.workspaces;
            let groups = &self.groups;
            let returning = homes.take_returning(&arrived, output_name, |surface| {
                locate_surface(ws, groups, surface)
            });
            self.spatial.workspaces.homes = homes;
            returning
        };
        if view.is_none() && returning.is_empty() {
            return;
        }

        let focused = self.focused_window_surface();
        let focused_output = focused.as_ref().and_then(|surface| {
            self.window_monitor(surface)
                .map(|output| output.name())
                .or_else(|| self.workspace_slot_of(surface).map(|(output, _)| output))
        });

        let to_bounds = self.output_tiling_area(&arrived_output).unwrap_or(to_geo);
        let mut moved_any = false;
        let mut touched_fallbacks: Vec<String> = Vec::new();
        let mut vacated_active_fallbacks: Vec<String> = Vec::new();
        let mut vacated_slots: Vec<(String, u32)> = Vec::new();

        for Returning {
            number,
            output: from_name,
            slot,
            members,
        } in returning
        {
            if members.is_empty() {
                continue;
            }
            if self
                .config
                .resolve_workspace_rule(number)
                .output
                .is_some_and(|selector| !self.output_matches_selector(&arrived_output, &selector))
            {
                continue;
            }
            let residents = self.workspace_residents(&from_name, slot);
            if residents.is_empty() {
                continue;
            }
            let Some(target) =
                workspace_transfer_slot(number, self.occupied_workspaces(output_name))
            else {
                continue;
            };
            let from_was_active =
                self.spatial.workspaces.layout.active_workspace(&from_name) == slot;
            if !self.spatial.workspaces.layout.move_workspace_to(
                &from_name,
                slot,
                output_name,
                target,
            ) {
                continue;
            }

            tracing::debug!(
                from = %from_name, slot, to = %output_name, target,
                tracked = members.len(), "Returning displaced workspace"
            );
            self.finish_returned_workspace(
                (&from_name, slot),
                (&arrived_output, target),
                to_geo,
                to_bounds,
                &residents,
            );

            moved_any = true;
            vacated_slots.push((from_name.clone(), slot));
            if !touched_fallbacks.contains(&from_name) {
                touched_fallbacks.push(from_name.clone());
            }
            if from_was_active && !vacated_active_fallbacks.contains(&from_name) {
                vacated_active_fallbacks.push(from_name);
            }
        }

        if !moved_any && view.is_none() {
            return;
        }

        let target_view =
            view.unwrap_or_else(|| self.spatial.workspaces.layout.active_workspace(output_name));
        self.set_workspace_view(output_name, target_view);

        for fallback in &vacated_active_fallbacks {
            let next = self
                .spatial
                .workspaces
                .homes
                .fallback_view(fallback)
                .filter(|&slot| {
                    !vacated_slots
                        .iter()
                        .any(|(out, ws)| out == fallback && *ws == slot)
                        && (!self.workspace_residents(fallback, slot).is_empty()
                            || self.workspace_home_connector(fallback, slot).is_none())
                })
                .or_else(|| {
                    let mut occupied = self.occupied_workspaces(fallback);
                    occupied.retain(|ws| !is_scratchpad_workspace(*ws));
                    occupied.sort_unstable();
                    occupied.into_iter().next()
                })
                .unwrap_or(1);
            self.set_workspace_view(fallback, next);
        }

        for fallback in &touched_fallbacks {
            let still_hosting = {
                let ws = &self.spatial.workspaces;
                let groups = &self.groups;
                ws.homes
                    .hosts_displaced(fallback, |surface| locate_surface(ws, groups, surface))
            };
            if !still_hosting {
                self.spatial.workspaces.homes.clear_fallback_view(fallback);
            }
        }

        self.retile();
        self.refresh_ext_workspaces();
        self.request_redraw();

        if let Some(output) = focused
            .filter(|surface| !self.window_is_visible(surface))
            .and(focused_output)
        {
            self.refocus_after_hide(&output);
        }
    }

    fn finish_returned_workspace(
        &mut self,
        (from_name, slot): (&str, u32),
        (arrived_output, target): (&Output, u32),
        to_geo: Rectangle<i32, Logical>,
        to_bounds: Rectangle<i32, Logical>,
        residents: &[(WlSurface, Window)],
    ) {
        let output_name = arrived_output.name();
        self.close_depth_deck();
        for name in [from_name, output_name.as_str()] {
            let motion = &mut self.render.motion;
            motion.pending_workspace_transitions.remove(name);
            motion.workspace_transitions.remove(name);
            motion.workspace_glides.remove(name);
            motion.depth_transitions.remove(name);
            motion.workspace_scroll_cameras.remove(name);
            motion.swim_cameras.remove(name);
        }
        self.spatial
            .workspaces
            .classic_depth
            .move_workspace(from_name, slot, &output_name, target);
        for group in self
            .groups
            .iter_mut()
            .filter(|group| group.output == from_name && group.workspace == slot)
        {
            group.output = output_name.clone();
            group.workspace = target;
            group.strip = None;
        }

        let from_origin = self
            .output_by_name(from_name)
            .and_then(|output| self.space.output_geometry(&output))
            .map(|geo| geo.loc);
        let floaters: Vec<(WlSurface, Rectangle<i32, Logical>)> = self
            .spatial
            .workspaces
            .floating_workspace
            .iter()
            .filter(|(surface, tag)| {
                tag.output == from_name
                    && tag.workspace == slot
                    && !self.spatial.workspaces.pinned.contains(*surface)
            })
            .map(|(surface, tag)| {
                let live = (!self.fullscreen.contains_key(surface)
                    && !self.maximized.contains_key(surface)
                    && self.window_is_visible(surface))
                .then(|| self.space.element_geometry(&tag.window))
                .flatten();
                let mut rect = live.unwrap_or(tag.rect);
                if let Some(origin) = from_origin {
                    rect.loc = (
                        rect.loc.x - origin.x + to_geo.loc.x,
                        rect.loc.y - origin.y + to_geo.loc.y,
                    )
                        .into();
                }
                (surface.clone(), clamp_rect_visible(rect, to_bounds))
            })
            .collect();
        for (surface, rect) in floaters {
            if let Some(tag) = self.spatial.workspaces.floating_workspace.get_mut(&surface) {
                tag.output = output_name.clone();
                tag.workspace = target;
                tag.rect = rect;
            }
        }

        for (surface, window) in residents {
            if let Some(origin) = from_origin {
                let delta = to_geo.loc - origin;
                if let Some(rect) = self
                    .fullscreen
                    .get_mut(surface)
                    .and_then(|entry| entry.restore_rect.as_mut())
                {
                    rect.loc += delta;
                }
                if let Some(entry) = self.maximized.get_mut(surface) {
                    entry.restore_rect.loc += delta;
                }
            }
            self.retag_cross_output_overrides(surface, from_name, &output_name, to_bounds);
            self.set_window_fractional_scale(window, arrived_output);
            self.refresh_window_opacity_and_glass_for(surface);
            self.space.unmap_elem(window);
            self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged {
                surface: surface.clone(),
            });
        }

        let layout = &mut self.spatial.workspaces.layout;
        if layout.scroll_key(slot) != 0 {
            layout.scroll.forget_strip(from_name, slot);
        }
    }
}
