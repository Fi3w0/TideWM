//! Workspace swipe and swim camera navigation, and the gesture-started modifier move.

use std::time::Duration;

use smithay::{
    input::pointer::{Focus, GrabStartData as PointerGrabStartData},
    utils::SERIAL_COUNTER,
};

use super::BTN_LEFT;
use crate::{
    config::Direction,
    grabs::{GrabCompletion, MoveSurfaceGrab, OceanPanGrab, OceanTileMoveGrab, TileMoveGrab},
    state::Tide,
};

/// Resolves a completed horizontal workspace swipe. Vertical/diagonal
/// gestures are ignored even if their X component happens to cross the
/// threshold, and workspace numbering never wraps through the reserved
/// scratchpad workspace 0.
pub(super) fn workspace_swipe_target(
    current: u32,
    delta_x: f64,
    delta_y: f64,
    threshold: f64,
) -> Option<u32> {
    if delta_x.abs() < threshold || delta_x.abs() <= delta_y.abs() {
        return None;
    }
    if delta_x < 0.0 {
        current.checked_add(1)
    } else if current > 1 {
        Some(current - 1)
    } else {
        None
    }
}

/// Resolves how many of a swim drag's requested whole-spot `advances` can
/// actually land, applying the same boundary guard `workspace_swipe_target`
/// above already established for the discrete switch: never step down into
/// the reserved scratchpad workspace 0, never overflow stepping up. Stops
/// at the first refused step rather than silently dropping the remainder,
/// so a fast fling against either edge lands exactly on it. Returns the
/// landing workspace and how many of the requested steps actually applied
/// (same sign as `advances`, shorter in magnitude when a boundary was hit)
/// so the caller can fold any refused remainder back into the camera.
pub(super) fn swim_advance_target(current: u32, advances: i32) -> (u32, i32) {
    if advances > 0 {
        // Same boundary as the old per-step `checked_add(1)`: refuse only
        // at `u32::MAX`. `advances` is a positive `i32`, so `steps` is
        // always <= `i32::MAX` and the final cast back is lossless.
        let room = u32::MAX - current;
        let steps = (advances as u32).min(room);
        (current + steps, steps as i32)
    } else if advances < 0 {
        // Same boundary as the old `(workspace > 1).then(...)`: refuse at
        // 1, never step into the reserved scratchpad workspace 0. `room`
        // is capped at `i32::MAX` so `-(steps as i32)` can never overflow
        // even if `current` were implausibly close to `u32::MAX`.
        let room = current.saturating_sub(1).min(i32::MAX as u32);
        let steps = advances.unsigned_abs().min(room);
        (current - steps, -(steps as i32))
    } else {
        (current, 0)
    }
}

pub(super) fn completed_swipe_direction(
    delta_x: f64,
    delta_y: f64,
    threshold: f64,
) -> Option<Direction> {
    if delta_x.abs().max(delta_y.abs()) < threshold {
        return None;
    }
    if delta_x.abs() > delta_y.abs() {
        Some(if delta_x < 0.0 {
            Direction::Left
        } else {
            Direction::Right
        })
    } else {
        Some(if delta_y < 0.0 {
            Direction::Up
        } else {
            Direction::Down
        })
    }
}

pub(super) fn modifier_move_completed(cancelled: bool, unlocked: bool) -> bool {
    !cancelled && unlocked
}

impl Tide {
    pub(super) fn run_workspace_swipe(&mut self, delta_x: f64, delta_y: f64, threshold: f64) {
        if let Some(output) = self.primary_output() {
            let current = self
                .spatial
                .workspaces
                .layout
                .active_workspace(&output.name());
            if let Some(target) = workspace_swipe_target(current, delta_x, delta_y, threshold) {
                self.switch_workspace(&output, target);
            }
        }
    }

    /// Drives the swim camera for one gesture-update tick: converts the raw
    /// pixel delta into spot-widths (`workspace_swipe_distance` is one full
    /// spot, `swim.response` the gain on top), drags the camera, and applies
    /// any whole-spot advances that fall out to the real discrete workspace
    /// axis via `switch_workspace_immediate` -- the wave-transition capture
    /// `switch_workspace` would otherwise queue is redundant here, the
    /// camera already owns the outgoing/incoming visual. A step the axis
    /// refuses (the scratchpad boundary) is folded back into the camera
    /// instead of vanishing, so pressing against the edge reads as
    /// resistance rather than the pan silently doing nothing.
    pub(super) fn run_swim_update(&mut self, delta_x: f64) {
        let Some(output) = self.primary_output() else {
            return;
        };
        let output_name = output.name();
        let distance = self
            .config
            .input
            .touchpad
            .workspace_swipe_distance
            .unwrap_or(200.0)
            .max(1.0);
        let delta_spots = (-delta_x / distance) as f32 * self.config.swim.response;
        let camera = self
            .render
            .motion
            .swim_cameras
            .entry(output_name.clone())
            .or_default();
        let advances = camera.drag(delta_spots);
        if advances != 0 {
            let current = self
                .spatial
                .workspaces
                .layout
                .active_workspace(&output_name);
            let (target, applied) = swim_advance_target(current, advances);
            if applied != advances {
                if let Some(camera) = self.render.motion.swim_cameras.get_mut(&output_name) {
                    camera.cancel_advance(advances - applied);
                }
            }
            if target != current {
                self.switch_workspace_immediate(&output, target);
            }
        }
        self.request_redraw();
    }

