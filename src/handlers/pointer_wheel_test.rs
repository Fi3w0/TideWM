//! A pointer refresh must not repeat a position the client already has.
//!
//! Xwayland (behind xwayland-satellite) posts a `wl_pointer.frame` that
//! carries relative motion, and every wheel step, on its relative pointer
//! device, but a frame with only an absolute `wl_pointer.motion` on its
//! absolute device. Each switch between the two sends X clients an
//! `XI_DeviceChanged`, and Chromium-based clients (Steam, Electron apps)
//! drop the next smooth-scroll step after one. A synthetic motion before a
//! wheel step therefore loses that notch, so after real motion no wheel step,
//! click or retile may send one unless the surface or the position inside it
//! really changed.

use super::pointer_fixture::{
    absolute_motions, count, run_isolated, Fixture, TestButton, TestMotion, TestMouse, TestWheel,
    BTN_LEFT, RELATIVE_POINTER, WL_POINTER, WL_POINTER_AXIS,
};
use smithay::backend::input::{ButtonState, InputEvent};

fn wheel_after_real_motion_sends_no_synthetic_motion() {
    let (mut fixture, location) = Fixture::with_window();

    // Bring the pointer into the window with real mouse motion.
    let start = fixture.state.seat.get_pointer().unwrap().current_location();
    let target = (location.x as f64 + 300.0, location.y as f64 + 200.0);
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(target.0 - start.x, target.1 - start.y),
        });
    fixture.dispatch();

    // Real motion reaches the client once, with its relative motion.
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(5.0, 3.0),
        });
    let events = fixture.dispatch();
    assert_eq!(count(&events, RELATIVE_POINTER, 0), 1, "{events:?}");
    assert_eq!(absolute_motions(&events).len(), 1, "{events:?}");

    // Scroll a few notches, click, and let the layout settle again.
    let mut events = Vec::new();
    for notch in [1, 1, -1] {
        fixture
            .state
            .process_input_event(InputEvent::<TestMouse>::PointerAxis {
                event: TestWheel(notch),
            });
        events.extend(fixture.dispatch());
    }
    for state in [ButtonState::Pressed, ButtonState::Released] {
        fixture
            .state
            .process_input_event(InputEvent::<TestMouse>::PointerButton {
                event: TestButton(BTN_LEFT, state),
            });
        events.extend(fixture.dispatch());
    }
    fixture.state.retile();
    fixture.state.refresh_pointer_focus();
    events.extend(fixture.dispatch());

    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_AXIS),
        3,
        "the client did not receive its three wheel steps: {events:?}"
    );
    let repeated = absolute_motions(&events);
    assert!(
        repeated.is_empty(),
        "the pointer never moved, yet the client received wl_pointer.motion at {repeated:?}"
    );
}

#[test]
fn scroll_wheel_after_real_motion_sends_no_synthetic_motion() {
    if run_isolated(
        "TIDEWM_POINTER_WHEEL_SCROLL_CHILD",
        concat!(
            module_path!(),
            "::scroll_wheel_after_real_motion_sends_no_synthetic_motion"
        ),
        "engine = scroll\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nscroll {\n tile_proportion = 1.0\n}\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    wheel_after_real_motion_sends_no_synthetic_motion();
}

#[test]
fn classic_wheel_after_real_motion_sends_no_synthetic_motion() {
    if run_isolated(
        "TIDEWM_POINTER_WHEEL_CLASSIC_CHILD",
        concat!(
            module_path!(),
            "::classic_wheel_after_real_motion_sends_no_synthetic_motion"
        ),
        "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    wheel_after_real_motion_sends_no_synthetic_motion();
}

#[test]
fn ocean_wheel_after_real_motion_sends_no_synthetic_motion() {
    if run_isolated(
        "TIDEWM_POINTER_WHEEL_OCEAN_CHILD",
        concat!(
            module_path!(),
            "::ocean_wheel_after_real_motion_sends_no_synthetic_motion"
        ),
        "engine = ocean\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    wheel_after_real_motion_sends_no_synthetic_motion();
}
