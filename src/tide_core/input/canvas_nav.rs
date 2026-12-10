//! Ocean canvas navigation from the touchpad and wheel: scroll, swipe and
//! pinch pan and zoom the camera without a button held.
//!
//! The rule that keeps apps usable: over empty canvas every gesture goes to
//! the camera; over a window it goes to the window, unless the pointer
//! modifier is held, which hands it to the camera anywhere.

use smithay::{
    backend::input::{Axis, AxisSource, Event, InputBackend, InputTime, PointerAxisEvent},
    utils::{Logical, Point},
};

use crate::state::{ocean_nav::input_ms, CompositorGesture, Tide};
use crate::tide_core::ocean_momentum::PanTracker;

impl Tide {
    /// True when the camera, not a client, should take a gesture at `location`.
    fn canvas_owns_gesture_at(&self, location: Point<f64, Logical>) -> bool {
        if self.exclusive_layer().is_some() {
            return false;
        }
        self.pointer_modifier_held()
            || (self.window_under(location).is_none()
                && self.layer_under_pointer(location).is_none())
    }

    fn pointer_modifier_held(&self) -> bool {
        self.config
            .pointer_modifier
            .is_held_by(self.held_modifiers())
    }

    /// Two-finger scroll that pans the canvas. Returns true when the event
    /// was the camera's and must not reach a client.
    pub(crate) fn ocean_scroll_navigation<I: InputBackend>(
        &mut self,
        event: &I::PointerAxisEvent,
        horizontal: f64,
        vertical: f64,
    ) -> bool {
        if !self.ocean_navigation_enabled()
            || !self.config.ocean.nav.scroll_pan
            || !matches!(event.source(), AxisSource::Finger | AxisSource::Continuous)
        {
            return false;
        }
        let location = self.seat.get_pointer().unwrap().current_location();
        let Some(output) = self.output_for_point(location).map(|output| output.name()) else {
            return false;
        };
        // libinput reports the lift as an event whose present axes are all
        // zero; an axis that was not scrolling is absent, not `Some(0.0)`.
        let (h, v) = (event.amount(Axis::Horizontal), event.amount(Axis::Vertical));
        let stop = event.source() == AxisSource::Finger
            && (h.is_some() || v.is_some())
            && h.unwrap_or(0.0) == 0.0
            && v.unwrap_or(0.0) == 0.0;
        if stop {
            // The lift of fingers that were panning ends that pan, even when
            // an idle pause already released it; any other stop is a client's.
            let owed = std::mem::take(&mut self.input.ocean_nav.stop_owed);
            if owed {
                self.ocean_scroll_pan(&output, (0.0, 0.0), Event::time(event), true);
            }
            return owed;
        }
        let continuing = self.input.ocean_nav.scroll_pan.is_some();
        if !(continuing || self.canvas_owns_gesture_at(location)) {
            self.input.ocean_nav.stop_owed = false;
            return false;
        }
        if horizontal == 0.0 && vertical == 0.0 {
            return false;
        }
        self.input.ocean_nav.stop_owed = true;
        // Scrolling down moves the view down, like paging a document.
        self.ocean_scroll_pan(&output, (-horizontal, -vertical), Event::time(event), false);
        true
    }

    /// A pinch that zooms the canvas around the pointer. True when claimed.
    pub(crate) fn ocean_pinch_begin(&mut self) -> bool {
        if !self.ocean_navigation_enabled()
            || !self.config.ocean.nav.pinch_zoom
            || !self.config.ocean.zoom_enabled
        {
            return false;
        }
        let location = self.seat.get_pointer().unwrap().current_location();
        if !self.canvas_owns_gesture_at(location) {
            return false;
        }
        let Some(output) = self.output_for_point(location).map(|output| output.name()) else {
            return false;
        };
        let start_zoom = self.spatial.ocean.camera_target(&output).zoom;
        self.input.compositor_gesture = Some(CompositorGesture::CanvasPinch { output, start_zoom });
        true
    }

    /// Follows the fingers: the zoom is the start zoom times the pinch scale,
    /// applied at once, around the pointer.
    pub(crate) fn ocean_pinch_update(&mut self, scale: f64) {
        let Some(CompositorGesture::CanvasPinch { output, start_zoom }) =
            &self.input.compositor_gesture
        else {
            return;
        };
        let (output, start_zoom) = (output.clone(), *start_zoom);
        let (min, max) = self.ocean_zoom_limits();
        let location = self.seat.get_pointer().unwrap().current_location();
        let Some(geometry) = self
            .output_by_name(&output)
            .and_then(|output| self.space.output_geometry(&output))
        else {
            return;
        };
        let target = (start_zoom * scale).clamp(min, max);
        self.spatial.ocean.zoom_at(
            &output,
            location - geometry.loc.to_f64(),
            target,
            std::time::Duration::ZERO,
        );
        self.queue_pointer_focus_refresh();
        self.request_redraw();
    }

    /// Starts the swipe that pans the canvas anywhere, when its finger count
    /// is the configured one.
    pub(crate) fn ocean_swipe_begin(&mut self, fingers: u32) -> bool {
        if !self.ocean_navigation_enabled()
            || self.config.ocean.nav.swipe_pan_fingers != fingers
            || self.exclusive_layer().is_some()
            || self.seat.get_pointer().unwrap().is_grabbed()
        {
            return false;
        }
        let location = self.seat.get_pointer().unwrap().current_location();
        let Some(output) = self.output_for_point(location).map(|output| output.name()) else {
            return false;
        };
        self.input.compositor_gesture = Some(CompositorGesture::CanvasPan {
            output,
            tracker: PanTracker::default(),
        });
        true
    }

    pub(crate) fn ocean_swipe_update(&mut self, delta: Point<f64, Logical>, at: InputTime) {
        let Some(CompositorGesture::CanvasPan { output, .. }) = &self.input.compositor_gesture
        else {
            return;
        };
        let output = output.clone();
        let gain = self.config.ocean.nav.touchpad_pan_speed;
        let moved = self.ocean_pan_by_fingers(&output, (delta.x, delta.y), gain);
        if let Some(CompositorGesture::CanvasPan { tracker, .. }) =
            &mut self.input.compositor_gesture
        {
            tracker.push(input_ms(at), moved.0, moved.1);
        }
    }

    /// Ends the pan; fingers lifted mid-flick keep the canvas gliding.
    pub(crate) fn ocean_swipe_end(&mut self, cancelled: bool) {
        let Some(CompositorGesture::CanvasPan { output, tracker }) =
            self.input.compositor_gesture.take()
        else {
            return;
        };
        if !cancelled {
            if let Some(at_ms) = tracker.last_ms() {
                self.ocean_release_pan(&output, &tracker, at_ms);
            }
        }
    }
}
