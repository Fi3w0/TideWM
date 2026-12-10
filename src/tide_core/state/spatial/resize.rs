//! Resize helpers: connected resize handles, monitor resize, layout algorithm, master ratio and keyboard resize.

use crate::config::Direction;

use super::super::{keyboard_resized_size, monitor_resized_rect, Tide};

impl Tide {
    pub(crate) fn connected_resize_handles(
        &self,
        hit: &crate::layout::SplitHit,
    ) -> Vec<crate::layout::SplitResizeHandle> {
        let config = self.config.vessels;
        let (falloff, max_splits) = if self.config.water_effects && config.enabled {
            (config.falloff, config.max_splits)
        } else {
            // The primary split is still returned, preserving ordinary BSP
            // resize when the water identity or this mechanic is disabled.
            (0.0, 1)
        };
        self.spatial
            .workspaces
            .layout
            .connected_resize_handles(hit, falloff, max_splits)
    }

    /// Fits the focused Ocean floater to its live output minus configured
    /// gaps and live floating limits, preserving its world-space center.
    /// This action deliberately keeps its existing zoom-independent sizing.
    pub(crate) fn resize_to_monitor(&mut self) {
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
            return;
        }
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        if self.fullscreen.contains_key(&surface) || self.maximized.contains_key(&surface) {
            return;
        }
        let Some(current) = self.spatial.ocean.floating_rect(&surface) else {
            return;
        };
        let Some(output_name) = self
            .spatial
            .ocean
            .entry_output(&surface)
            .map(str::to_string)
        else {
            return;
        };
        let Some(output) = self.output_by_name(&output_name) else {
            return;
        };
        let Some(output_geo) = self.space.output_geometry(&output) else {
            return;
        };
        let rect = monitor_resized_rect(
            current,
            output_geo.size,
            self.config.gaps,
            self.floating_size_constraints_for(&surface),
        );
        self.apply_floating_placement(
            &surface,
            Some((rect.loc.x, rect.loc.y)),
            Some((rect.size.w, rect.size.h)),
        );
        self.retile();
        self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged {
            surface: surface.clone(),
        });
    }

    /// Switches the current output's active workspace to `algorithm` (see
    /// `Action::SetLayout`). `Layouts` keeps the exact same tree either way
    /// -- membership, insertion order, groups, swap/focus-direction are all
    /// tree-shape-based rather than geometry-based, so none of that needs
    /// to know which algorithm is active. Only the rects `retile()`
    /// computes for this workspace change.
    pub fn set_layout_algorithm(&mut self, algorithm: crate::config::LayoutAlgorithm) {
        let Some(output) = self.primary_output() else {
            return;
        };
        let workspace = self
            .spatial
            .workspaces
            .layout
            .active_workspace(&output.name());
        if self
            .spatial
            .workspaces
            .layout
            .window_count(&output.name(), workspace)
            == 0
        {
            return;
        }
        self.spatial
            .workspaces
            .layout
            .set_algorithm(&output.name(), workspace, algorithm);
        self.retile();
    }

    /// Nudges the current output's active workspace's master/stack ratio
    /// (see `Action::GrowMaster`/`ShrinkMaster`). A visible no-op while BSP
    /// is active -- `layout::Layouts::layout` doesn't consult the ratio in
    /// that mode -- but still recorded against this (output, workspace), so
    /// switching to master later immediately reflects whatever was last set.
    pub fn adjust_master_ratio(&mut self, delta: f32) {
        let Some(output) = self.primary_output() else {
            return;
        };
        let workspace = self
            .spatial
            .workspaces
            .layout
            .active_workspace(&output.name());
        if self
            .spatial
            .workspaces
            .layout
            .window_count(&output.name(), workspace)
            == 0
        {
            return;
        }
        self.spatial
            .workspaces
            .layout
            .adjust_master_ratio(&output.name(), workspace, delta);
        self.retile();
    }

    /// Resizes the focused window without a pointer grab. Floating windows
    /// change in 24-logical-pixel steps; BSP windows drive the nearest split
    /// and its connected parallel ancestors while preserving the 5% safety
    /// clamp.
    pub fn keyboard_resize(&mut self, direction: Direction) {
        const STEP: i32 = 24;
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        let Some(window) = self.mapped_toplevel_window(&surface) else {
            return;
        };
        if self.fullscreen.contains_key(&surface) || self.maximized.contains_key(&surface) {
            return;
        }

        if self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll)
            && self.spatial.workspaces.layout.contains(&surface)
        {
            let Some(owner) = self
                .spatial
                .workspaces
                .layout
                .output_of(&surface)
                .map(str::to_owned)
            else {
                return;
            };
            let Some(output) = self.output_by_name(&owner) else {
                return;
            };
            let Some(area) = self.output_tiling_area(&output) else {
                return;
            };
            let (along, _) = self.scroll_axis_step(&surface, direction);
            let pages = self.config.scroll.pages;
            if pages && !along {
                return;
            }
            if !along || pages {
                // Across the strip: the window's share of a shared column.
                // A page splits along the strip instead.
                let Some((column, _)) = self.spatial.workspaces.layout.scroll_position(&surface)
                else {
                    return;
                };
                let Some(workspace) = self.spatial.workspaces.layout.workspace_of(&surface) else {
                    return;
                };
                let rows = self
                    .spatial
                    .workspaces
                    .layout
                    .scroll_columns(&owner, workspace)[column]
                    .windows
                    .len();
                if !(if pages {
                    rows > 1
                } else {
                    crate::scroll::row_resize_enabled(rows, self.config.scroll.stack)
                }) {
                    return;
                }
                let cross = match (self.scroll_orientation(workspace)
                    == crate::scroll::Orientation::Horizontal)
                    != pages
                {
                    true => window.geometry().size.h,
                    false => window.geometry().size.w,
                }
                .max(1);
                let delta = if matches!(direction, Direction::Right | Direction::Down) {
                    STEP
                } else {
                    -STEP
                };
                let weight = self.spatial.workspaces.layout.scroll.weight(&surface)
                    * f64::from((cross + delta).max(1))
                    / f64::from(cross);
                self.spatial
                    .workspaces
                    .layout
                    .scroll
                    .set_weight(&surface, weight);
                self.spatial
                    .workspaces
                    .layout
                    .scroll_clamp_page_split(&surface);
                self.retile();
                self.reveal_scroll_window(&surface);
                self.request_redraw();
                return;
            }
            let extent = match self.surface_scroll_orientation(&surface) {
                crate::scroll::Orientation::Horizontal => area.size.w,
                crate::scroll::Orientation::Vertical => area.size.h,
            }
            .max(1);
            let delta = if matches!(direction, Direction::Right | Direction::Down) {
                STEP
            } else {
                -STEP
            };
            let proportion = self.spatial.workspaces.layout.scroll.proportion(&surface)
                + f64::from(delta) / f64::from(extent);
            self.spatial
                .workspaces
                .layout
                .scroll
                .resize(surface.clone(), proportion);
            self.retile();
            self.reveal_scroll_window(&surface);
            self.request_redraw();
            return;
        }

        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            if let Some(mut rect) = self.spatial.ocean.floating_rect(&surface) {
                rect.size = keyboard_resized_size(
                    rect.size,
                    direction,
                    STEP,
                    self.floating_size_constraints_for(&surface),
                );
                self.spatial.ocean.set_floating_rect(&surface, rect);
                if let Some(toplevel) = window.toplevel() {
                    toplevel.with_pending_state(|state| state.size = Some(rect.size));
                    toplevel.send_pending_configure();
                }
                self.retile();
                return;
            }

            let axis = match direction {
                Direction::Left | Direction::Right => crate::layout::Axis::Horizontal,
                Direction::Up | Direction::Down => crate::layout::Axis::Vertical,
            };
            let delta = if matches!(direction, Direction::Right | Direction::Down) {
                f64::from(STEP)
            } else {
                f64::from(-STEP)
            };
            if self
                .spatial
                .ocean
                .resize_tiled_by(&surface, axis, delta, self.config.bsp_split_bias)
            {
                self.retile();
            }
            return;
        }

        if !self.spatial.workspaces.layout.contains(&surface) {
            // `Window::geometry().loc` is surface-local (usually 0,0), not
            // the element's global position in `Space`. Reusing it here
            // would teleport every keyboard-resized floater to the output's
            // origin.
            let location = self.space.element_location(&window).unwrap_or_default();
            let mut geometry = window.geometry();
            // Accumulate key repeats/batched actions against the latest
            // requested size, as niri's floating actions use expected_size.
            // The committed bbox can lag several configures behind input.
            let requested = window
                .toplevel()
                .and_then(|toplevel| toplevel.with_pending_state(|state| state.size))
                .unwrap_or(geometry.size);
            geometry.size = keyboard_resized_size(
                requested,
                direction,
                STEP,
                self.floating_size_constraints_for(&surface),
            );
            if let Some(toplevel) = window.toplevel() {
                toplevel.with_pending_state(|state| state.size = Some(geometry.size));
                toplevel.send_pending_configure();
            }
            self.space.map_element(window, location, true);
            if let Some(tag) = self.spatial.workspaces.floating_workspace.get_mut(&surface) {
                tag.rect.loc = location;
                tag.rect.size = geometry.size;
            }
            self.request_redraw();
            return;
        }

        let Some(output_name) = self
            .spatial
            .workspaces
            .layout
            .output_of(&surface)
            .map(str::to_owned)
        else {
            return;
        };
        let Some(output) = self.output_by_name(&output_name) else {
            return;
        };
        let workspace = self
            .spatial
            .workspaces
            .layout
            .workspace_of(&surface)
            .unwrap_or_else(|| {
                self.spatial
                    .workspaces
                    .layout
                    .active_workspace(&output_name)
            });
        let Some(area) = self.output_tiling_area(&output) else {
            return;
        };
        let wanted_axis = match direction {
            Direction::Left | Direction::Right => crate::layout::Axis::Horizontal,
            Direction::Up | Direction::Down => crate::layout::Axis::Vertical,
        };
        let Some(hit) = self
            .spatial
            .workspaces
            .layout
            .resize_splits(&output_name, workspace, area, &surface)
            .into_iter()
            .find(|hit| hit.axis == wanted_axis)
        else {
            return;
        };
        let handles = self.connected_resize_handles(&hit);
        let delta_pixels = if matches!(direction, Direction::Right | Direction::Down) {
            f64::from(STEP)
        } else {
            f64::from(-STEP)
        };
        for handle in handles {
            let Some(new_ratio) = handle.ratio_for_delta(delta_pixels) else {
                continue;
            };
            self.spatial.workspaces.layout.set_ratio(
                &handle.hit.output,
                handle.hit.workspace,
                &handle.hit.path,
                new_ratio,
            );
        }
        self.retile();
    }
}
