//! A finger sliding on the touchscreen of the pointer fixture's input
//! backend, for tests that drag with touch.

use super::pointer_fixture::{TestMouse, TestMouseDevice};
use smithay::backend::input::{
    AbsolutePositionEvent, Event, InputTime, TouchEvent, TouchMotionEvent, TouchSlot,
};

/// Moves the finger in slot 0 to the point `(x, y)`, each a fraction of the
/// output.
pub(super) struct TestTouchMotion(pub f64, pub f64);

impl Event<TestMouse> for TestTouchMotion {
    fn time(&self) -> InputTime {
        InputTime::from_millis(6)
    }
    fn device(&self) -> TestMouseDevice {
        TestMouseDevice
    }
}

impl TouchEvent<TestMouse> for TestTouchMotion {
    fn slot(&self) -> TouchSlot {
        TouchSlot::from(Some(0))
    }
}

impl AbsolutePositionEvent<TestMouse> for TestTouchMotion {
    fn x(&self) -> f64 {
        self.0
    }
    fn y(&self) -> f64 {
        self.1
    }
    fn x_transformed(&self, width: i32) -> f64 {
        self.0 * f64::from(width)
    }
    fn y_transformed(&self, height: i32) -> f64 {
        self.1 * f64::from(height)
    }
}

impl TouchMotionEvent<TestMouse> for TestTouchMotion {}
