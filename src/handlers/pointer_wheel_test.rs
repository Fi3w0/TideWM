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
    absolute_motions, count, run_isolated, Fixture, TestButton, TestKey, TestMotion, TestMouse,
    TestWheel, BTN_LEFT, RELATIVE_POINTER, WL_POINTER, WL_POINTER_AXIS,
};
// Only the screencast-gated touch test below uses these.
#[cfg(feature = "screencast")]
use super::pointer_fixture::{TestTouchDown, NEXT_ID};
use smithay::backend::input::{ButtonState, InputEvent, KeyState};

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

#[test]
fn ocean_modifier_wheel_zoom_is_gated_by_session_lock() {
    if run_isolated(
        "TIDEWM_OCEAN_WHEEL_LOCK_CHILD",
        concat!(
            module_path!(),
            "::ocean_modifier_wheel_zoom_is_gated_by_session_lock"
        ),
        "engine = ocean\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nocean {\n zoom_enabled = true\n modifier_zoom = true\n}\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    let (mut fixture, location) = Fixture::with_window();
    let output_name = fixture.state.space.outputs().next().unwrap().name();
    let start = fixture.state.seat.get_pointer().unwrap().current_location();
    let target = (location.x as f64 + 300.0, location.y as f64 + 200.0);
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(target.0 - start.x, target.1 - start.y),
        });
    fixture.dispatch();

    // Hold Super (`KEY_LEFTMETA = 125`).
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::Keyboard {
            event: TestKey(125, KeyState::Pressed),
        });

    let zoom_before = fixture.state.spatial.ocean.camera(&output_name).zoom;
    fixture.state.session_lock = crate::state::SessionLock::Locked;
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerAxis {
            event: TestWheel(-1),
        });
    assert_eq!(
        fixture.state.spatial.ocean.camera(&output_name).zoom,
        zoom_before,
        "locked session must not zoom Ocean on Super+wheel"
    );

    // Unlocked control case zooms.
    fixture.state.session_lock = crate::state::SessionLock::Unlocked;
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerAxis {
            event: TestWheel(-1),
        });
    assert_ne!(
        fixture.state.spatial.ocean.camera(&output_name).zoom,
        zoom_before,
        "unlocked Super+wheel must zoom Ocean"
    );
}

#[cfg(feature = "screencast")]
#[test]
fn touch_down_is_blocked_while_screencast_picker_is_open() {
    if run_isolated(
        "TIDEWM_TOUCH_PICKER_MODAL_CHILD",
        concat!(
            module_path!(),
            "::touch_down_is_blocked_while_screencast_picker_is_open"
        ),
        "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    // Bind wl_touch on wl_seat (object 7, opcode 2 = get_touch).
    let wl_touch = NEXT_ID;
    fixture.request(7, 2, &[wl_touch], &[]);
    fixture.dispatch();

    // Clear focus so a leaked TouchDown would visibly focus the window.
    fixture
        .state
        .focus_window_from_pointer(None, smithay::utils::SERIAL_COUNTER.next_serial());
    fixture.dispatch();
    assert_eq!(fixture.state.focused_window_surface(), None);

    // Open the modal screencast source picker (monitor + window gives two
    // choices, so it does not answer on its own).
    let (tx, _rx) = std::sync::mpsc::sync_channel(1);
    fixture
        .state
        .open_screencast_picker(3, Default::default(), Vec::new(), tx);
    assert!(fixture.state.screencast_picker.is_some());

    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::TouchDown {
            event: TestTouchDown(0.5, 0.5),
        });
    let events = fixture.dispatch();
    assert_eq!(
        fixture.state.focused_window_surface(),
        None,
        "touch down must not focus a window behind the screencast picker"
    );
    assert_eq!(
        count(&events, wl_touch, 0),
        0,
        "wl_touch.down must not reach a client behind the screencast picker"
    );
}
