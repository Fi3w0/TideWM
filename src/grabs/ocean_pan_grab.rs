//! Direct manipulation grab for Ocean's empty world canvas.
//!
//! TideWM keeps pointer coordinates in output/screen space, while Ocean's
//! camera origin is world space. Each screen-pixel drag therefore moves the
//! camera by the inverse delta divided by zoom: the canvas remains attached
//! to the pointer at every scale without moving any window geometry.

use crate::{state::ocean_nav::input_ms, tide_core::ocean_momentum::PanTracker, Tide};
use smithay::{
    input::pointer::{
        ButtonEvent, GrabStartData as PointerGrabStartData, MotionEvent, PointerGrab,
        PointerInnerHandle, RelativeMotionEvent,
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point},
};

pub struct OceanPanGrab {
    pub start_data: PointerGrabStartData<Tide>,
    pub output: String,
    last_location: Point<f64, Logical>,
    /// Recent camera motion, so releasing mid-flick keeps the canvas gliding.
    tracker: PanTracker,
    released: bool,
    /// When the last motion arrived, by this machine's clock.
    last_motion: Option<std::time::Instant>,
}

impl OceanPanGrab {
    pub fn start(start_data: PointerGrabStartData<Tide>, output: String) -> Self {
        let last_location = start_data.location;
        Self {
            start_data,
            output,
            last_location,
            tracker: PanTracker::default(),
            released: false,
            last_motion: None,
        }
    }

    /// Lets the canvas glide on at the speed it had, once. `at_ms` is the
    /// release time on the event clock. A grab that ends without a button
    /// (a gesture ending, or a teardown) judges the release by the time that
    /// really passed since the last motion, so a stale velocity never glides.
    fn release(&mut self, data: &mut Tide, at_ms: Option<u64>) {
        if std::mem::replace(&mut self.released, true) {
            return;
        }
        let at_ms = at_ms.or_else(|| {
            let waited = self.last_motion?.elapsed().as_millis() as u64;
            Some(self.tracker.last_ms()? + waited)
        });
        if let Some(at_ms) = at_ms {
            data.ocean_release_pan(&self.output, &self.tracker, at_ms);
        }
    }
}

impl PointerGrab<Tide> for OceanPanGrab {
    fn motion(
        &mut self,
        data: &mut Tide,
        handle: &mut PointerInnerHandle<'_, Tide>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        handle.motion(data, None, event);
        let delta = event.location - self.last_location;
        self.last_location = event.location;
        if data.output_by_name(&self.output).is_none() {
            return;
        }
        let camera_delta =
            camera_delta_for_drag(delta, data.spatial.ocean.camera(&self.output).zoom);
        data.spatial
            .ocean
            .pan(&self.output, camera_delta.x, camera_delta.y);
        self.tracker
            .push(input_ms(event.time), camera_delta.x, camera_delta.y);
        self.last_motion = Some(std::time::Instant::now());
        data.request_redraw();
    }

    fn relative_motion(
        &mut self,
        data: &mut Tide,
        handle: &mut PointerInnerHandle<'_, Tide>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &RelativeMotionEvent,
    ) {
        handle.relative_motion(data, None, event);
    }

    fn button(
        &mut self,
        data: &mut Tide,
        handle: &mut PointerInnerHandle<'_, Tide>,
        event: &ButtonEvent,
    ) {
        handle.button(data, event);
        if !handle.current_pressed().contains(&self.start_data.button) {
            self.release(data, Some(input_ms(event.time)));
            handle.unset_grab(self, data, event.serial, event.time, true);
            // Canvas panning clears pointer focus while the grab is active.
            // Re-resolve it at the release location after the grab releases
            // the pointer handle, so the window under the cursor gets its
            // hover/cursor state back without requiring another motion.
            data.queue_pointer_focus_refresh();
        }
    }

    forward_pointer_events!();

    fn start_data(&self) -> &PointerGrabStartData<Tide> {
        &self.start_data
    }

    fn unset(&mut self, data: &mut Tide) {
        self.release(data, None);
        data.queue_pointer_focus_refresh();
    }
}

fn camera_delta_for_drag(screen_delta: Point<f64, Logical>, zoom: f64) -> Point<f64, Logical> {
    let zoom = zoom.max(0.05);
    Point::from((-screen_delta.x / zoom, -screen_delta.y / zoom))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_stays_attached_to_pointer_at_every_zoom() {
        assert_eq!(
            camera_delta_for_drag(Point::from((40.0, -20.0)), 1.0),
            Point::from((-40.0, 20.0))
        );
        assert_eq!(
            camera_delta_for_drag(Point::from((40.0, -20.0)), 0.5),
            Point::from((-80.0, 40.0))
        );
        assert_eq!(
            camera_delta_for_drag(Point::from((40.0, -20.0)), 2.0),
            Point::from((-20.0, 10.0))
        );
    }
}
