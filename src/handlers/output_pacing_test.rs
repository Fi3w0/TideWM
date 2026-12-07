//! One output's animation must neither pace nor repaint another output.
//! Two outputs with one window on the first: an animated border keeps only
//! the first output re-arming, the maintenance timer does not tick at
//! either output's rate, and a ripple on the window names only its output.

use super::pointer_fixture::{run_isolated, Fixture, TestMotion, TestMouse, NEXT_ID, WL_POINTER};
use crate::backend::animation_pacing::{
    advance_frame_clocks, maintenance_delay, OutputPacing, IDLE_MAINTENANCE,
};
use smithay::{
    backend::input::InputEvent,
    input::pointer::CursorImageStatus,
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::SERIAL_COUNTER,
};
use std::time::Duration;

/// Longer than the 100ms gates on the Depth and urgent-pulse clocks.
const TICK: Duration = Duration::from_millis(110);

/// Fixture output plus a second one to its right. Its mode is deliberately
/// unusual: pacing must come from the live mode, not a familiar rate.
fn two_outputs() -> (Fixture, Output, Output, WlSurface) {
    let (mut fixture, _) = Fixture::with_window();
    let first = fixture.state.space.outputs().next().cloned().unwrap();
    let second = Output::new(
        "pacing-second".into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "test".into(),
            model: "test".into(),
            serial_number: "pacing-second".into(),
        },
    );
    second.change_current_state(
        Some(Mode {
            size: (1100, 700).into(),
            refresh: 83_417,
        }),
        None,
        Some(Scale::Integer(1)),
        Some((1000, 0).into()),
    );
    fixture.state.connect_output(&second, (1000, 0).into());
    fixture.state.retile();
    let surface = fixture
        .state
        .space
        .elements()
        .next()
        .and_then(|window| window.toplevel().map(|t| t.wl_surface().clone()))
        .unwrap();
    fixture
        .state
        .focus_window(Some(surface.clone()), SERIAL_COUNTER.next_serial());
    for _ in 0..3 {
        fixture.dispatch();
    }
    fixture.state.refresh_space();
    fixture.state.take_redraw_requests();
    (fixture, first, second, surface)
}

fn animates(fixture: &Fixture, output: &Output) -> bool {
    let placements = fixture.state.render_placements(output).unwrap();
    fixture
        .state
        .output_has_active_animation(output, &placements)
}

fn period(output: &Output) -> Duration {
    crate::backend::udev::live_output_refresh_period(output).unwrap()
}

fn animated_border_paces_only_its_output() {
    let (mut fixture, first, second, _) = two_outputs();
    assert!(fixture.state.has_active_animation());
    assert!(animates(&fixture, &first));
    assert!(!animates(&fixture, &second));

    // The old timer ticked at the fastest live mode while anything animated.
    let pacing: Vec<OutputPacing> = [&first, &second]
        .into_iter()
        .map(|output| OutputPacing::sample(&fixture.state, output, period(output), true))
        .collect();
    assert!(pacing[0].animating && !pacing[1].animating);
    assert_eq!(maintenance_delay(true, &pacing), IDLE_MAINTENANCE);

    // The clocks every wake advances ask the still output for nothing.
    for tick in 0..3 {
        std::thread::sleep(TICK);
        advance_frame_clocks(&mut fixture.state);
        fixture.state.has_active_animation();
        fixture.dispatch();
        let requests = fixture.state.take_redraw_requests();
        assert!(
            !requests.includes(&second),
            "tick {tick}: the still output was asked to redraw"
        );
    }
}

fn ripple_repaints_only_its_output() {
    let (mut fixture, first, second, surface) = two_outputs();
    // The map ripple is still running; start from a still desktop.
    fixture.state.render.motion.ripples.clear();
    assert!(!animates(&fixture, &first));
    fixture
        .state
        .spawn_ripple(&surface, crate::config::RippleTrigger::Map);
    let requests = fixture.state.take_redraw_requests();
    assert!(requests.includes(&first));
    assert!(!requests.includes(&second));
    assert!(animates(&fixture, &first));
    assert!(!animates(&fixture, &second));
}

const BASE: &str = "welcome_hint = false\ngaps = 0\nanimations {\n enabled = false\n}\ndepth {\n enabled = false\n}\nebb_advanced {\n toast = false\n}\n";

#[test]
fn animated_border_on_one_output_does_not_pace_the_other() {
    if run_isolated(
        "TIDEWM_OUTPUT_PACING_BORDER_CHILD",
        concat!(
            module_path!(),
            "::animated_border_on_one_output_does_not_pace_the_other"
        ),
        &format!("engine = classic\nwater_effects = false\nborder {{\n animate = true\n}}\n{BASE}"),
    ) {
        return;
    }
    animated_border_paces_only_its_output();
}

