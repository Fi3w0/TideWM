//! Touchpad pinch and hold gestures forwarded to the focused client.

use smithay::{
    backend::input::{
        Event, GestureBeginEvent, GestureEndEvent,
        GesturePinchUpdateEvent as BackendGesturePinchUpdateEvent, InputBackend,
    },
    input::pointer::{
        GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent, GesturePinchEndEvent,
        GesturePinchUpdateEvent,
    },
    utils::SERIAL_COUNTER,
};

use super::MappedInputDevice;
use crate::state::{CompositorGesture, SessionLock, Tide};

impl Tide {
    pub(super) fn handle_gesture_pinch_begin<I: InputBackend>(
        &mut self,
        event: I::GesturePinchBeginEvent,
    ) where
        I::Device: MappedInputDevice,
    {
        let fingers = GestureBeginEvent::fingers(&event);
        let touchpad = &self.config.input.touchpad;
        let compositor_pinch = (touchpad.pinch_in.is_some() || touchpad.pinch_out.is_some())
            && touchpad
                .gesture_pinch_fingers
                .is_some_and(|configured| configured == fingers)
            && matches!(self.session_lock, SessionLock::Unlocked)
            && self.exclusive_layer().is_none();
        if compositor_pinch {
            self.input.compositor_gesture = Some(CompositorGesture::Pinch { scale: 1.0 });
            return;
        }
        if self.ocean_pinch_begin() {
            return;
        }
        let pointer = self.seat.get_pointer().unwrap();
        pointer.gesture_pinch_begin(
            self,
            &GesturePinchBeginEvent {
                serial: SERIAL_COUNTER.next_serial(),
                time: Event::time(&event),
                fingers: GestureBeginEvent::fingers(&event),
            },
        );
    }

    pub(super) fn handle_gesture_pinch_update<I: InputBackend>(
        &mut self,
        event: I::GesturePinchUpdateEvent,
    ) where
        I::Device: MappedInputDevice,
    {
        if let Some(CompositorGesture::Pinch { scale }) = &mut self.input.compositor_gesture {
            *scale = BackendGesturePinchUpdateEvent::scale(&event);
            return;
        }
        if matches!(
            self.input.compositor_gesture,
            Some(CompositorGesture::CanvasPinch { .. })
        ) {
            self.ocean_pinch_update(BackendGesturePinchUpdateEvent::scale(&event));
            return;
        }
        let pointer = self.seat.get_pointer().unwrap();
        pointer.gesture_pinch_update(
            self,
            &GesturePinchUpdateEvent {
                time: Event::time(&event),
                delta: BackendGesturePinchUpdateEvent::delta(&event),
                scale: BackendGesturePinchUpdateEvent::scale(&event),
                rotation: BackendGesturePinchUpdateEvent::rotation(&event),
            },
        );
    }

    pub(super) fn handle_gesture_pinch_end<I: InputBackend>(
        &mut self,
        event: I::GesturePinchEndEvent,
    ) where
        I::Device: MappedInputDevice,
    {
        if matches!(
            self.input.compositor_gesture,
            Some(CompositorGesture::CanvasPinch { .. })
        ) {
            self.input.compositor_gesture = None;
            return;
        }
        if let Some(CompositorGesture::Pinch { scale }) = self.input.compositor_gesture.take() {
            if !GestureEndEvent::cancelled(&event)
                && matches!(self.session_lock, SessionLock::Unlocked)
            {
                let action = if scale <= 0.8 {
                    self.config.input.touchpad.pinch_in.clone()
                } else if scale >= 1.2 {
                    self.config.input.touchpad.pinch_out.clone()
                } else {
                    None
                };
                if let Some(action) = action {
                    self.run_action(action);
                }
            }
            return;
        }
        let pointer = self.seat.get_pointer().unwrap();
        pointer.gesture_pinch_end(
            self,
            &GesturePinchEndEvent {
                serial: SERIAL_COUNTER.next_serial(),
                time: Event::time(&event),
                cancelled: GestureEndEvent::cancelled(&event),
            },
        );
    }

    pub(super) fn handle_gesture_hold_begin<I: InputBackend>(
        &mut self,
        event: I::GestureHoldBeginEvent,
    ) where
        I::Device: MappedInputDevice,
    {
        let pointer = self.seat.get_pointer().unwrap();
        pointer.gesture_hold_begin(
            self,
            &GestureHoldBeginEvent {
                serial: SERIAL_COUNTER.next_serial(),
                time: Event::time(&event),
                fingers: GestureBeginEvent::fingers(&event),
            },
        );
    }

    pub(super) fn handle_gesture_hold_end<I: InputBackend>(&mut self, event: I::GestureHoldEndEvent)
    where
        I::Device: MappedInputDevice,
    {
        let pointer = self.seat.get_pointer().unwrap();
        pointer.gesture_hold_end(
            self,
            &GestureHoldEndEvent {
                serial: SERIAL_COUNTER.next_serial(),
                time: Event::time(&event),
                cancelled: GestureEndEvent::cancelled(&event),
            },
        );
    }
}
