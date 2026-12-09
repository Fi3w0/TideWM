//! Which pointer grab a press starts: modifier drags, canvas pan, floating edge resize and split-border resize.

use smithay::{
    desktop::{layer_map_for_output, Window},
    input::pointer::{Focus, GrabStartData as PointerGrabStartData, PointerHandle},
    utils::{Logical, Point, Rectangle, Serial, Size},
};

use super::{BTN_LEFT, BTN_RIGHT};
use crate::{
    grabs::{
        resize_grab::ResizeEdge, CascadeResizeGrab, GrabCompletion, MoveSurfaceGrab, OceanPanGrab,
        OceanTileMoveGrab, ResizeSurfaceGrab, TileMoveGrab, TileResizeGrab, TileWindowResizeGrab,
    },
    state::Tide,
};

/// Hit-tests `point` (already known to be inside `rect`, since callers only
/// reach this after `Space::element_under` matched the window) against
/// `rect`'s own edges for a no-modifier floating resize -- both niri and
/// Hyprland let a plain border-drag resize a floating window without a
/// modifier held, the tiled equivalent of which is `layout::hit_test_split`
/// (whose "how close counts as a hit" threshold convention this mirrors).
/// `None` means the point is in the interior, an ordinary focus click.
pub(super) fn floating_resize_edge(
    rect: Rectangle<i32, Logical>,
    point: Point<f64, Logical>,
    threshold: f64,
) -> Option<ResizeEdge> {
    let left = point.x - rect.loc.x as f64;
    let right = (rect.loc.x + rect.size.w) as f64 - point.x;
    let top = point.y - rect.loc.y as f64;
    let bottom = (rect.loc.y + rect.size.h) as f64 - point.y;

    let mut edge = ResizeEdge::empty();
    if left <= threshold {
        edge |= ResizeEdge::LEFT;
    }
    if right <= threshold {
        edge |= ResizeEdge::RIGHT;
    }
    if top <= threshold {
        edge |= ResizeEdge::TOP;
    }
    if bottom <= threshold {
        edge |= ResizeEdge::BOTTOM;
    }
    (!edge.is_empty()).then_some(edge)
}