#[test]
fn ripple_on_one_output_does_not_repaint_the_other() {
    if run_isolated(
        "TIDEWM_OUTPUT_PACING_RIPPLE_CHILD",
        concat!(
            module_path!(),
            "::ripple_on_one_output_does_not_repaint_the_other"
        ),
        &format!("engine = classic\nwater_effects = true\nborder {{\n animate = false\n}}\n{BASE}"),
    ) {
        return;
    }
    ripple_repaints_only_its_output();
}

fn float_physics_requests_only_its_start() {
    let (mut fixture, first, second, surface) = two_outputs();
    fixture.state.toggle_floating(&surface);
    for _ in 0..2 {
        fixture.dispatch();
    }
    fixture.state.refresh_space();
    fixture.state.physics.window_float_bodies.clear();
    fixture.state.take_redraw_requests();

    // A new body is the start: its output has to draw once to begin
    // re-arming itself.
    fixture.state.update_float_physics_full();
    assert!(fixture
        .state
        .physics
        .window_float_bodies
        .contains_key(&surface));
    let requests = fixture.state.take_redraw_requests();
    assert!(requests.includes(&first));
    assert!(!requests.includes(&second));

    // The wave keeps the body moving; it never settles here, so check a
    // fixed number of steps instead.
    for step in 0..5 {
        std::thread::sleep(Duration::from_millis(20));
        fixture.state.update_float_physics_full();
        let requests = fixture.state.take_redraw_requests();
        assert!(
            !requests.includes(&first),
            "step {step}: a running body asked its own output for a frame"
        );
        assert!(animates(&fixture, &first));
        assert!(!animates(&fixture, &second));
    }
}

#[test]
fn float_physics_does_not_rewake_its_own_output() {
    if run_isolated(
        "TIDEWM_OUTPUT_PACING_PHYSICS_CHILD",
        concat!(
            module_path!(),
            "::float_physics_does_not_rewake_its_own_output"
        ),
        &format!("engine = classic\nwater_effects = true\nborder {{\n animate = false\n}}\nphysics {{\n tier = full\n}}\n{BASE}"),
    ) {
        return;
    }
    float_physics_requests_only_its_start();
}
/// Runs `tick` until it reports that the effect stopped moving, asserting
/// that no call asks `output` for a frame. An output showing a moving effect
/// re-arms its own frames, and these clocks run right before a render on
/// every render path, so a request here only wakes the loop again.
fn assert_no_request_while_moving(
    fixture: &mut Fixture,
    output: &Output,
    what: &str,
    mut tick: impl FnMut(&mut Fixture) -> bool,
) {
    let mut moved = false;
    for step in 0..200 {
        std::thread::sleep(Duration::from_millis(10));
        let moving = tick(fixture);
        let requests = fixture.state.take_redraw_requests();
        assert!(
            !requests.includes(output),
            "{what}, step {step}: a running effect asked its own output for a frame"
        );
        moved |= moving;
        if moved && !moving {
            return;
        }
    }
    assert!(moved, "{what} never moved");
}

fn buoyancy_requests_only_its_start() {
    let (mut fixture, first, _, surface) = two_outputs();
    fixture.state.toggle_floating(&surface);
    for _ in 0..2 {
        fixture.dispatch();
    }
    fixture.state.refresh_space();
    // Settle whatever the float toggle started.
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(10));
        fixture.state.update_buoyancy();
        if !fixture
            .state
            .physics
            .window_buoyancy
            .values()
            .any(crate::buoyancy::BuoyancyState::needs_frame)
        {
            break;
        }
    }
    assert!(fixture.state.physics.window_buoyancy.contains_key(&surface));

    // Losing focus starts the sink: one request.
    fixture
        .state
        .focus_window(None, SERIAL_COUNTER.next_serial());
    fixture.state.take_redraw_requests();
    let mut started = false;
    for _ in 0..3 {
        fixture.state.update_buoyancy();
        started |= fixture.state.take_redraw_requests().includes(&first);
    }
    assert!(started, "the sink did not ask its output to start");
    assert_no_request_while_moving(&mut fixture, &first, "buoyancy", |fixture| {
        fixture.state.update_buoyancy();
        fixture
            .state
            .physics
            .window_buoyancy
            .values()
            .any(crate::buoyancy::BuoyancyState::needs_frame)
    });
}

