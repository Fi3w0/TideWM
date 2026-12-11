//! Ocean camera, bookmark and depth actions behind the keybind and tidectl action path.

use std::time::Duration;

use smithay::utils::{Point, SERIAL_COUNTER};

use crate::config::Direction;

use crate::state::Tide;

/// Step direction for an Ocean camera zoom action.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum OceanZoomStep {
    In,
    Out,
    Reset,
}

impl Tide {
    /// Sinks the focused window into Ocean depth or the Classic/Scroll depth stack.
    pub(crate) fn run_sink_window(&mut self) {
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            if !self.config.ocean.depth_enabled {
                return;
            }
            let Some(surface) = self.focused_window_surface() else {
                return;
            };
            let Some(output) = self.primary_output() else {
                return;
            };
            let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
                return;
            };
            if self.spatial.ocean.sink_window(
                &surface,
                &output.name(),
                viewport,
                self.config.gaps,
                self.config.bsp_split_bias,
            ) {
                self.retile();
                self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
            }
        } else {
            self.sink_window();
        }
    }

    /// Steps one depth layer deeper (`down == true`) or shallower (`down == false`).
    pub(crate) fn run_depth_step(&mut self, down: bool) {
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            if !self.config.ocean.depth_enabled {
                return;
            }
            let Some(output) = self.primary_output() else {
                return;
            };
            let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
                return;
            };
            let sway = if down {
                self.config.ocean.camera_sway
            } else {
                -self.config.ocean.camera_sway
            };
            if self.spatial.ocean.navigate_depth(
                &output.name(),
                viewport,
                down,
                (
                    Duration::from_millis(self.config.ocean.camera_animation_ms),
                    sway,
                ),
            ) {
                self.request_redraw();
            }
        } else {
            self.switch_depth(down);
        }
    }

    /// Pans the primary output's Ocean camera one configured step in `direction`.
    pub(crate) fn run_ocean_pan(&mut self, direction: Direction) {
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
            return;
        }
        let Some(output) = self.primary_output() else {
            return;
        };
        let Some(output_geo) = self.space.output_geometry(&output) else {
            return;
        };
        let reef_resized = self
            .spatial
            .ocean
            .ensure_default_reef(&output.name(), output_geo.size);
        let camera = self.spatial.ocean.camera(&output.name());
        let step = self.config.ocean.camera_step as f64 / camera.zoom.max(0.05);
        let (dx, dy) = match direction {
            Direction::Left => (-step, 0.0),
            Direction::Right => (step, 0.0),
            Direction::Up => (0.0, -step),
            Direction::Down => (0.0, step),
        };
        self.spatial.ocean.animate_pan(
            &output.name(),
            dx,
            dy,
            Duration::from_millis(self.config.ocean.camera_animation_ms),
            self.config.ocean.camera_sway,
        );
        if reef_resized {
            self.retile();
        } else {
            self.request_redraw();
        }
    }

    /// Zooms the Ocean camera in, out, or back to 1.0 around the viewport center.
    pub(crate) fn run_ocean_zoom(&mut self, step: OceanZoomStep) {
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean
            || !self.config.ocean.zoom_enabled
        {
            return;
        }
        let Some(output) = self.primary_output() else {
            return;
        };
        let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
            return;
        };
        self.spatial.ocean.ensure_camera(&output.name());
        // From where the camera is heading, so held keys keep adding steps.
        let current = self.spatial.ocean.camera_target(&output.name()).zoom;
        let target = match step {
            OceanZoomStep::In => current * self.config.ocean.zoom_step,
            OceanZoomStep::Out => current / self.config.ocean.zoom_step,
            OceanZoomStep::Reset => 1.0,
        }
        .clamp(self.config.ocean.min_zoom, self.config.ocean.max_zoom);
        self.spatial.ocean.zoom_at(
            &output.name(),
            Point::from((viewport.w as f64 / 2.0, viewport.h as f64 / 2.0)),
            target,
            Duration::from_millis(self.config.ocean.camera_animation_ms),
        );
        self.queue_pointer_focus_refresh();
        self.request_redraw();
    }

    /// Centers the Ocean camera on the currently focused window.
    pub(crate) fn run_ocean_center_focused(&mut self) {
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
            return;
        }
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        let Some(output) = self.primary_output() else {
            return;
        };
        let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
            return;
        };
        let Some(rect) =
            self.spatial
                .ocean
                .world_rect(&surface, self.config.gaps, self.config.bsp_split_bias)
        else {
            return;
        };
        self.spatial.ocean.center_on_rect(
            &output.name(),
            viewport,
            rect,
            Duration::from_millis(self.config.ocean.camera_animation_ms),
            self.config.ocean.camera_sway,
        );
        self.request_redraw();
    }

    /// Dredges the nearest sunk Ocean window back to the surface and focuses it.
    pub(crate) fn run_ocean_dredge_window(&mut self) {
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean
            || !self.config.ocean.depth_enabled
        {
            return;
        }
        let Some(output) = self.primary_output() else {
            return;
        };
        let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
            return;
        };
        if let Some(surface) = self.spatial.ocean.dredge_nearest(
            &output.name(),
            viewport,
            self.config.gaps,
            self.config.bsp_split_bias,
        ) {
            self.retile();
            self.focus_window(Some(surface.clone()), SERIAL_COUNTER.next_serial());
            self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
        }
    }

    /// Brings the focused Ocean depth window to the surface and centers on it.
    pub(crate) fn run_ocean_surface_window(&mut self) {
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean
            || !self.config.ocean.depth_enabled
        {
            return;
        }
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        let Some(output) = self.primary_output() else {
            return;
        };
        let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
            return;
        };
        if let Some(rect) = self.spatial.ocean.surface_window(
            &surface,
            self.config.gaps,
            self.config.bsp_split_bias,
        ) {
            self.retile();
            self.spatial.ocean.center_on_rect(
                &output.name(),
                viewport,
                rect,
                Duration::from_millis(self.config.ocean.camera_animation_ms),
                -self.config.ocean.camera_sway,
            );
            self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
            self.request_redraw();
        }
    }

    /// Animates the primary output's Ocean camera to a named bookmark.
    pub(crate) fn run_ocean_bookmark(&mut self, name: &str) {
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
            return;
        }
        let Some(output) = self.primary_output() else {
            return;
        };
        if self.spatial.ocean.animate_to_bookmark(
            &output.name(),
            name,
            Duration::from_millis(self.config.ocean.camera_animation_ms),
            self.config.ocean.camera_sway,
        ) {
            self.request_redraw();
        } else {
            tracing::warn!(bookmark = %name, "Ocean bookmark not found");
        }
    }

    /// Saves the primary output's current Ocean camera view under a bookmark name.
    pub(crate) fn run_ocean_save_bookmark(&mut self, name: String) {
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
            return;
        }
        let Some(output) = self.primary_output() else {
            return;
        };
        if !self
            .spatial
            .ocean
            .save_bookmark(&output.name(), name.clone())
        {
            tracing::warn!(bookmark = %name, "Ocean runtime bookmark cap reached");
        }
    }
}
