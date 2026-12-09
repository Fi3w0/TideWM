//! Which output owns a point, a window or a placement.

use smithay::{
    desktop::Window,
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle},
};

use super::super::{is_window, nearest_point_in_output_rects, stable_output_by_name, Tide};

impl Tide {
    /// The output containing `pos`, if any. Overlap is resolved by stable
    /// output name so pointer ownership does not depend on `Space`'s map
    /// iteration order. Used for click, drag, focus, and placement targets.
    pub(crate) fn output_for_point(&self, pos: Point<f64, Logical>) -> Option<Output> {
        stable_output_by_name(self.space.output_under(pos)).cloned()
    }

    /// `Space::refresh` with TideWM's output ownership applied first, so a
    /// window never enters an output it is not drawn on. Use this instead
    /// of calling `self.space.refresh()` directly.
    pub(crate) fn refresh_space(&mut self) {
        for window in self.space.elements() {
            self.space
                .set_output_owner(window, self.space_output_owner(window).as_ref());
        }
        self.space.refresh();
    }

    /// The single output a window may enter, or `None` for geometric
    /// membership. Scroll tiles and strip floaters are positions on one
    /// output's strip: off-screen parts can overlap a neighbouring output's
    /// rectangle without ever being drawn there.
    pub(super) fn space_output_owner(&self, window: &Window) -> Option<Output> {
        if self.spatial.engine.projection() != Some(crate::config::WorkspaceProjection::Scroll) {
            return None;
        }
        let surface = window.toplevel()?.wl_surface();
        let name = if self.spatial.workspaces.layout.contains(surface) {
            self.spatial.workspaces.layout.output_of(surface)?
        } else if self.scroll_strip_floater(surface) {
            self.spatial
                .workspaces
                .floating_workspace
                .get(surface)?
                .output
                .as_str()
        } else {
            return None;
        };
        self.output_by_name(name)
    }