    /// Ends a swim-driven gesture. `cancelled` (backend-cancelled, or a
    /// session lock racing in mid-drag) snaps the camera to rest
    /// immediately rather than running a multi-hundred-ms spring while
    /// locked; otherwise the residual offset springs back to rest over
    /// `swim.snap_duration_ms` -- a no-op if the drag already ended on
    /// (near) a spot boundary. The workspace crossing itself already
    /// happened live in `run_swim_update`; this only settles the visual.
    pub(crate) fn run_swim_release(&mut self, cancelled: bool) {
        let Some(output) = self.primary_output() else {
            return;
        };
        if let Some(camera) = self.render.motion.swim_cameras.get_mut(&output.name()) {
            if cancelled {
                camera.snap_to_rest();
            } else {
                let duration = Duration::from_millis(u64::from(self.config.swim.snap_duration_ms));
                camera.release(duration);
            }
        }
        self.request_redraw();
    }

    /// `pointer_modifier` + a configured-finger-count touchpad swipe: the
    /// gesture counterpart of `pointer_modifier`+left-drag, needing no
    /// button press at all -- the two-finger touch itself is the "grab".
    /// Starts the exact same grab types the mouse path uses (so drag feel,
    /// tile-swap, and floating reattachment logic live in one place only),
    /// then `InputEvent::GestureSwipeUpdate`/`GestureSwipeEnd` drive it with
    /// synthetic `MotionEvent`s and a direct `unset_grab` instead of a real
    /// button release. Returns `None` when there's nothing to grab (a
    /// fullscreen/maximized window, or empty canvas outside Ocean), leaving
    /// the gesture free to forward to the focused client as usual.
    pub(super) fn start_gesture_modifier_move(&mut self) -> Option<GrabCompletion> {
        let pointer = self.seat.get_pointer().unwrap();
        let location = pointer.current_location();
        let serial = SERIAL_COUNTER.next_serial();
        let completion = GrabCompletion::default();

        let Some((window, loc)) = self.window_under(location) else {
            if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
                return None;
            }
            let output = self.output_for_point(location)?;
            let start_data = PointerGrabStartData {
                focus: None,
                button: BTN_LEFT,
                location,
            };
            pointer.set_grab(
                self,
                OceanPanGrab::start(start_data, output.name()),
                serial,
                Focus::Clear,
            );
            return Some(completion);
        };

        let wl_surface = window.toplevel().unwrap().wl_surface().clone();
        if self.fullscreen.contains_key(&wl_surface) || self.maximized.contains_key(&wl_surface) {
            // Output-owned placements; same exclusion the mouse path uses.
            return None;
        }

        self.focus_window_from_pointer(Some(wl_surface.clone()), serial);
        let start_data = PointerGrabStartData {
            focus: Some((wl_surface.clone(), loc.to_f64())),
            button: BTN_LEFT,
            location,
        };

        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
            && self.config.ocean.smart_tiling
            && self.spatial.ocean.is_tiled(&wl_surface)
        {
            let output = self
                .output_for_point(location)
                .map(|output| output.name())?;
            let initial_rect = self.spatial.ocean.world_rect(
                &wl_surface,
                self.config.gaps,
                self.config.bsp_split_bias,
            )?;
            let view_scale = self.spatial.ocean.camera(&output).zoom;
            let grab = OceanTileMoveGrab::start(
                start_data,
                window,
                wl_surface,
                output,
                initial_rect.loc,
                view_scale,
            )
            .with_completion(completion.clone());
            pointer.set_grab(self, grab, serial, Focus::Clear);
            return Some(completion);
        }

        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
            && self.config.ocean.freeform_windows
            && self.spatial.ocean.is_tiled(&wl_surface)
        {
            self.toggle_floating(&wl_surface);
            let model_rect = self.spatial.ocean.floating_rect(&wl_surface)?;
            self.spatial.ocean.raise_floating(&wl_surface);
            self.space.raise_element(&window, false);
            let view_scale = self
                .output_for_point(location)
                .map(|output| self.spatial.ocean.camera(&output.name()).zoom)
                .unwrap_or(1.0);
            let last_location = start_data.location;
            pointer.set_grab(
                self,
                MoveSurfaceGrab {
                    start_data,
                    window,
                    initial_window_location: model_rect.loc,
                    view_scale,
                    smart_attach_ocean: self.config.ocean.smart_tiling,
                    last_location,
                    completion: completion.clone(),
                },
                serial,
                Focus::Clear,
            );
            return Some(completion);
        }

        if !self.spatial.workspaces.layout.contains(&wl_surface)
            && !self.spatial.ocean.is_tiled(&wl_surface)
        {
            self.spatial.ocean.raise_floating(&wl_surface);
            self.space.raise_element(&window, false);
            let model_loc = self
                .spatial
                .ocean
                .floating_rect(&wl_surface)
                .map(|rect| rect.loc)
                .unwrap_or(loc);
            let view_scale = self
                .output_for_point(location)
                .map(|output| self.spatial.ocean.camera(&output.name()).zoom)
                .unwrap_or(1.0);
            let last_location = start_data.location;
            pointer.set_grab(
                self,
                MoveSurfaceGrab {
                    start_data,
                    window,
                    initial_window_location: model_loc,
                    view_scale,
                    smart_attach_ocean: self.spatial.engine.ownership()
                        == crate::config::SpatialOwnership::Ocean
                        && self.config.ocean.smart_tiling,
                    last_location,
                    completion: completion.clone(),
                },
                serial,
                Focus::Clear,
            );
            return Some(completion);
        }

        let output = self
            .spatial
            .workspaces
            .layout
            .output_of(&wl_surface)
            .map(str::to_string);
        let workspace = self.spatial.workspaces.layout.workspace_of(&wl_surface);
        let (Some(output), Some(workspace)) = (output, workspace) else {
            return None;
        };
        let grab = TileMoveGrab::start(start_data, window, wl_surface, output, workspace, loc)
            .with_completion(completion.clone());
        pointer.set_grab(self, grab, serial, Focus::Clear);
        Some(completion)
    }
}
