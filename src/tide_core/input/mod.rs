//! Input event dispatch: one method per event kind, in the sibling modules.

mod axis;
mod button;
mod canvas_nav;
mod canvas_pan;
mod cooldown;
mod device_config;
mod devices;
mod gestures;
mod grab_start;
mod hold;
mod hold_state;
mod key_flags;
mod keybind_match;
mod keyboard;
mod modal;
mod pinch_hold;
mod pointer;
mod pointer_bind;
mod pointer_bind_state;
mod pointer_class;
mod pointer_constraint;
mod swipe_nav;
mod tablet;
mod touch;
mod wheel_bind;
mod wheel_bind_state;

pub(crate) use hold::HoldRuntime;
pub(crate) use key_flags::KeyFlagRuntime;
pub(crate) use pointer_bind::PointerBindRuntime;

use smithay::{
    backend::{
        input::{Device as SmithayInputDevice, InputBackend, InputEvent, InputTime},
        winit::WinitVirtualDevice,
    },
    input::tablet::TabletSeatTrait,
    output::Output,
    reexports::input::Device as InputDevice,
    utils::SERIAL_COUNTER,
    wayland::{virtual_keyboard::VirtualKeyboardDevice, virtual_pointer::VirtualPointerDevice},
};

use std::collections::HashMap;

use crate::state::Tide;

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;

/// Lets the shared input path query the udev-only mapping cache without
/// allocating a device id/name on every event. The nested backend has one
/// simulated output and deliberately keeps its existing behavior.
pub(crate) trait MappedInputDevice: SmithayInputDevice {
    fn configured_output(&self, mappings: &HashMap<InputDevice, Output>) -> Option<Output>;

    /// The device as a `zwp_virtual_keyboard_v1` keyboard, if it is one.
    fn virtual_keyboard(&self) -> Option<&VirtualKeyboardDevice> {
        None
    }
}

impl MappedInputDevice for InputDevice {
    fn configured_output(&self, mappings: &HashMap<InputDevice, Output>) -> Option<Output> {
        mappings.get(self).cloned()
    }
}

impl MappedInputDevice for VirtualKeyboardDevice {
    fn configured_output(&self, _mappings: &HashMap<InputDevice, Output>) -> Option<Output> {
        None
    }

    fn virtual_keyboard(&self) -> Option<&VirtualKeyboardDevice> {
        Some(self)
    }
}

impl MappedInputDevice for VirtualPointerDevice {
    fn configured_output(&self, _mappings: &HashMap<InputDevice, Output>) -> Option<Output> {
        // A `zwlr_virtual_pointer_v1` carries its own output choice; an
        // absolute position is relative to that output, not the layout.
        self.output()
    }
}

impl MappedInputDevice for WinitVirtualDevice {
    fn configured_output(&self, _mappings: &HashMap<InputDevice, Output>) -> Option<Output> {
        None
    }
}

