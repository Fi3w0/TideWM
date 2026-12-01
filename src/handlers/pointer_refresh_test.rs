//! What the client hears when the pointer focus is resolved again without
//! real motion. A pointer grab that ends restores the focus through Smithay,
//! which sends that surface the pointer position again; on a zoomed Ocean
//! camera that position must carry the camera scale like every other
//! motion, or the client sees the pointer jump after a click that did not
//! move it. A refresh after an output change must also move the pointer
//! back onto the outputs even when the client would hear nothing new.

use super::pointer_fixture::{
    absolute_motions, run_isolated, Fixture, TestButton, TestMotion, TestMouse, BTN_LEFT,
};
use smithay::{
    backend::input::{ButtonState, InputEvent},
    utils::{Logical, Point},
};
use std::time::Duration;

const CLASSIC: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";
const CONFIG: &str = "engine = ocean\nwelcome_hint = false\nwater_effects = false\nanimations {\n enabled = false\n}\nocean {\n camera_animation_ms = 0\n}\n";

/// The fixture window seen through an Ocean camera zoomed out to 0.5, with
/// the pointer moved onto it. Returns the surface-local position the client
/// last heard.
fn zoomed_out_window() -> (Fixture, (f64, f64)) {
    let (mut fixture, _) = Fixture::with_window();
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    fixture
        .state
        .spatial
        .ocean
        .zoom_at(&output.name(), (0.0, 0.0).into(), 0.5, Duration::ZERO);
    fixture.state.retile();
    fixture.dispatch();
    let placement = fixture
        .state
        .render_placements(&output)
        .unwrap()
        .into_iter()
        .next()
        .expect("the window is on screen");
    assert!((placement.view_scale - 0.5).abs() < 1e-9);
    let rect = crate::placement::translated_rect(placement.rect, placement.view_offset);
    let target: Point<f64, Logical> =
        (f64::from(rect.loc.x) + 100.0, f64::from(rect.loc.y) + 80.0).into();
    let start = fixture.state.seat.get_pointer().unwrap().current_location();
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(target.x - start.x, target.y - start.y),
        });
    let events = fixture.dispatch();
    let heard = absolute_motions(&events)
        .last()
        .copied()
        .or_else(|| enter_positions(&events).last().copied())
        .expect("the client heard the pointer arrive");
    (fixture, heard)
}

/// The surface-local positions of every `wl_pointer.enter` in `events`.
fn enter_positions(events: &[(u32, u16, Vec<u8>)]) -> Vec<(f64, f64)> {
    events
        .iter()
        .filter(|(object, opcode, _)| (*object, *opcode) == (super::pointer_fixture::WL_POINTER, 0))
        .map(|(_, _, body)| {
            (
                f64::from(i32::from_ne_bytes(body[8..12].try_into().unwrap())) / 256.0,
                f64::from(i32::from_ne_bytes(body[12..16].try_into().unwrap())) / 256.0,
            )
        })
        .collect()
}

fn click(fixture: &mut Fixture) -> Vec<(u32, u16, Vec<u8>)> {
    let mut events = Vec::new();
    for state in [ButtonState::Pressed, ButtonState::Released] {
        fixture
            .state
            .process_input_event(InputEvent::<TestMouse>::PointerButton {
                event: TestButton(BTN_LEFT, state),
            });
        events.extend(fixture.dispatch());
    }
    events
}

fn a_still_modifier_click_keeps_the_scaled_pointer_position() {
    let (mut fixture, heard) = zoomed_out_window();
    // No modifier needed, so a plain left click starts the compositor's
    // move grab, as Super+click does by default.
    fixture.state.config.pointer_modifier = crate::config::Mods::default();
    let events = click(&mut fixture);
    for position in absolute_motions(&events)
        .into_iter()
        .chain(enter_positions(&events))
    {
        assert_eq!(
            position, heard,
            "the grab ending sent an unscaled position: {events:?}"
        );
    }
    // The record of what the client knows is still true, so a refresh at
    // the same position sends nothing.
    fixture.state.refresh_pointer_focus();
    let events = fixture.dispatch();
    assert!(absolute_motions(&events).is_empty(), "{events:?}");
    println!("zoomed click checked");
}

#[test]
fn ending_a_grab_on_a_zoomed_ocean_keeps_the_scaled_position() {
    if run_isolated(
        "TIDEWM_POINTER_GRAB_ZOOM_CHILD",
        concat!(
            module_path!(),
            "::ending_a_grab_on_a_zoomed_ocean_keeps_the_scaled_position"
        ),
        CONFIG,
    ) {
        return;
    }
    a_still_modifier_click_keeps_the_scaled_pointer_position();
}

/// The output moves right past the pointer and the window moves with it by
/// the same offset, so the clamped pointer is at the same surface-local
/// position. The refresh must still move the pointer onto the output.
fn clamped_refresh_moves_the_pointer_even_when_the_client_hears_nothing_new() {
    let (mut fixture, location) = Fixture::with_window();
    let start = fixture.state.seat.get_pointer().unwrap().current_location();
    let inside: Point<f64, Logical> = (f64::from(location.x) + 5.0, 200.0).into();
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(inside.x - start.x, inside.y - start.y),
        });
    fixture.dispatch();
    let pointer = fixture.state.seat.get_pointer().unwrap();
    assert_eq!(pointer.current_location(), inside);

    let output = fixture.state.space.outputs().next().cloned().unwrap();
    let output_x = location.x + 10;
    fixture.state.space.map_output(&output, (output_x, 0));
    let window = fixture.state.space.elements().next().cloned().unwrap();
    fixture
        .state
        .space
        .map_element(window, (location.x + 5, location.y), false);
    fixture.state.refresh_pointer_focus();
    fixture.dispatch();
    assert_eq!(
        pointer.current_location(),
        Point::from((f64::from(output_x), 200.0)),
        "the pointer stayed off every output"
    );
    println!("clamped refresh checked");
}

#[test]
fn a_clamped_refresh_moves_the_pointer_onto_the_outputs() {
    if run_isolated(
        "TIDEWM_POINTER_CLAMP_REFRESH_CHILD",
        concat!(
            module_path!(),
            "::a_clamped_refresh_moves_the_pointer_onto_the_outputs"
        ),
        CLASSIC,
    ) {
        return;
    }
    clamped_refresh_moves_the_pointer_even_when_the_client_hears_nothing_new();
}
