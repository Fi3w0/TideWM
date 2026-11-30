//! `pick-color` owns the next click: the press and its release never reach
//! the client under the pointer, and the left button queues a one-pixel
//! capture of the output at its real scale, whose readback answers the
//! waiting IPC request. Pixel readback needs a GPU, so the tests hand the
//! queued sample its pixel the way the backend's readback would.

use super::pointer_fixture::{
    count, run_isolated, Fixture, TestButton, TestMotion, TestMouse, BTN_LEFT, BTN_RIGHT,
    WL_POINTER, WL_POINTER_BUTTON,
};
use crate::{capture::CaptureCompletion, ipc::PickKind};
use smithay::{
    backend::input::{ButtonState, InputEvent},
    output::Scale,
    utils::Rectangle,
};
use std::{io::Read, os::unix::net::UnixStream, time::Duration};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";

fn begin(fixture: &mut Fixture) -> UnixStream {
    let (server, client) = UnixStream::pair().unwrap();
    fixture.state.begin_pick(
        PickKind::Color,
        server,
        crate::ipc::ConnectionLease::for_test(),
        None,
    );
    client
}

fn reply(mut client: UnixStream) -> serde_json::Value {
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut text = String::new();
    client.read_to_string(&mut text).unwrap();
    serde_json::from_str(text.lines().next().unwrap()).unwrap()
}

/// Presses and releases `button`, returning every event the client got.
fn click(fixture: &mut Fixture, button: u32) -> Vec<(u32, u16, Vec<u8>)> {
    let mut events = Vec::new();
    for state in [ButtonState::Pressed, ButtonState::Released] {
        fixture
            .state
            .process_input_event(InputEvent::<TestMouse>::PointerButton {
                event: TestButton(button, state),
            });
        events.extend(fixture.dispatch());
    }
    events
}

/// The fixture's output at a fractional 1.25, with the pointer moved to
/// logical (300, 200) inside the window.
fn fixture_at_fractional_scale() -> Fixture {
    let (mut fixture, _) = Fixture::with_window();
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    output.change_current_state(None, None, Some(Scale::Fractional(1.25)), None);
    let start = fixture.state.seat.get_pointer().unwrap().current_location();
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(300.0 - start.x, 200.0 - start.y),
        });
    fixture.dispatch();
    fixture
}

fn next_click_samples_the_pixel_and_never_reaches_the_client() {
    let mut fixture = fixture_at_fractional_scale();
    let output = fixture.state.space.outputs().next().cloned().unwrap();

    // A click without a pick reaches the window, so the check below is real.
    assert_eq!(
        count(
            &click(&mut fixture, BTN_LEFT),
            WL_POINTER,
            WL_POINTER_BUTTON
        ),
        2
    );

    let client = begin(&mut fixture);
    assert!(fixture.state.pick_waiting());
    let events = click(&mut fixture, BTN_LEFT);
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_BUTTON),
        0,
        "the pick click reached the client: {events:?}"
    );
    assert!(fixture.state.ipc.pick.is_none());

    // One output capture of a single pixel, at 1.25 x (300, 200), without
    // the cursor.
    assert_eq!(fixture.state.pending_captures.len(), 1);
    let capture = fixture.state.pending_captures.pop().unwrap();
    assert_eq!(capture.output, output);
    assert!(capture.window.is_none());
    assert!(!capture.draw_cursor);
    assert!(capture.client_id.is_none());
    assert_eq!(
        capture.region,
        Some(Rectangle::new((375, 250).into(), (1, 1).into()))
    );
    let CaptureCompletion::ColorPick(sample) = capture.completion else {
        panic!("pick-color queued a different capture");
    };

    // The backend's readback hands the sample its pixel.
    sample.complete([30, 32, 48, 255]);
    let picked = reply(client);
    assert_eq!(picked["ok"], true, "{picked}");
    let data = &picked["data"];
    assert_eq!(data["output"], "pointer-output");
    assert_eq!(data["x"], 300.0);
    assert_eq!(data["y"], 200.0);
    assert_eq!(data["physical_x"], 375);
    assert_eq!(data["physical_y"], 250);
    assert_eq!(
        [&data["r"], &data["g"], &data["b"], &data["a"]],
        [30, 32, 48, 255]
    );
    assert_eq!(data["hex"], "#1e2030");

    // Another button cancels with null and is consumed too.
    let client = begin(&mut fixture);
    let events = click(&mut fixture, BTN_RIGHT);
    assert_eq!(count(&events, WL_POINTER, WL_POINTER_BUTTON), 0);
    let cancelled = reply(client);
    assert_eq!(cancelled["ok"], true);
    assert!(cancelled["data"].is_null());
    assert!(fixture.state.pending_captures.is_empty());

    // A capture whose output goes away before it renders answers null.
    let client = begin(&mut fixture);
    click(&mut fixture, BTN_LEFT);
    assert_eq!(fixture.state.pending_captures.len(), 1);
    fixture.state.space.unmap_output(&output);
    fixture.state.cleanup_capture();
    assert!(fixture.state.pending_captures.is_empty());
    let orphaned = reply(client);
    assert_eq!(orphaned["ok"], true);
    assert!(orphaned["data"].is_null());

    // A newer pick-window replaces a waiting pick-color with an error.
    fixture.state.space.map_output(&output, (0, 0));
    let first = begin(&mut fixture);
    let (server, _second) = UnixStream::pair().unwrap();
    fixture.state.begin_pick(
        PickKind::Window,
        server,
        crate::ipc::ConnectionLease::for_test(),
        None,
    );
    assert_eq!(reply(first)["ok"], false);
    fixture.state.finish_pick(Err("done"));
    println!("pick-color click checked");
}

fn blocked_window_samples_black_without_a_capture() {
    let mut fixture = fixture_at_fractional_scale();
    let client = begin(&mut fixture);
    let events = click(&mut fixture, BTN_LEFT);
    assert_eq!(count(&events, WL_POINTER, WL_POINTER_BUTTON), 0);
    assert!(fixture.state.pending_captures.is_empty());
    let picked = reply(client);
    assert_eq!(picked["ok"], true, "{picked}");
    assert_eq!(picked["data"]["hex"], "#000000");
    assert_eq!(picked["data"]["a"], 255);
    assert_eq!(picked["data"]["physical_x"], 375);
    println!("pick-color block_capture checked");
}

#[test]
fn pick_color_samples_the_next_click_and_consumes_it() {
    if run_isolated(
        "TIDEWM_PICK_COLOR_CLICK_CHILD",
        concat!(
            module_path!(),
            "::pick_color_samples_the_next_click_and_consumes_it"
        ),
        CONFIG,
    ) {
        return;
    }
    next_click_samples_the_pixel_and_never_reaches_the_client();
}

#[test]
fn pick_color_over_a_block_capture_window_is_black() {
    if run_isolated(
        "TIDEWM_PICK_COLOR_BLOCKED_CHILD",
        concat!(
            module_path!(),
            "::pick_color_over_a_block_capture_window_is_black"
        ),
        &format!("{CONFIG}rule {{\n xwayland = false\n block_capture = true\n}}\n"),
    ) {
        return;
    }
    blocked_window_samples_black_without_a_capture();
}
