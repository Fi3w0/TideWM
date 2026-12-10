//! `pick-region` owns the pointer and keyboard until it answers: the drag's
//! press, motion and release never reach the client under the pointer, the
//! release answers with the rectangle on the output where the drag began,
//! and Escape, another button, a lock or a client that hung up end it.

use super::pointer_fixture::{
    count, run_isolated, Fixture, TestButton, TestKey, TestMotion, TestMouse, BTN_LEFT, BTN_RIGHT,
    WL_POINTER, WL_POINTER_BUTTON, WL_POINTER_MOTION,
};
use smithay::backend::input::{ButtonState, InputEvent, KeyState};
#[path = "pick_region_contact_test.rs"]
mod pick_region_contact_test;
#[path = "pick_region_guard_test.rs"]
mod pick_region_guard_test;

use std::{io::Read, os::unix::net::UnixStream, time::Duration};

pub(super) const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";
/// Evdev codes.
pub(super) const KEY_ESC: u32 = 1;
const KEY_ENTER: u32 = 28;

pub(super) fn begin(fixture: &mut Fixture) -> UnixStream {
    let (server, client) = UnixStream::pair().unwrap();
    fixture
        .state
        .begin_ipc_region_pick(server, crate::ipc::ConnectionLease::detached(), None);
    client
}

pub(super) fn reply(mut client: UnixStream) -> serde_json::Value {
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut text = String::new();
    client.read_to_string(&mut text).unwrap();
    serde_json::from_str(text.lines().next().unwrap()).unwrap()
}

pub(super) fn move_to(fixture: &mut Fixture, x: f64, y: f64) -> Vec<(u32, u16, Vec<u8>)> {
    let start = fixture.state.seat.get_pointer().unwrap().current_location();
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(x - start.x, y - start.y),
        });
    fixture.dispatch()
}

pub(super) fn button(
    fixture: &mut Fixture,
    button: u32,
    state: ButtonState,
) -> Vec<(u32, u16, Vec<u8>)> {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerButton {
            event: TestButton(button, state),
        });
    fixture.dispatch()
}

pub(super) fn key(fixture: &mut Fixture, code: u32) {
    for state in [KeyState::Pressed, KeyState::Released] {
        fixture
            .state
            .process_input_event(InputEvent::<TestMouse>::Keyboard {
                event: TestKey(code, state),
            });
        fixture.dispatch();
    }
}

fn the_drag_answers_and_never_reaches_the_client() {
    let (mut fixture, _) = Fixture::with_window();
    move_to(&mut fixture, 100.0, 80.0);

    let client = begin(&mut fixture);
    assert!(fixture.state.region_pick.is_some());
    let mut events = button(&mut fixture, BTN_LEFT, ButtonState::Pressed);
    events.extend(move_to(&mut fixture, 300.0, 200.0));
    // Dragging off the output keeps the corner on it.
    events.extend(move_to(&mut fixture, 5000.0, 5000.0));
    events.extend(move_to(&mut fixture, 420.0, 230.0));
    events.extend(button(&mut fixture, BTN_LEFT, ButtonState::Released));
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_BUTTON),
        0,
        "{events:?}"
    );
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_MOTION),
        0,
        "{events:?}"
    );
    assert!(fixture.state.region_pick.is_none());
    let picked = reply(client);
    assert_eq!(picked["ok"], true, "{picked}");
    assert_eq!(
        picked["data"],
        serde_json::json!({
            "output": "pointer-output",
            "x": 100, "y": 80, "width": 320, "height": 150,
            "layout_x": 100, "layout_y": 80,
        })
    );

    // A click without a drag starts over; Enter then accepts the drag.
    let client = begin(&mut fixture);
    button(&mut fixture, BTN_LEFT, ButtonState::Pressed);
    button(&mut fixture, BTN_LEFT, ButtonState::Released);
    assert!(fixture.state.region_pick.is_some());
    button(&mut fixture, BTN_LEFT, ButtonState::Pressed);
    move_to(&mut fixture, 300.0, 100.0);
    key(&mut fixture, KEY_ENTER);
    let picked = reply(client);
    assert_eq!(picked["data"]["width"], 120, "{picked}");
    assert_eq!(picked["data"]["height"], 130, "{picked}");
    // The left release after Enter goes nowhere.
    let events = button(&mut fixture, BTN_LEFT, ButtonState::Released);
    assert_eq!(count(&events, WL_POINTER, WL_POINTER_BUTTON), 0);

    // Escape and the right button cancel, and are consumed.
    let client = begin(&mut fixture);
    key(&mut fixture, KEY_ESC);
    assert_eq!(reply(client)["error"], "cancelled");
    let client = begin(&mut fixture);
    let mut events = button(&mut fixture, BTN_RIGHT, ButtonState::Pressed);
    events.extend(button(&mut fixture, BTN_RIGHT, ButtonState::Released));
    assert_eq!(count(&events, WL_POINTER, WL_POINTER_BUTTON), 0);
    assert_eq!(reply(client)["error"], "cancelled");

    // A newer pick replaces the waiting one, which is told so.
    let first = begin(&mut fixture);
    let second = begin(&mut fixture);
    assert_eq!(reply(first)["error"], "replaced by a newer pick request");
    // A client that hung up gives the pointer back at once.
    drop(second);
    move_to(&mut fixture, 200.0, 200.0);
    assert!(fixture.state.region_pick.is_none());
    let events = button(&mut fixture, BTN_LEFT, ButtonState::Pressed);
    assert_eq!(count(&events, WL_POINTER, WL_POINTER_BUTTON), 1);
    button(&mut fixture, BTN_LEFT, ButtonState::Released);

    // Refused while locked; a lock that starts mid-pick cancels it.
    fixture.state.session_lock = crate::state::SessionLock::Locked;
    let client = begin(&mut fixture);
    assert!(fixture.state.region_pick.is_none());
    assert_eq!(reply(client)["error"], "the session is locked");
    fixture.state.session_lock = crate::state::SessionLock::Unlocked;
    let client = begin(&mut fixture);
    fixture.state.cancel_region_pick("the session was locked");
    assert_eq!(reply(client)["error"], "the session was locked");

    // An output that goes away mid-drag cancels the pick.
    let client = begin(&mut fixture);
    button(&mut fixture, BTN_LEFT, ButtonState::Pressed);
    fixture.state.region_pick_output_removed("pointer-output");
    assert_eq!(reply(client)["error"], "the output changed during the pick");
    button(&mut fixture, BTN_LEFT, ButtonState::Released);
    println!("pick-region drag checked");
}

#[test]
fn pick_region_answers_with_the_dragged_rectangle() {
    if run_isolated(
        "TIDEWM_PICK_REGION_CHILD",
        concat!(
            module_path!(),
            "::pick_region_answers_with_the_dragged_rectangle"
        ),
        CONFIG,
    ) {
        return;
    }
    the_drag_answers_and_never_reaches_the_client();
}