impl Tide {
    /// Starts a modifier-held move or resize grab on the window under the pointer.
    pub(super) fn try_modifier_drag_grab(
        &mut self,
        pointer: &PointerHandle<Tide>,
        button: u32,
        serial: Serial,
        under: &Option<(Window, Point<i32, Logical>)>,
    ) -> bool {
        if let Some((window, loc)) = under.clone() {
            let wl_surface = window.toplevel().unwrap().wl_surface().clone();
            if self.fullscreen.contains_key(&wl_surface) || self.maximized.contains_key(&wl_surface)
            {
                // Fullscreen/maximized are output-owned placements;
                // a compositor drag must not move/resize it
                // behind the protocol state's back.
            } else if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
                && self.config.ocean.smart_tiling
                && button == BTN_LEFT
                && self.spatial.ocean.is_tiled(&wl_surface)
            {
                let Some(output) = self
                    .output_for_point(pointer.current_location())
                    .map(|output| output.name())
                else {
                    return true;
                };
                let Some(initial_rect) = self.spatial.ocean.world_rect(
                    &wl_surface,
                    self.config.gaps,
                    self.config.bsp_split_bias,
                ) else {
                    return true;
                };
                let view_scale = self.spatial.ocean.camera(&output).zoom;
                self.focus_window_from_pointer(Some(wl_surface.clone()), serial);
                let start_data = PointerGrabStartData {
                    focus: Some((wl_surface.clone(), loc.to_f64())),
                    button,
                    location: pointer.current_location(),
                };
                let grab = OceanTileMoveGrab::start(
                    start_data,
                    window,
                    wl_surface,
                    output,
                    initial_rect.loc,
                    view_scale,
                );
                pointer.set_grab(self, grab, serial, Focus::Clear);
                return true;
            } else if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
                && self.config.ocean.freeform_windows
                && self.spatial.ocean.is_tiled(&wl_surface)
            {
                // In Ocean a reef is a useful local tiling
                // tool, not a cage. Beginning either ordinary
                // compositor drag detaches this tile at its
                // exact world rectangle and continues as a
                // zoom-aware free move/resize.
                self.toggle_floating(&wl_surface);
                let Some(model_rect) = self.spatial.ocean.floating_rect(&wl_surface) else {
                    return true;
                };
                self.spatial.ocean.raise_floating(&wl_surface);
                self.space.raise_element(&window, false);
                self.focus_window_from_pointer(Some(wl_surface.clone()), serial);
                let start_data = PointerGrabStartData {
                    focus: Some((wl_surface.clone(), loc.to_f64())),
                    button,
                    location: pointer.current_location(),
                };
                let view_scale = self
                    .output_for_point(pointer.current_location())
                    .map(|output| self.spatial.ocean.camera(&output.name()).zoom)
                    .unwrap_or(1.0);
                let last_location = start_data.location;
                if button == BTN_LEFT {
                    pointer.set_grab(
                        self,
                        MoveSurfaceGrab {
                            start_data,
                            window,
                            initial_window_location: model_rect.loc,
                            view_scale,
                            smart_attach_ocean: self.config.ocean.smart_tiling,
                            last_location,
                            completion: GrabCompletion::default(),
                        },
                        serial,
                        Focus::Clear,
                    );
                } else {
                    pointer.set_grab(
                        self,
                        ResizeSurfaceGrab::start(
                            start_data,
                            window,
                            ResizeEdge::BOTTOM_RIGHT,
                            model_rect,
                            view_scale,
                        ),
                        serial,
                        Focus::Clear,
                    );
                }
                return true;
            } else if !self.spatial.workspaces.layout.contains(&wl_surface)
                && !self.spatial.ocean.is_tiled(&wl_surface)
            {
                self.spatial.ocean.raise_floating(&wl_surface);
                self.space.raise_element(&window, false);
                self.focus_window_from_pointer(Some(wl_surface.clone()), serial);

                let start_data = PointerGrabStartData {
                    focus: Some((wl_surface.clone(), loc.to_f64())),
                    button,
                    location: pointer.current_location(),
                };
                let model_loc = self
                    .spatial
                    .ocean
                    .floating_rect(&wl_surface)
                    .map(|rect| rect.loc)
                    .unwrap_or(loc);
                let view_scale = self
                    .output_for_point(pointer.current_location())
                    .map(|output| self.spatial.ocean.camera(&output.name()).zoom)
                    .unwrap_or(1.0);

                if button == BTN_LEFT {
                    let last_location = start_data.location;
                    let grab = MoveSurfaceGrab {
                        start_data,
                        window,
                        initial_window_location: model_loc,
                        view_scale,
                        smart_attach_ocean: self.spatial.engine.ownership()
                            == crate::config::SpatialOwnership::Ocean
                            && self.config.ocean.smart_tiling,
                        last_location,
                        completion: GrabCompletion::default(),
                    };
                    pointer.set_grab(self, grab, serial, Focus::Clear);
                } else {
                    let initial_rect = Rectangle::new(model_loc, window.geometry().size);
                    let grab = ResizeSurfaceGrab::start(
                        start_data,
                        window,
                        ResizeEdge::BOTTOM_RIGHT,
                        initial_rect,
                        view_scale,
                    );
                    pointer.set_grab(self, grab, serial, Focus::Clear);
                }
                return true;
            } else if button == BTN_LEFT {
                let output = self
                    .spatial
                    .workspaces
                    .layout
                    .output_of(&wl_surface)
                    .map(str::to_string);
                let workspace = self.spatial.workspaces.layout.workspace_of(&wl_surface);
                if let (Some(output), Some(workspace)) = (output, workspace) {
                    self.focus_window_from_pointer(Some(wl_surface.clone()), serial);

                    let start_data = PointerGrabStartData {
                        focus: Some((wl_surface.clone(), loc.to_f64())),
                        button,
                        location: pointer.current_location(),
                    };
                    let grab =
                        TileMoveGrab::start(start_data, window, wl_surface, output, workspace, loc);
                    pointer.set_grab(self, grab, serial, Focus::Clear);
                    return true;
                }
            } else if button == BTN_RIGHT {
                // Resize a tiled window by dragging its own
                // body, matching Hyprland's own
                // `bindm ... resizewindow` -- the tiled
                // counterpart to the floating modifier+Right-drag
                // resize above, and distinct from
                // TileResizeGrab (no modifier, requires
                // hitting the shared border pixel-exactly).
                if let Some(start) = self.scroll_resize_start(&wl_surface) {
                    self.focus_window_from_pointer(Some(wl_surface.clone()), serial);
                    let start_data = PointerGrabStartData {
                        focus: Some((wl_surface.clone(), loc.to_f64())),
                        button,
                        location: pointer.current_location(),
                    };
                    let grab = crate::grabs::ScrollResizeGrab::start(start_data, wl_surface, start);
                    pointer.set_grab(self, grab, serial, Focus::Clear);
                    return true;
                }
                let output = self.output_for_window(&window);
                let area = output.as_ref().and_then(|o| self.output_tiling_area(o));
                if let (Some(output), Some(area)) = (output, area) {
                    let workspace = self
                        .spatial
                        .workspaces
                        .layout
                        .active_workspace(&output.name());
                    let handles: Vec<_> = self
                        .spatial
                        .workspaces
                        .layout
                        .resize_splits(&output.name(), workspace, area, &wl_surface)
                        .into_iter()
                        .flat_map(|hit| self.connected_resize_handles(&hit))
                        .collect();
                    if !handles.is_empty() {
                        self.focus_window_from_pointer(Some(wl_surface.clone()), serial);

                        let start_data = PointerGrabStartData {
                            focus: Some((wl_surface, loc.to_f64())),
                            button,
                            location: pointer.current_location(),
                        };
                        let grab = TileWindowResizeGrab::start(start_data, handles);
                        pointer.set_grab(self, grab, serial, Focus::Clear);
                        return true;
                    }

                    // BSP found no adjacent split (not a
                    // BSP-tiled window) -- try cascade's own
                    // grid boundaries next.
                    let cascade_hits = self.spatial.workspaces.layout.cascade_resize_splits(
                        &output.name(),
                        workspace,
                        area,
                        &wl_surface,
                    );
                    if !cascade_hits.is_empty() {
                        self.focus_window_from_pointer(Some(wl_surface.clone()), serial);

                        let start_data = PointerGrabStartData {
                            focus: Some((wl_surface, loc.to_f64())),
                            button,
                            location: pointer.current_location(),
                        };
                        let grab = CascadeResizeGrab::start(start_data, cascade_hits);
                        pointer.set_grab(self, grab, serial, Focus::Clear);
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Starts an Ocean canvas pan grab when pressing on empty space with the pan button.
    pub(super) fn try_canvas_pan_grab(
        &mut self,
        pointer: &PointerHandle<Tide>,
        button: u32,
        serial: Serial,
        under: &Option<(Window, Point<i32, Logical>)>,
    ) -> bool {
        let canvas_pan = self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
            && under.is_none()
            && self.config.ocean.canvas_pan_button.matches(button)
            && (!self.config.ocean.canvas_pan_requires_modifier
                || self
                    .config
                    .pointer_modifier
                    .is_held_by(self.held_modifiers()));
        if canvas_pan {
            if let Some(output) = self.output_for_point(pointer.current_location()) {
                let start_data = PointerGrabStartData {
                    focus: None,
                    button,
                    location: pointer.current_location(),
                };
                pointer.set_grab(
                    self,
                    OceanPanGrab::start(start_data, output.name()),
                    serial,
                    Focus::Clear,
                );
                return true;
            }
        }
        false
    }

    /// Starts a no-modifier edge resize grab on a floating window under the pointer.
    pub(super) fn try_floating_edge_resize_grab(
        &mut self,
        pointer: &PointerHandle<Tide>,
        button: u32,
        serial: Serial,
        under: &Option<(Window, Point<i32, Logical>)>,
    ) -> bool {
        if let Some((window, loc)) = under.clone() {
            let wl_surface = window.toplevel().unwrap().wl_surface().clone();
            if !self.spatial.workspaces.layout.contains(&wl_surface)
                && !self.spatial.ocean.is_tiled(&wl_surface)
                && !self.fullscreen.contains_key(&wl_surface)
                && !self.maximized.contains_key(&wl_surface)
            {
                let view_scale = self
                    .output_for_point(pointer.current_location())
                    .map(|output| self.spatial.ocean.camera(&output.name()).zoom)
                    .unwrap_or(1.0);
                let rect = Rectangle::new(
                    loc,
                    Size::from((
                        (window.geometry().size.w as f64 * view_scale)
                            .round()
                            .max(1.0) as i32,
                        (window.geometry().size.h as f64 * view_scale)
                            .round()
                            .max(1.0) as i32,
                    )),
                );
                let threshold = (self.config.gaps as f64).max(4.0);
                if let Some(edge) =
                    floating_resize_edge(rect, pointer.current_location(), threshold)
                {
                    self.spatial.ocean.raise_floating(&wl_surface);
                    self.space.raise_element(&window, false);
                    self.focus_window_from_pointer(Some(wl_surface.clone()), serial);

                    let start_data = PointerGrabStartData {
                        focus: Some((wl_surface.clone(), loc.to_f64())),
                        button,
                        location: pointer.current_location(),
                    };
                    let model_rect = self
                        .spatial
                        .ocean
                        .floating_rect(&wl_surface)
                        .unwrap_or(rect);
                    let grab =
                        ResizeSurfaceGrab::start(start_data, window, edge, model_rect, view_scale);
                    pointer.set_grab(self, grab, serial, Focus::Clear);
                    return true;
                }
            }
        }
        false
    }

    /// Starts a BSP or cascade split-border resize grab when clicking in a tiled gap.
    pub(super) fn try_split_resize_grab(
        &mut self,
        pointer: &PointerHandle<Tide>,
        button: u32,
        serial: Serial,
    ) -> bool {
        let output_area = self
            .output_for_point(pointer.current_location())
            .and_then(|output| {
                let output_geo = self.space.output_geometry(&output)?;
                let mut area = layer_map_for_output(&output).non_exclusive_zone();
                area.loc += output_geo.loc;
                Some((output, area))
            });
        if let Some((output, area)) = output_area {
            let workspace = self
                .spatial
                .workspaces
                .layout
                .active_workspace(&output.name());
            let gap = self.gaps_for(&output.name(), workspace);
            let hit = self.spatial.workspaces.layout.hit_test_split(
                &output.name(),
                workspace,
                area,
                gap,
                pointer.current_location(),
            );
            if let Some(hit) = hit {
                let handles = self.connected_resize_handles(&hit);
                if !handles.is_empty() {
                    let start_data = PointerGrabStartData {
                        focus: None,
                        button,
                        location: pointer.current_location(),
                    };
                    let grab = TileResizeGrab::start(start_data, handles);
                    pointer.set_grab(self, grab, serial, Focus::Clear);
                    return true;
                }
            }

            // BSP found no split boundary here -- try
            // cascade's own grid boundaries next.
            let cascade_hit = self.spatial.workspaces.layout.cascade_hit_test(
                &output.name(),
                workspace,
                area,
                gap,
                pointer.current_location(),
            );
            if let Some(hit) = cascade_hit {
                let start_data = PointerGrabStartData {
                    focus: None,
                    button,
                    location: pointer.current_location(),
                };
                let grab = CascadeResizeGrab::start(start_data, vec![hit]);
                pointer.set_grab(self, grab, serial, Focus::Clear);
                return true;
            }
        }
        false
    }
}
