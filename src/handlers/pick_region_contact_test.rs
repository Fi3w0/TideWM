//! The region drag with a finger or a pen, and the `pick-region` action's
//! events: the same rules as the pointer's drag (down starts, motion
//! stretches, up accepts, a tap is not a region) and the same silence
//! towards clients.

use super::{begin, button, key, move_to, reply, CONFIG, KEY_ESC};
use crate::handlers::pointer_fixture::{
    count, run_isolated, Fixture, TestMouse, TestTouchDown, TestTouchUp, BTN_LEFT, WL_POINTER,
    WL_POINTER_BUTTON, WL_POINTER_MOTION,
};
use crate::handlers::touch_motion_fixture::TestTouchMotion;
use smithay::backend::input::{ButtonState, InputEvent, TouchSlot};

fn touch_down(fixture: &mut Fixture, x: f64, y: f64) {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::TouchDown {
            event: TestTouchDown(x, y),
        });
    fixture.dispatch();
}

fn touch_to(fixture: &mut Fixture, x: f64, y: f64) {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::TouchMotion {
            event: TestTouchMotion(x, y),
        });
    fixture.dispatch();
}

fn touch_up(fixture: &mut Fixture) {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::TouchUp { event: TestTouchUp });
    fixture.dispatch();
}

fn a_finger_drags_the_rectangle() {
    let (mut fixture, _) = Fixture::with_window();
    // The output is 1000 by 600, so the fractions are 0.001 and 1/600.
    let client = begin(&mut fixture);
    touch_down(&mut fixture, 0.1, 0.1);
    touch_to(&mut fixture, 0.3, 0.3);
    // Dragging off the output keeps the corner on it.
    touch_to(&mut fixture, 5.0, 5.0);
    touch_to(&mut fixture, 0.4, 0.5);
    touch_up(&mut fixture);
    assert!(fixture.state.region_pick.is_none());
    assert_eq!(
        reply(client)["data"],
        serde_json::json!({
            "output": "pointer-output",
            "x": 100, "y": 60, "width": 300, "height": 240,
            "layout_x": 100, "layout_y": 60,
        })
    );

    // A tap is not a region: the overlay stays and the next touch starts over.
    let client = begin(&mut fixture);
    touch_down(&mut fixture, 0.2, 0.2);
    touch_up(&mut fixture);
    assert!(fixture.state.region_pick.is_some());
    touch_down(&mut fixture, 0.2, 0.2);
    touch_to(&mut fixture, 0.25, 0.4);
    touch_up(&mut fixture);
    let picked = reply(client);
    assert_eq!(picked["data"]["width"], 50, "{picked}");
    assert_eq!(picked["data"]["height"], 120, "{picked}");

    // A second finger neither moves nor ends the drag, and the mouse
    // cannot stretch a finger's rectangle.
    let client = begin(&mut fixture);
    touch_down(&mut fixture, 0.1, 0.1);
    let other = TouchSlot::from(Some(1));
    fixture
        .state
        .region_pick_touch_down(other, (800.0, 500.0).into());
    fixture
        .state
        .region_pick_touch_motion(other, (900.0, 550.0).into());
    fixture.state.region_pick_touch_up(other);
    assert!(fixture.state.region_pick.is_some());
    move_to(&mut fixture, 700.0, 400.0);
    let released = button(&mut fixture, BTN_LEFT, ButtonState::Released);
    assert_eq!(count(&released, WL_POINTER, WL_POINTER_BUTTON), 0);
    assert!(fixture.state.region_pick.is_some());
    touch_to(&mut fixture, 0.3, 0.3);
    touch_up(&mut fixture);
    let picked = reply(client);
    assert_eq!(picked["data"]["width"], 200, "{picked}");
    assert_eq!(picked["data"]["height"], 120, "{picked}");
    println!("pick-region touch checked");
}

#[test]
fn a_finger_drags_a_region_like_the_pointer() {
    if run_isolated(
        "TIDEWM_PICK_REGION_TOUCH_CHILD",
        concat!(module_path!(), "::a_finger_drags_a_region_like_the_pointer"),
        CONFIG,
    ) {
        return;
    }
    a_finger_drags_the_rectangle();
}

fn a_pen_drags_the_rectangle() {
    let (mut fixture, _) = Fixture::with_window();
    move_to(&mut fixture, 100.0, 80.0);
    let client = begin(&mut fixture);
    // A tap with the tip is not a region.
    fixture.state.region_pick_pen_tip(true);
    fixture.state.region_pick_pen_tip(false);
    assert!(fixture.state.region_pick.is_some());
    fixture.state.region_pick_pen_tip(true);
    let mut events = move_to(&mut fixture, 260.0, 200.0);
    // The tip lifts: that is the end, and the pen's motion stayed private.
    fixture.state.region_pick_pen_tip(false);
    events.extend(fixture.dispatch());
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_MOTION),
        0,
        "{events:?}"
    );
    let picked = reply(client);
    assert_eq!(picked["data"]["x"], 100, "{picked}");
    assert_eq!(picked["data"]["width"], 160, "{picked}");
    assert_eq!(picked["data"]["height"], 120, "{picked}");
    // The left button's release after nothing started goes to the client.
    assert!(fixture.state.input.suppressed_pointer_buttons.is_empty());
    println!("pick-region pen checked");
}

