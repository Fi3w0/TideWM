//! An input backend whose only event is a touchpad two-finger scroll, for
//! tests of finger-source scrolling (an absent axis is `None`; a lift is the
//! present axes at zero). The pointer fixture's backend only has wheels.

use crate::handlers::pointer_fixture::TestMouseDevice;
use smithay::backend::input::{
    Axis, AxisRelativeDirection, AxisSource, Event, InputBackend, InputTime, PointerAxisEvent,
    UnusedEvent,
};

pub(super) struct TestPad;

pub(super) struct FingerScroll {
    pub h: Option<f64>,
    pub v: Option<f64>,
    pub at_ms: u32,
}

impl Event<TestPad> for FingerScroll {
    fn time(&self) -> InputTime {
        InputTime::from_millis(self.at_ms)
    }
    fn device(&self) -> TestMouseDevice {
        TestMouseDevice
    }
}

impl PointerAxisEvent<TestPad> for FingerScroll {
    fn amount(&self, axis: Axis) -> Option<f64> {
        if axis == Axis::Vertical {
            self.v
        } else {
            self.h
        }
    }
    fn amount_v120(&self, _axis: Axis) -> Option<f64> {
        None
    }
    fn source(&self) -> AxisSource {
        AxisSource::Finger
    }
    fn relative_direction(&self, _axis: Axis) -> AxisRelativeDirection {
        AxisRelativeDirection::Identical
    }
}

impl InputBackend for TestPad {
    type Device = TestMouseDevice;
    type KeyboardKeyEvent = UnusedEvent;
    type PointerAxisEvent = FingerScroll;
    type PointerButtonEvent = UnusedEvent;
    type PointerMotionEvent = UnusedEvent;
    type PointerMotionAbsoluteEvent = UnusedEvent;
    type GestureSwipeBeginEvent = UnusedEvent;
    type GestureSwipeUpdateEvent = UnusedEvent;
    type GestureSwipeEndEvent = UnusedEvent;
    type GesturePinchBeginEvent = UnusedEvent;
    type GesturePinchUpdateEvent = UnusedEvent;
    type GesturePinchEndEvent = UnusedEvent;
    type GestureHoldBeginEvent = UnusedEvent;
    type GestureHoldEndEvent = UnusedEvent;
    type TouchDownEvent = UnusedEvent;
    type TouchUpEvent = UnusedEvent;
    type TouchMotionEvent = UnusedEvent;
    type TouchCancelEvent = UnusedEvent;
    type TouchFrameEvent = UnusedEvent;
    type TabletToolAxisEvent = UnusedEvent;
    type TabletToolProximityEvent = UnusedEvent;
    type TabletToolTipEvent = UnusedEvent;
    type TabletToolButtonEvent = UnusedEvent;
    type SwitchToggleEvent = UnusedEvent;
    type SpecialEvent = ();
}
