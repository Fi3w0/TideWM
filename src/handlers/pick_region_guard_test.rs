//! Things that must end or free a region pick: an output that changes
//! under the drag, and a pointer grab that is already running when it
//! starts.

use super::{begin, button, move_to, reply, CONFIG};
use crate::handlers::pointer_fixture::{run_isolated, Fixture, BTN_LEFT};
use smithay::{
    backend::input::{ButtonState, InputTime},
    output::Scale,
    utils::{Transform, SERIAL_COUNTER},
};

fn a_changed_output_cancels_the_drag() {
    let (mut fixture, _) = Fixture::with_window();
    let output = fixture.state.space.outputs().next().cloned().unwrap();

    // A scale that changes mid-drag means the rectangle's pixels changed.
    move_to(&mut fixture, 100.0, 80.0);
    let client = begin(&mut fixture);
    button(&mut fixture, BTN_LEFT, ButtonState::Pressed);
    move_to(&mut fixture, 300.0, 200.0);
    output.change_current_state(None, None, Some(Scale::Fractional(2.0)), None);
    button(&mut fixture, BTN_LEFT, ButtonState::Released);
    assert!(fixture.state.region_pick.is_none());
    assert_eq!(reply(client)["error"], "the output changed during the pick");
    output.change_current_state(None, None, Some(Scale::Integer(1)), None);

    // So does a transform.
    move_to(&mut fixture, 100.0, 80.0);
    let client = begin(&mut fixture);
    button(&mut fixture, BTN_LEFT, ButtonState::Pressed);
    move_to(&mut fixture, 300.0, 200.0);
    output.change_current_state(None, Some(Transform::Flipped180), None, None);
    button(&mut fixture, BTN_LEFT, ButtonState::Released);
    assert_eq!(reply(client)["error"], "the output changed during the pick");
    output.change_current_state(None, Some(Transform::Normal), None, None);

    // An output that stayed as it was answers.
    move_to(&mut fixture, 100.0, 80.0);
    let client = begin(&mut fixture);
    button(&mut fixture, BTN_LEFT, ButtonState::Pressed);
    move_to(&mut fixture, 300.0, 200.0);
    button(&mut fixture, BTN_LEFT, ButtonState::Released);
    assert_eq!(reply(client)["ok"], true);
    println!("changed output checked");
}

#[test]
fn an_output_that_changes_scale_or_transform_cancels_the_drag() {
    if run_isolated(
        "TIDEWM_PICK_REGION_LOOK_CHILD",
        concat!(
            module_path!(),
            "::an_output_that_changes_scale_or_transform_cancels_the_drag"
        ),
        CONFIG,
    ) {
        return;
    }
    a_changed_output_cancels_the_drag();
}

fn a_running_grab_ends_when_the_pick_starts() {
    let (mut fixture, _) = Fixture::with_window();
    move_to(&mut fixture, 100.0, 80.0);
    // A press on a window starts the implicit click grab.
    let pointer = fixture.state.seat.get_pointer().unwrap();
    pointer.button(
        &mut fixture.state,
        &smithay::input::pointer::ButtonEvent {
            serial: SERIAL_COUNTER.next_serial(),
            time: InputTime::now(),
            button: BTN_LEFT,
            state: ButtonState::Pressed,
        },
    );
    assert!(pointer.is_grabbed());
    let client = begin(&mut fixture);
    assert!(!pointer.is_grabbed(), "the pick takes the pointer whole");
    // The press belongs to the grab that ended; its release goes nowhere
    // and the drag that follows starts clean.
    button(&mut fixture, BTN_LEFT, ButtonState::Released);
    assert!(fixture.state.region_pick.is_some());
    button(&mut fixture, BTN_LEFT, ButtonState::Pressed);
    move_to(&mut fixture, 220.0, 180.0);
    button(&mut fixture, BTN_LEFT, ButtonState::Released);
    assert_eq!(reply(client)["data"]["width"], 120);
    println!("grab checked");
}

#[test]
fn a_pointer_grab_ends_when_a_pick_starts() {
    if run_isolated(
        "TIDEWM_PICK_REGION_GRAB_CHILD",
        concat!(module_path!(), "::a_pointer_grab_ends_when_a_pick_starts"),
        CONFIG,
    ) {
        return;
    }
    a_running_grab_ends_when_the_pick_starts();
}
