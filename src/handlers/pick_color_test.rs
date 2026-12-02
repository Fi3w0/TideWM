//! `pick-color` owns the next click: the press and its release never reach
//! the client under the pointer, and the left button queues a one-pixel
//! capture of the output at its real scale, whose readback answers the
//! waiting IPC request. Pixel readback needs a GPU, so the tests hand the
//! queued sample its pixel the way the backend's readback would.

use super::pointer_fixture::{
    count, run_isolated, string, Fixture, TestButton, TestMotion, TestMouse, BTN_LEFT, BTN_RIGHT,
    NEXT_ID, WL_POINTER, WL_POINTER_BUTTON,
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
    // The backends refresh Space every frame; the scene the pick reads
    // lists only windows Space knows to be on the output.
    fixture.state.space.refresh();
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

/// Client object ids for the layer surfaces below, after the fixture's own.
const LAYER_REGISTRY: u32 = NEXT_ID;
const LAYER_SHELL: u32 = NEXT_ID + 1;

/// Binds `zwlr_layer_shell_v1` on the fixture's client.
fn bind_layer_shell(fixture: &mut Fixture) {
    fixture.request(1, 1, &[LAYER_REGISTRY], &[]);
    let name = fixture
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            if object != LAYER_REGISTRY || opcode != 0 {
                return None;
            }
            let length = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
            (body[8..8 + length - 1] == *b"zwlr_layer_shell_v1")
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("zwlr_layer_shell_v1 is advertised");
    let mut tail = string("zwlr_layer_shell_v1");
    tail.extend_from_slice(&1u32.to_ne_bytes());
    tail.extend_from_slice(&LAYER_SHELL.to_ne_bytes());
    fixture.request(LAYER_REGISTRY, 0, &[name], &tail);
    fixture.dispatch();
}

/// A layer surface on `layer` (2 top, 3 overlay) covering the output's top
/// 300 logical rows, filled with one pixel of alpha `alpha`. `first` is the
/// first of the four free client ids it uses. Returns its `wl_surface` id.
fn map_layer(fixture: &mut Fixture, first: u32, layer: u32, namespace: &str, alpha: u32) -> u32 {
    let surface = configure_layer(fixture, first, layer, namespace);
    fill_layer(fixture, surface, first + 3, alpha);
    surface
}

/// [`map_layer`] up to the acknowledged configure, before any buffer: the
/// layer is placed but draws nothing yet.
fn configure_layer(fixture: &mut Fixture, first: u32, layer: u32, namespace: &str) -> u32 {
    let (surface, layer_surface, viewport) = (first, first + 1, first + 2);
    fixture.request(3, 0, &[surface], &[]); // wl_compositor.create_surface
    fixture.request(
        LAYER_SHELL,
        0,
        &[layer_surface, surface, 0, layer],
        &string(namespace),
    );
    fixture.request(layer_surface, 1, &[1 | 4], &[]); // anchor top, left
    fixture.request(layer_surface, 0, &[800, 300], &[]); // set_size
    fixture.request(surface, 6, &[], &[]);
    let serial = fixture
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            (object == layer_surface && opcode == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("the layer surface is configured");
    fixture.request(layer_surface, 6, &[serial], &[]); // ack_configure
    fixture.request(6, 1, &[viewport, surface], &[]); // wp_viewporter.get_viewport
    fixture.request(viewport, 2, &[800, 300], &[]); // set_destination
    fixture.dispatch();
    surface
}

/// Attaches a new one-pixel green buffer `buffer` of alpha `alpha` to
/// `surface` and commits it.
fn fill_layer(fixture: &mut Fixture, surface: u32, buffer: u32, alpha: u32) {
    // wp_single_pixel_buffer_manager_v1.create_u32_rgba_buffer
    fixture.request(5, 1, &[buffer, 0, u32::MAX, 0, alpha], &[]);
    fixture.request(surface, 1, &[buffer, 0, 0], &[]); // attach
    fixture.request(surface, 6, &[], &[]); // commit
    fixture.dispatch();
}

/// Expects the next left click to queue a real one-pixel capture, and
/// answers it so the waiting client is released.
fn click_samples_the_frame(fixture: &mut Fixture, why: &str) {
    let client = begin(fixture);
    click(fixture, BTN_LEFT);
    assert_eq!(fixture.state.pending_captures.len(), 1, "{why}");
    let capture = fixture.state.pending_captures.pop().unwrap();
    let CaptureCompletion::ColorPick(sample) = capture.completion else {
        panic!("pick-color queued a different capture");
    };
    sample.complete([1, 2, 3, 255]);
    assert_eq!(reply(client)["data"]["hex"], "#010203", "{why}");
}

/// Expects the next left click to answer black without any capture.
fn click_is_black(fixture: &mut Fixture, why: &str) {
    let client = begin(fixture);
    click(fixture, BTN_LEFT);
    assert!(fixture.state.pending_captures.is_empty(), "{why}");
    assert_eq!(reply(client)["data"]["hex"], "#000000", "{why}");
}

/// A panel on top of a `block_capture` window decides the pixel when it is
/// opaque there. A translucent one would show the window through, so the
/// sample stays black.
fn panels_over_a_blocked_window_follow_what_is_on_top() {
    let mut fixture = fixture_at_fractional_scale();
    bind_layer_shell(&mut fixture);
    click_is_black(&mut fixture, "the bare blocked window");

    let first = NEXT_ID + 2;
    let panel = map_layer(&mut fixture, first, 2, "panel", u32::MAX);
    click_samples_the_frame(&mut fixture, "an opaque panel covers the window");

    // The same panel, now half transparent.
    fill_layer(&mut fixture, panel, first + 4, u32::MAX / 2);
    click_is_black(&mut fixture, "a translucent panel shows the window");
    println!("pick-color panel over block_capture checked");
}

/// A `block_capture` layer reads black only while it is drawn: not while
/// it waits for its first buffer, and not after its client unmaps it with
/// a null buffer. Smithay already gives a layer without a buffer an empty
/// geometry; this pins that the capture black-out follows what is drawn.
fn an_unmapped_blocked_layer_no_longer_reads_black() {
    let mut fixture = fixture_at_fractional_scale();
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    bind_layer_shell(&mut fixture);
    let first = NEXT_ID + 2;
    let surface = configure_layer(&mut fixture, first, 3, "secret");
    assert_eq!(fixture.state.unmapped_layer_surfaces.len(), 1);
    assert!(fixture
        .state
        .blocked_layer_geometries(&output, false)
        .is_empty());
    click_samples_the_frame(&mut fixture, "the layer has no buffer yet");

    fill_layer(&mut fixture, surface, first + 3, u32::MAX);
    assert!(fixture.state.unmapped_layer_surfaces.is_empty());
    click_is_black(&mut fixture, "the mapped blocked layer");
    assert_eq!(
        fixture.state.blocked_layer_geometries(&output, false).len(),
        1
    );

    fixture.request(surface, 1, &[0, 0, 0], &[]); // attach null
    fixture.request(surface, 6, &[], &[]);
    fixture.dispatch();
    assert_eq!(fixture.state.unmapped_layer_surfaces.len(), 1);
    assert!(fixture
        .state
        .blocked_layer_geometries(&output, false)
        .is_empty());
    click_samples_the_frame(&mut fixture, "the unmapped layer draws nothing");
    println!("pick-color unmapped layer checked");
}

#[test]
fn pick_color_over_a_blocked_window_follows_the_panel_on_top() {
    if run_isolated(
        "TIDEWM_PICK_COLOR_PANEL_CHILD",
        concat!(
            module_path!(),
            "::pick_color_over_a_blocked_window_follows_the_panel_on_top"
        ),
        &format!("{CONFIG}rule {{\n xwayland = false\n block_capture = true\n}}\n"),
    ) {
        return;
    }
    panels_over_a_blocked_window_follow_what_is_on_top();
}

#[test]
fn pick_color_ignores_an_unmapped_block_capture_layer() {
    if run_isolated(
        "TIDEWM_PICK_COLOR_UNMAPPED_LAYER_CHILD",
        concat!(
            module_path!(),
            "::pick_color_ignores_an_unmapped_block_capture_layer"
        ),
        &format!("{CONFIG}layer_rule {{\n namespace = secret\n block_capture = true\n}}\n"),
    ) {
        return;
    }
    an_unmapped_blocked_layer_no_longer_reads_black();
}

/// An opaque menu that a translucent panel opens over a `block_capture`
/// window decides the pixel, like an opaque panel does: the stack checks
/// every surface the panel draws at the point, not only its root.
fn panel_menu_over_a_blocked_window_decides_the_pixel() {
    let mut fixture = fixture_at_fractional_scale();
    bind_layer_shell(&mut fixture);
    let first = NEXT_ID + 2;
    let layer_surface = first + 1;
    map_layer(&mut fixture, first, 2, "panel", u32::MAX / 2);
    click_is_black(&mut fixture, "a translucent panel shows the window");

    // An opaque 400x300 popup at the panel's top-left corner, under the
    // pointer at (300, 200).
    let (positioner, popup, popup_xdg, popup_role, viewport, buffer) = (
        first + 4,
        first + 5,
        first + 6,
        first + 7,
        first + 8,
        first + 9,
    );
    fixture.request(4, 1, &[positioner], &[]); // xdg_wm_base.create_positioner
    fixture.request(positioner, 1, &[400, 300], &[]); // set_size
    fixture.request(positioner, 2, &[0, 0, 1, 1], &[]); // set_anchor_rect
    fixture.request(positioner, 3, &[5], &[]); // anchor top_left
    fixture.request(positioner, 4, &[8], &[]); // gravity bottom_right
    fixture.request(3, 0, &[popup], &[]);
    fixture.request(4, 2, &[popup_xdg, popup], &[]); // get_xdg_surface
    fixture.request(popup_xdg, 2, &[popup_role, 0, positioner], &[]); // get_popup
    fixture.request(layer_surface, 5, &[popup_role], &[]); // zwlr_layer_surface_v1.get_popup
    fixture.request(popup, 6, &[], &[]);
    let serial = fixture
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            (object == popup_xdg && opcode == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("the popup is configured");
    fixture.request(popup_xdg, 4, &[serial], &[]); // ack_configure
    fixture.request(6, 1, &[viewport, popup], &[]);
    fixture.request(viewport, 2, &[400, 300], &[]);
    fill_layer(&mut fixture, popup, buffer, u32::MAX);
    click_samples_the_frame(&mut fixture, "an opaque panel menu covers the window");
    println!("pick-color panel menu over block_capture checked");
}

#[test]
fn pick_color_over_a_blocked_window_follows_an_opaque_panel_menu() {
    if run_isolated(
        "TIDEWM_PICK_COLOR_PANEL_MENU_CHILD",
        concat!(
            module_path!(),
            "::pick_color_over_a_blocked_window_follows_an_opaque_panel_menu"
        ),
        &format!("{CONFIG}rule {{\n xwayland = false\n block_capture = true\n}}\n"),
    ) {
        return;
    }
    panel_menu_over_a_blocked_window_decides_the_pixel();
}
