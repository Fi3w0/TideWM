//! A locked pointer (wp_pointer_constraints) promises the client that the
//! compositor sends only relative motion until the lock ends. Games such as
//! Minecraft and CS2 turn any absolute `wl_pointer.motion` they receive while
//! locked into a camera jump, so no compositor path may emit one: not real
//! motion and not a synthetic focus refresh ahead of a button press.

use super::pointer_fixture::{
    absolute_motions, count, run_isolated, Fixture, TestButton, TestMotion, TestMouse, BTN_LEFT,
    BTN_RIGHT, POINTER_CONSTRAINTS, RELATIVE_POINTER, SURFACE, WL_POINTER, WL_POINTER_BUTTON,
};
use smithay::{
    backend::input::{ButtonState, InputEvent, InputTime},
    input::pointer::MotionEvent,
    utils::SERIAL_COUNTER,
};

/// The locked pointer object this test creates.
const LOCKED_POINTER: u32 = super::pointer_fixture::NEXT_ID;

/// Map one fullscreen-sized window, park the pointer off-center inside it,
/// lock the pointer like an FPS does, then move the mouse and click.
fn locked_pointer_receives_no_absolute_motion() {
    let (mut fixture, location) = Fixture::with_window();
    let surface = SURFACE;

    // Park the pointer low in the window, as if the player clicked into the
    // game there before it grabbed the mouse.
    let parked = (location.x as f64 + 300.0, location.y as f64 + 500.0).into();
    let under = fixture.state.surface_under(parked);
    assert!(under.is_some(), "no surface under the parked pointer");
    let pointer = fixture.state.seat.get_pointer().unwrap();
    pointer.motion(
        &mut fixture.state,
        under,
        &MotionEvent {
            location: parked,
            serial: SERIAL_COUNTER.next_serial(),
            time: InputTime::from_millis(1),
        },
    );
    pointer.frame(&mut fixture.state);
    fixture.dispatch();

    // zwp_pointer_constraints_v1.lock_pointer(id, surface, pointer, region=null,
    // lifetime=persistent).
    fixture.request(
        POINTER_CONSTRAINTS,
        1,
        &[LOCKED_POINTER, surface, WL_POINTER, 0, 2],
        &[],
    );
    let events = fixture.dispatch();
    assert!(
        events
            .iter()
            .any(|(object, opcode, _)| (*object, *opcode) == (LOCKED_POINTER, 0)),
        "the pointer lock never became active: {events:?}"
    );

    // Play: look around, then fire and aim, then look around again.
    let mut events = Vec::new();
    for (dx, dy) in [(12.0, -3.0), (-4.0, 6.0)] {
        fixture
            .state
            .process_input_event(InputEvent::<TestMouse>::PointerMotion {
                event: TestMotion(dx, dy),
            });
        events.extend(fixture.dispatch());
    }
    for button in [BTN_LEFT, BTN_RIGHT] {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            fixture
                .state
                .process_input_event(InputEvent::<TestMouse>::PointerButton {
                    event: TestButton(button, state),
                });
            events.extend(fixture.dispatch());
        }
        fixture
            .state
            .process_input_event(InputEvent::<TestMouse>::PointerMotion {
                event: TestMotion(7.0, 2.0),
            });
        events.extend(fixture.dispatch());
    }
    // A retile with no click (any window mapping or closing mid-game, such as
    // a toast) refreshes pointer routing too.
    fixture.state.retile();
    events.extend(fixture.dispatch());

    assert!(
        events
            .iter()
            .any(|(object, opcode, _)| (*object, *opcode) == (RELATIVE_POINTER, 0)),
        "the locked client received no relative motion"
    );
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_BUTTON),
        4,
        "the locked client did not receive its four button events"
    );
    let absolute = absolute_motions(&events);
    assert!(
        absolute.is_empty(),
        "a locked client received absolute wl_pointer.motion at {absolute:?}"
    );
}

#[test]
fn scroll_locked_pointer_receives_no_absolute_motion() {
    if run_isolated(
        "TIDEWM_POINTER_LOCK_SCROLL_CHILD",
        concat!(
            module_path!(),
            "::scroll_locked_pointer_receives_no_absolute_motion"
        ),
        "engine = scroll\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nscroll {\n tile_proportion = 1.0\n}\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    locked_pointer_receives_no_absolute_motion();
}

#[test]
fn classic_locked_pointer_receives_no_absolute_motion() {
    if run_isolated(
        "TIDEWM_POINTER_LOCK_CLASSIC_CHILD",
        concat!(
            module_path!(),
            "::classic_locked_pointer_receives_no_absolute_motion"
        ),
        "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    locked_pointer_receives_no_absolute_motion();
}
