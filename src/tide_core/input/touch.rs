//! Touchscreen events.

use smithay::{
    backend::input::{AbsolutePositionEvent, Event, InputBackend, InputTime, TouchEvent},
    input::touch::{
        DownEvent as TouchDownData, MotionEvent as TouchMotionData, UpEvent as TouchUpData,
    },
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::shell::wlr_layer::KeyboardInteractivity,
};

use super::MappedInputDevice;
use crate::state::{SessionLock, Tide};

impl Tide {
    pub(super) fn handle_touch_down<I: InputBackend>(&mut self, event: I::TouchDownEvent)
    where
        I::Device: MappedInputDevice,
    {
        #[cfg(feature = "screencast")]
        if self.screencast_picker.is_some() {
            return;
        }
        if self.live_overview.is_some() {
            if let Some(location) = self.touch_location(&event) {
                self.overview_click(location);
            }
            return;
        }
        if self.minimap_peek.is_some() || self.live_overview.is_some() {
            return;
        }
        let Some(touch) = self.seat.get_touch() else {
            return;
        };
        let Some(location) = self.touch_location(&event) else {
            return;
        };
        let serial = SERIAL_COUNTER.next_serial();
        let under = self.surface_under(location);
        touch.down(
            self,
            under.clone(),
            &TouchDownData {
                slot: event.slot(),
                location,
                serial,
                time: event.time(),
            },
        );
        self.input.touch_slots.insert(event.slot(), location);

        // Touch is an activation gesture just like a primary-button
        // press. Keep the actual wl_touch target above unchanged,
        // but route WM focus through the same centralized window/
        // layer authority pointer clicks use. Locked sessions only
        // forward to the lock surface and never alter WM focus.
        if matches!(self.session_lock, SessionLock::Unlocked) {
            if let Some(layer) = self.layer_under_pointer(location) {
                if layer.cached_state().keyboard_interactivity != KeyboardInteractivity::None {
                    self.focus_layer(layer.wl_surface().clone(), serial);
                }
            } else if self.exclusive_layer().is_none() {
                if let Some((window, _)) = self.window_under(location) {
                    let surface = window.toplevel().unwrap().wl_surface().clone();
                    if !self.spatial.workspaces.layout.contains(&surface) {
                        self.space.raise_element(&window, false);
                    }
                    self.focus_window_from_pointer(Some(surface), serial);
                } else if under.is_none() {
                    self.focus_window_from_pointer(None, serial);
                }
            }
        }
    }

    pub(super) fn handle_touch_motion<I: InputBackend>(&mut self, event: I::TouchMotionEvent)
    where
        I::Device: MappedInputDevice,
    {
        #[cfg(feature = "screencast")]
        if self.screencast_picker.is_some() {
            return;
        }
        if self.minimap_peek.is_some() || self.live_overview.is_some() {
            return;
        }
        let Some(touch) = self.seat.get_touch() else {
            return;
        };
        let Some(location) = self.touch_location(&event) else {
            return;
        };
        let under = self.surface_under(location);
        if let Some(last) = self.input.touch_slots.get_mut(&event.slot()) {
            *last = location;
        }
        touch.motion(
            self,
            under,
            &TouchMotionData {
                slot: event.slot(),
                location,
                time: event.time(),
            },
        );
    }

    pub(super) fn handle_touch_up<I: InputBackend>(&mut self, event: I::TouchUpEvent)
    where
        I::Device: MappedInputDevice,
    {
        // The slot ends here whether or not a modal swallows it.
        self.input.touch_slots.remove(&event.slot());
        #[cfg(feature = "screencast")]
        if self.screencast_picker.is_some() {
            return;
        }
        if self.minimap_peek.is_some() || self.live_overview.is_some() {
            return;
        }
        let Some(touch) = self.seat.get_touch() else {
            return;
        };
        let serial = SERIAL_COUNTER.next_serial();
        touch.up(
            self,
            &TouchUpData {
                slot: event.slot(),
                serial,
                time: event.time(),
            },
        );
    }

    /// Sends `wl_touch.cancel` to every client with a finger down. Smithay's
    /// own cancel only reaches slots with events since the last frame, so
    /// each live slot first gets a motion at its last location.
    pub(super) fn cancel_touch_sequences(&mut self) {
        let slots: Vec<_> = self.input.touch_slots.drain().collect();
        let Some(touch) = self.seat.get_touch() else {
            return;
        };
        touch.unset_grab(self);
        if slots.is_empty() {
            return;
        }
        let time = InputTime::now();
        for (slot, location) in slots {
            touch.motion(
                self,
                None,
                &TouchMotionData {
                    slot,
                    location,
                    time,
                },
            );
        }
        touch.cancel(self);
    }

    pub(super) fn touch_location<I: InputBackend, E: AbsolutePositionEvent<I>>(
        &self,
        event: &E,
    ) -> Option<Point<f64, Logical>>
    where
        I::Device: MappedInputDevice,
    {
        self.absolute_location(event)
    }
}