#[test]
fn a_pen_tip_drags_a_region_like_the_pointer() {
    if run_isolated(
        "TIDEWM_PICK_REGION_PEN_CHILD",
        concat!(
            module_path!(),
            "::a_pen_tip_drags_a_region_like_the_pointer"
        ),
        CONFIG,
    ) {
        return;
    }
    a_pen_drags_the_rectangle();
}

/// Reads what the subscriber was sent, as JSON lines.
fn heard(subscriber: &mut std::os::unix::net::UnixStream) -> Vec<serde_json::Value> {
    use std::io::Read;
    let mut bytes = Vec::new();
    match subscriber.read_to_end(&mut bytes) {
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
        other => panic!("unexpected subscriber read: {other:?}"),
    }
    String::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|line| line.get("event").is_some())
        .collect()
}

fn the_action_answers_with_events() {
    use std::io::Write;
    let (mut fixture, _) = Fixture::with_window();
    let _ipc = crate::ipc::init(&mut fixture.event_loop).unwrap();
    let mut subscriber =
        std::os::unix::net::UnixStream::connect(crate::session_env::get("TIDEWM_SOCKET").unwrap())
            .unwrap();
    subscriber
        .write_all(b"{\"request\":\"subscribe\",\"events\":[\"region-pick\"]}\n")
        .unwrap();
    subscriber.set_nonblocking(true).unwrap();
    for _ in 0..8 {
        fixture.dispatch();
        if !fixture.state.ipc.subscribers.is_empty() {
            break;
        }
    }
    heard(&mut subscriber);
    let run = |fixture: &mut Fixture| {
        crate::ipc::test_response(
            &mut fixture.state,
            r#"{"request":"action","action":"pick-region"}"#,
        )
    };

    // The action starts the drag and returns at once; the drag ends with
    // an event carrying the reply's fields.
    move_to(&mut fixture, 100.0, 80.0);
    assert_eq!(run(&mut fixture)["ok"], true);
    assert!(fixture.state.region_pick.is_some());
    assert!(heard(&mut subscriber).is_empty());
    let mut events = button(&mut fixture, BTN_LEFT, ButtonState::Pressed);
    events.extend(move_to(&mut fixture, 420.0, 230.0));
    events.extend(button(&mut fixture, BTN_LEFT, ButtonState::Released));
    assert_eq!(count(&events, WL_POINTER, WL_POINTER_BUTTON), 0);
    let heard_now = heard(&mut subscriber);
    assert_eq!(heard_now.len(), 1, "{heard_now:?}");
    assert_eq!(heard_now[0]["event"], "region-picked");
    assert_eq!(
        heard_now[0]["data"],
        serde_json::json!({
            "output": "pointer-output",
            "x": 100, "y": 80, "width": 320, "height": 150,
            "layout_x": 100, "layout_y": 80,
        })
    );

    // Escape ends it with the cancelled event.
    assert_eq!(run(&mut fixture)["ok"], true);
    key(&mut fixture, KEY_ESC);
    let heard_now = heard(&mut subscriber);
    assert_eq!(heard_now.len(), 1, "{heard_now:?}");
    assert_eq!(heard_now[0]["event"], "region-pick-cancelled");
    assert_eq!(
        heard_now[0]["data"],
        serde_json::json!({"reason":"cancelled"})
    );

    // A newer pick replaces a waiting one, which is told so.
    assert_eq!(run(&mut fixture)["ok"], true);
    assert_eq!(run(&mut fixture)["ok"], true);
    let heard_now = heard(&mut subscriber);
    assert_eq!(heard_now.len(), 1, "{heard_now:?}");
    assert_eq!(
        heard_now[0]["data"]["reason"],
        "replaced by a newer pick request"
    );
    key(&mut fixture, KEY_ESC);
    heard(&mut subscriber);

    // Refused while locked.
    fixture.state.session_lock = crate::state::SessionLock::Locked;
    let refused = run(&mut fixture);
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(fixture.state.region_pick.is_none());
    println!("pick-region action checked");
}

#[test]
fn the_pick_region_action_reports_with_events() {
    if run_isolated(
        "TIDEWM_PICK_REGION_ACTION_CHILD",
        concat!(
            module_path!(),
            "::the_pick_region_action_reports_with_events"
        ),
        CONFIG,
    ) {
        return;
    }
    the_action_answers_with_events();
}