    /// Ocean's independent membership, or the output containing the largest
    /// share of the window's current presentation geometry.
    /// Output overlap storage inside Smithay is a HashMap, so taking its first
    /// entry made straddling-window ownership nondeterministic across runs.
    /// Ties use the stable output name. `None` if the window is not visible.
    pub(crate) fn output_for_window(&self, window: &Window) -> Option<Output> {
        if self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll) {
            if let Some(output) = window
                .toplevel()
                .and_then(|t| self.spatial.workspaces.layout.output_of(t.wl_surface()))
                .and_then(|name| self.output_by_name(name))
            {
                return Some(output);
            }
        }
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            let surface = window.toplevel()?.wl_surface();
            let owner = || {
                self.spatial
                    .ocean
                    .entry_output(surface)
                    .and_then(|name| self.output_by_name(name))
            };
            // Space contains Ocean world coordinates, not desktop output
            // coordinates. Comparing those rectangles can change the
            // preferred scale on every commit and corrupt output affinity.
            return if self.config.ocean.shared_canvas {
                self.rendered_output_for_surface(surface).or_else(owner)
            } else {
                owner().or_else(|| self.rendered_output_for_surface(surface))
            };
        }
        let rect = self.space.element_geometry(window)?;
        self.space
            .outputs()
            .filter_map(|output| {
                let intersection = self.space.output_geometry(output)?.intersection(rect)?;
                let area = i64::from(intersection.size.w) * i64::from(intersection.size.h);
                Some((output.clone(), area))
            })
            .max_by(|(output_a, area_a), (output_b, area_b)| {
                area_a
                    .cmp(area_b)
                    .then_with(|| output_b.name().cmp(&output_a.name()))
            })
            .map(|(output, _)| output)
    }

    /// The output a window belongs to whether or not it is drawn right now:
    /// a tiled or Scroll window's workspace output, a floating window's tag, a
    /// parked window-group member's group, or an Ocean window's entry output.
    /// `output_for_window` answers `None` for a window that is not on screen;
    /// capture needs the owner so a hidden window can still be rendered.
    pub(crate) fn owner_output_of_surface(&self, surface: &WlSurface) -> Option<Output> {
        let name = self
            .spatial
            .workspaces
            .layout
            .output_of(surface)
            .or_else(|| {
                self.spatial
                    .workspaces
                    .floating_workspace
                    .get(surface)
                    .map(|tag| tag.output.as_str())
            })
            .or_else(|| {
                self.group_of(surface)
                    .map(|idx| self.groups[idx].output.as_str())
            })
            .or_else(|| self.spatial.ocean.entry_output(surface))?;
        self.output_by_name(name)
    }

    /// Resolves a spawn-only rule output. Persistent output pins deliberately
    /// bypass this helper: their value is always a real connector name.
    pub(crate) fn initial_rule_output(&self, name: &str) -> Option<Output> {
        match name {
            "focused" | "camera" | "current" => {
                self.focused_output().or_else(|| self.primary_output())
            }
            name => self.output_by_name(name),
        }
    }

    /// Chooses the output for an action with no stronger spatial hint. With
    /// focus-follows-mouse, prefer the pointer output unless an exclusive
    /// layer owns focus; otherwise prefer focused-window ownership.
    pub(crate) fn primary_output(&self) -> Option<Output> {
        let focused_output = self.focused_output();
        let pointer_output = self
            .seat
            .get_pointer()
            .and_then(|p| self.output_for_point(p.current_location()));
        // A virtual output can precede a reconnected monitor in Space's
        // insertion-ordered list; it is never where a person is looking.
        let first_output = || {
            self.physical_outputs()
                .next()
                .cloned()
                .or_else(|| self.space.outputs().next().cloned())
        };
        let prefer_pointer =
            self.config.input.focus_follows_mouse && self.exclusive_layer().is_none();
        if prefer_pointer {
            pointer_output.or(focused_output).or_else(first_output)
        } else {
            focused_output.or(pointer_output).or_else(first_output)
        }
    }

    /// Clamps `pos` into the union of every mapped output. Needed for
    /// relative pointer motion (a real mouse's delta accumulates onto the
    /// last known position with nothing else bounding it) -- absolute motion
    /// doesn't need this, it's already transformed against one output's
    /// geometry directly. Rectangle right/bottom edges are exclusive, so
    /// the nearest valid representable point is used when motion reaches an
    /// outer edge or a gap in an L-shaped layout.
    pub(crate) fn clamp_to_outputs(&self, pos: Point<f64, Logical>) -> Point<f64, Logical> {
        // The pointer stays on monitors a person can see; virtual outputs
        // only count when nothing else is connected.
        nearest_point_in_output_rects(
            pos,
            self.physical_outputs()
                .filter_map(|output| self.space.output_geometry(output)),
        )
        .or_else(|| {
            nearest_point_in_output_rects(
                pos,
                self.space
                    .outputs()
                    .filter_map(|output| self.space.output_geometry(output)),
            )
        })
        .unwrap_or(pos)
    }

    /// The focused window's own monitor, independent of an unrelated
    /// pointer output. Shared Ocean uses the camera presenting that window.
    pub(in crate::tide_core::state) fn window_monitor(
        &self,
        surface: &WlSurface,
    ) -> Option<Output> {
        let workspace_owner = (self.spatial.engine.ownership()
            == crate::config::SpatialOwnership::Workspaces)
            .then(|| {
                self.spatial
                    .workspaces
                    .layout
                    .output_of(surface)
                    .or_else(|| {
                        self.spatial
                            .workspaces
                            .floating_workspace
                            .get(surface)
                            .map(|tag| tag.output.as_str())
                    })
            })
            .flatten();
        self.fullscreen
            .get(surface)
            .map(|entry| entry.output.as_str())
            .or(workspace_owner)
            .and_then(|name| self.output_by_name(name))
            .or_else(|| {
                self.preferred_output_for_toplevel(surface)
                    .and_then(|name| self.output_by_name(&name))
            })
    }

    /// Scroll input follows the same animated rectangle as the rendered strip.
    /// Other engines retain their existing camera/input policy.
    pub(in crate::tide_core::state) fn placement_input_rect(
        &self,
        placement: &crate::placement::PlacedWindow,
    ) -> Rectangle<i32, Logical> {
        if self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll) {
            let visual = self.placement_visual_sample(placement);
            Rectangle::new(
                placement.rect.loc
                    + Point::from((
                        visual.offset.x.round() as i32,
                        visual.offset.y.round() as i32,
                    )),
                visual.rounded_size_or(placement.rect.size),
            )
        } else {
            crate::placement::translated_rect(placement.rect, placement.view_offset)
        }
    }

    pub(in crate::tide_core::state) fn window_at_layout_position(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<WlSurface> {
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            return self.window_under(pos).and_then(|(window, _)| {
                window
                    .toplevel()
                    .map(|toplevel| toplevel.wl_surface().clone())
            });
        }
        let live = self.space.element_under(pos).and_then(|(window, _)| {
            window
                .toplevel()
                .map(|toplevel| toplevel.wl_surface().clone())
        });
        if live.as_ref().is_some_and(|surface| {
            !self.spatial.workspaces.layout.contains(surface)
                || self.fullscreen.contains_key(surface)
        }) {
            return live;
        }

        let tiled = self.output_for_point(pos).and_then(|output| {
            let workspace = self
                .spatial
                .workspaces
                .layout
                .active_workspace(&output.name());
            let area = self.output_tiling_area(&output)?;
            self.spatial
                .workspaces
                .layout
                .layout(
                    &output.name(),
                    workspace,
                    area,
                    self.gaps_for(&output.name(), workspace),
                )
                .into_iter()
                .find(|(_, rect)| rect.contains(pos.to_i32_round()))
                .and_then(|(window, _)| {
                    window
                        .toplevel()
                        .map(|toplevel| toplevel.wl_surface().clone())
                })
        });
        tiled.or(live)
    }

    pub(crate) fn tiled_rect_for_surface(
        &self,
        surface: &WlSurface,
    ) -> Option<Rectangle<i32, Logical>> {
        let output_name = self.spatial.workspaces.layout.output_of(surface)?;
        let workspace = self.spatial.workspaces.layout.workspace_of(surface)?;
        let output = self.output_by_name(output_name)?;
        let area = self.output_tiling_area(&output)?;
        let rect = self
            .spatial
            .workspaces
            .layout
            .layout(
                output_name,
                workspace,
                area,
                self.gaps_for(output_name, workspace),
            )
            .into_iter()
            .find_map(|(window, rect)| is_window(&window, surface).then_some(rect))?;
        Some(if self.spatial.workspaces.pseudo_tiled.contains(surface) {
            crate::layout::scale_centered(rect, self.config.pseudo_tile_scale)
        } else {
            self.group_tab_reserve(surface, rect)
        })
    }
}