impl Tide {
    /// Maps a touch (or any other absolute-position) event onto the output
    /// cached for its libinput device. An unconfigured device, a disconnected
    /// target, and the nested winit device all retain the old first-output
    /// behavior.
    /// Ends every touch and tablet-tool sequence a client is in the middle
    /// of. Called when the session locks and when a compositor modal (the
    /// screencast picker, the minimap peek) starts consuming contacts, so no
    /// window behind it keeps a finger or a pen tip it never sees lift, and
    /// the next contact starts fresh on whatever is on top.
    pub(crate) fn end_input_sequences(&mut self) {
        self.cancel_touch_sequences();
        self.cancel_pointer_bind();
        let time = InputTime::now();
        for tool in self.seat.tablet_seat().get_tools().into_values() {
            tool.unset_grab(self, SERIAL_COUNTER.next_serial(), time);
            let Some(location) = tool.current_location() else {
                continue;
            };
            // A motion onto no surface sends the focused client the tip
            // and button releases and proximity_out; the next axis event
            // enters whatever is under the pen then.
            tool.motion(
                self,
                None,
                &smithay::input::tablet::tool::MotionEvent {
                    location,
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            tool.frame(self, time);
        }
    }

    pub(crate) fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>)
    where
        I::Device: MappedInputDevice,
    {
        let motion = matches!(
            event,
            InputEvent::PointerMotion { .. } | InputEvent::PointerMotionAbsolute { .. }
        );
        self.dispatch_input_event(event);
        if motion {
            // `last_activity` was stamped as this event entered dispatch, so
            // Ebb's report-only pointer cost needs one more clock read.
            self.ebb
                .watch
                .pointer_motion(self.input.last_activity.elapsed());
        }
    }

    fn dispatch_input_event<I: InputBackend>(&mut self, event: InputEvent<I>)
    where
        I::Device: MappedInputDevice,
    {
        // Device topology changes aren't user activity; every other variant
        // reaching this function is a real keyboard/pointer/touch event.
        if !matches!(
            event,
            InputEvent::DeviceAdded { .. } | InputEvent::DeviceRemoved { .. }
        ) {
            self.idle_notifier_state.notify_activity(&self.seat);
            self.input.last_activity = std::time::Instant::now();
        }
        if self.handle_dpms_input(&event) {
            return;
        }

        let gesture = match &event {
            InputEvent::GestureSwipeBegin { .. }
            | InputEvent::GesturePinchBegin { .. }
            | InputEvent::GestureHoldBegin { .. } => Some(modal::GesturePhase::Begin),
            InputEvent::GestureSwipeUpdate { .. } | InputEvent::GesturePinchUpdate { .. } => {
                Some(modal::GesturePhase::Update)
            }
            InputEvent::GestureSwipeEnd { .. }
            | InputEvent::GesturePinchEnd { .. }
            | InputEvent::GestureHoldEnd { .. } => Some(modal::GesturePhase::End),
            _ => None,
        };
        if gesture.is_some_and(|phase| self.region_pick_swallows_gesture(phase)) {
            return;
        }

        match event {
            InputEvent::Keyboard { event, .. } => self.handle_keyboard::<I>(event),
            InputEvent::PointerMotion { event, .. } => self.handle_pointer_motion::<I>(event),
            InputEvent::PointerMotionAbsolute { event, .. } => {
                self.handle_pointer_motion_absolute::<I>(event)
            }
            InputEvent::PointerButton { event, .. } => self.handle_pointer_button::<I>(event),
            InputEvent::TouchDown { event, .. } => self.handle_touch_down::<I>(event),
            InputEvent::TouchMotion { event, .. } => self.handle_touch_motion::<I>(event),
            InputEvent::TouchUp { event, .. } => self.handle_touch_up::<I>(event),
            InputEvent::TouchFrame { .. } => {
                if let Some(touch) = self.seat.get_touch() {
                    touch.frame(self);
                }
            }
            InputEvent::TouchCancel { .. } => self.cancel_touch_sequences(),
            InputEvent::TabletToolAxis { event, .. } => self.handle_tablet_tool_axis::<I>(event),
            InputEvent::TabletToolProximity { event, .. } => {
                self.handle_tablet_tool_proximity::<I>(event)
            }
            InputEvent::TabletToolTip { event, .. } => self.handle_tablet_tool_tip::<I>(event),
            InputEvent::TabletToolButton { event, .. } => {
                self.handle_tablet_tool_button::<I>(event)
            }
            InputEvent::DeviceAdded { device } => self.handle_device_added::<I>(device),
            InputEvent::DeviceRemoved { device } => self.handle_device_removed::<I>(device),
            InputEvent::PointerAxis { event, .. } => self.handle_pointer_axis::<I>(event),
            InputEvent::SwitchToggle { event, .. } => self.handle_switch_toggle::<I>(event),
            InputEvent::GestureSwipeBegin { event, .. } => {
                self.handle_gesture_swipe_begin::<I>(event)
            }
            InputEvent::GestureSwipeUpdate { event, .. } => {
                self.handle_gesture_swipe_update::<I>(event)
            }
            InputEvent::GestureSwipeEnd { event, .. } => self.handle_gesture_swipe_end::<I>(event),
            InputEvent::GesturePinchBegin { event, .. } => {
                self.handle_gesture_pinch_begin::<I>(event)
            }
            InputEvent::GesturePinchUpdate { event, .. } => {
                self.handle_gesture_pinch_update::<I>(event)
            }
            InputEvent::GesturePinchEnd { event, .. } => self.handle_gesture_pinch_end::<I>(event),
            InputEvent::GestureHoldBegin { event, .. } => {
                self.handle_gesture_hold_begin::<I>(event)
            }
            InputEvent::GestureHoldEnd { event, .. } => self.handle_gesture_hold_end::<I>(event),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