#[test]
fn buoyancy_does_not_rewake_its_own_output() {
    if run_isolated(
        "TIDEWM_OUTPUT_PACING_BUOYANCY_CHILD",
        concat!(module_path!(), "::buoyancy_does_not_rewake_its_own_output"),
        &format!("engine = classic\nwater_effects = true\nborder {{\n animate = false\n}}\nbuoyancy {{\n enabled = true\n}}\n{BASE}"),
    ) {
        return;
    }
    buoyancy_requests_only_its_start();
}

#[test]
fn cursor_motion_redraws_only_outputs_it_can_touch() {
    if run_isolated(
        "TIDEWM_OUTPUT_PACING_CURSOR_CHILD",
        concat!(
            module_path!(),
            "::cursor_motion_redraws_only_outputs_it_can_touch"
        ),
        &format!("engine = classic\nwater_effects = false\n{BASE}"),
    ) {
        return;
    }
    let (mut fixture, first, second, _) = two_outputs();
    fixture.state.input.cursor_theme = None;
    for x in 200..264 {
        fixture.state.request_pointer_motion_redraw(
            (f64::from(x), 200.0).into(),
            (f64::from(x + 1), 200.0).into(),
        );
        let requests = fixture.state.take_redraw_requests();
        assert!(requests.includes(&first));
        assert!(
            !requests.includes(&second),
            "unrelated output dirtied at x={x}"
        );
    }

    // The fallback travels across the seam before its hotspot crosses it.
    fixture
        .state
        .request_pointer_motion_redraw((980.0, 200.0).into(), (995.0, 200.0).into());
    let requests = fixture.state.take_redraw_requests();
    assert!(requests.includes(&first) && requests.includes(&second));

    // Teleporting across the seam still clears the old cursor pixels.
    fixture
        .state
        .request_pointer_motion_redraw((700.0, 200.0).into(), (1200.0, 200.0).into());
    let requests = fixture.state.take_redraw_requests();
    assert!(requests.includes(&first) && requests.includes(&second));
}

#[test]
fn client_cursor_spill_repaints_fractional_output_and_hidden_cursor_skips_both() {
    if run_isolated(
        "TIDEWM_OUTPUT_PACING_CLIENT_CURSOR_CHILD",
        concat!(
            module_path!(),
            "::client_cursor_spill_repaints_fractional_output_and_hidden_cursor_skips_both"
        ),
        &format!("engine = classic\nwater_effects = false\n{BASE}"),
    ) {
        return;
    }
    let (mut fixture, first, second, _) = two_outputs();
    second.change_current_state(None, None, Some(Scale::Fractional(1.25)), None);

    let pointer = fixture.state.seat.get_pointer().unwrap();
    let start = pointer.current_location();
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(400.0 - start.x, 200.0 - start.y),
        });
    fixture.dispatch();
    let enter = u32::from(
        pointer
            .last_enter()
            .expect("pointer entered the mapped client"),
    );
    let (cursor, viewport, buffer) = (NEXT_ID, NEXT_ID + 1, NEXT_ID + 2);
    fixture.request(3, 0, &[cursor], &[]);
    fixture.request(WL_POINTER, 0, &[enter, cursor, 15, 4], &[]);
    fixture.request(6, 1, &[viewport, cursor], &[]);
    fixture.request(viewport, 2, &[160, 40], &[]);
    fixture.request(5, 1, &[buffer, u32::MAX, 0, u32::MAX, u32::MAX], &[]);
    fixture.request(cursor, 1, &[buffer, 0, 0], &[]);
    fixture.request(cursor, 6, &[], &[]);
    fixture.dispatch();
    assert!(matches!(
        fixture.state.input.cursor_status,
        CursorImageStatus::Surface(_)
    ));
    fixture.state.take_redraw_requests();

    fixture
        .state
        .request_pointer_motion_redraw((400.0, 200.0).into(), (440.0, 200.0).into());
    let requests = fixture.state.take_redraw_requests();
    assert!(requests.includes(&first));
    assert!(!requests.includes(&second));

    // The hotspot stays on the first output while the image itself spills
    // over the seam. A location-only check would miss the second output.
    fixture
        .state
        .request_pointer_motion_redraw((800.0, 200.0).into(), (900.0, 200.0).into());
    let requests = fixture.state.take_redraw_requests();
    assert!(requests.includes(&first) && requests.includes(&second));

    fixture.request(WL_POINTER, 0, &[enter, 0, 0, 0], &[]);
    fixture.dispatch();
    assert_eq!(fixture.state.input.cursor_status, CursorImageStatus::Hidden);
    fixture.state.take_redraw_requests();
    fixture
        .state
        .request_pointer_motion_redraw((900.0, 200.0).into(), (1100.0, 200.0).into());
    let requests = fixture.state.take_redraw_requests();
    assert!(!requests.includes(&first) && !requests.includes(&second));
}
