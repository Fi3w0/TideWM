//! One output's animation must neither pace nor repaint another output.
//! Two outputs with one window on the first: an animated border keeps only
//! the first output re-arming, the maintenance timer does not tick at
//! either output's rate, and a ripple on the window names only its output.

use super::pointer_fixture::{run_isolated, Fixture, TestMotion, TestMouse, NEXT_ID, WL_POINTER};
use crate::backend::animation_pacing::{advance_frame_clocks, maintenance_delay, OutputPacing};
use smithay::{
    backend::input::InputEvent,
    input::pointer::CursorImageStatus,
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::SERIAL_COUNTER,
};
use std::time::{Duration, Instant};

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
    // The paced border is the only animation, so the timer paces it.
    assert!(!pacing[0].animating && !pacing[1].animating);
    // A border not drawn yet is due: the first output draws it itself.
    assert_eq!(
        pacing[0].border.map(|border| border.delay),
        Some(Duration::ZERO)
    );
    assert_eq!(pacing[1].border, None);

    // After its frame the border waits for its next step, below the
    // retrace of neither output (`border.animation_fps` defaults to 60).
    let placements = fixture.state.render_placements(&first).unwrap();
    assert!(!fixture.state.output_rearms_frame(&first, &placements));
    let pacing: Vec<OutputPacing> = [&first, &second]
        .into_iter()
        .map(|output| OutputPacing::sample(&fixture.state, output, period(output), true))
        .collect();
    assert!(!pacing[0].animating && !pacing[1].animating);
    let step = pacing[0].border.expect("paced border").delay;
    assert!(step > Duration::ZERO && step <= Duration::from_micros(16_667));
    assert_eq!(pacing[1].border, None);
    assert_eq!(maintenance_delay(true, &pacing), step);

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

// `border.animation_fps` paces an output whose only animation is a border.
// A native-style frame chain is simulated at a 180 Hz retrace: a frame is
// drawn when the previous one left the output animating (the `dirty`
// re-arm of `render_surface`) or when the border step the previous frame
// scheduled has passed (the maintenance timer and the winit tick).

const RETRACE: Duration = Duration::from_micros(5_556);

fn border_cap_config(water: bool, fps: u32) -> String {
    format!(
        "engine = classic\nwater_effects = {water}\nborder {{\n animate = true\n animation_fps = {fps}\n}}\n{BASE}"
    )
}

fn settled_border_fixture() -> (Fixture, Output) {
    let (mut fixture, _) = Fixture::with_window();
    for _ in 0..3 {
        fixture.dispatch();
    }
    fixture.state.refresh_space();
    fixture.state.render.motion.ripples.clear();
    fixture.state.take_redraw_requests();
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    (fixture, output)
}

/// Frames drawn and retraces passed over `duration`.
fn run_chain(fixture: &mut Fixture, output: &Output, duration: Duration) -> (u32, u32) {
    run_chain_at(fixture, output, duration, RETRACE, None)
}

/// `run_chain` at another retrace, with an independent client that damages
/// the output every `damage` (its frame is drawn at the next retrace).
fn run_chain_at(
    fixture: &mut Fixture,
    output: &Output,
    duration: Duration,
    retrace: Duration,
    damage: Option<Duration>,
) -> (u32, u32) {
    let start = Instant::now();
    let mut next = start;
    let mut next_damage = start;
    let (mut frames, mut retraces) = (0, 0);
    let mut dirty = true;
    while start.elapsed() < duration {
        next += retrace;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        retraces += 1;
        let state = &mut fixture.state;
        if let Some(damage) = damage {
            while next_damage <= Instant::now() {
                dirty = true;
                next_damage += damage;
            }
        }
        state.has_active_animation();
        if dirty || state.border_step_passed(output) {
            let placements = state.render_placements(output).unwrap();
            state.border_time_secs(&state.config.border);
            frames += 1;
            dirty = state.output_rearms_frame(output, &placements);
        }
    }
    (frames, retraces)
}

fn capped_border_rearms_at_the_cap() {
    let (mut fixture, output) = settled_border_fixture();
    assert_eq!(fixture.state.config.border.animation_fps, 60);
    let (frames, retraces) = run_chain(&mut fixture, &output, Duration::from_secs(1));
    assert!(retraces > 120, "retraces {retraces}");
    assert!(
        (45..=66).contains(&frames),
        "{frames} frames over {retraces} retraces at a cap of 60"
    );
}

#[test]
fn border_only_output_rearms_at_the_cap() {
    if run_isolated(
        "TIDEWM_BORDER_PACING_CAP_CHILD",
        concat!(module_path!(), "::border_only_output_rearms_at_the_cap"),
        &border_cap_config(false, 60),
    ) {
        return;
    }
    capped_border_rearms_at_the_cap();
}

fn zero_follows_the_refresh_rate() {
    let (mut fixture, output) = settled_border_fixture();
    assert_eq!(fixture.state.config.border.animation_fps, 0);
    let (frames, retraces) = run_chain(&mut fixture, &output, Duration::from_millis(400));
    assert_eq!(frames, retraces, "every retrace draws a frame");
}

#[test]
fn zero_cap_draws_every_retrace() {
    if run_isolated(
        "TIDEWM_BORDER_PACING_ZERO_CHILD",
        concat!(module_path!(), "::zero_cap_draws_every_retrace"),
        &border_cap_config(false, 0),
    ) {
        return;
    }
    zero_follows_the_refresh_rate();
}

fn ripple_restores_the_full_rate() {
    let (mut fixture, output) = settled_border_fixture();
    let surface = fixture
        .state
        .space
        .elements()
        .next()
        .and_then(|window| window.toplevel().map(|t| t.wl_surface().clone()))
        .unwrap();
    // Paced first: the border alone does not re-arm every retrace.
    let (frames, retraces) = run_chain(&mut fixture, &output, Duration::from_millis(300));
    assert!(
        frames * 2 < retraces,
        "{frames} frames, {retraces} retraces"
    );

    fixture
        .state
        .spawn_ripple(&surface, crate::config::RippleTrigger::Map);
    fixture.state.take_redraw_requests();
    let (frames, retraces) = run_chain(&mut fixture, &output, Duration::from_millis(150));
    assert_eq!(frames, retraces, "a ripple keeps the output's own chain");

    fixture.state.render.motion.ripples.clear();
    fixture.state.has_active_animation();
    let (frames, retraces) = run_chain(&mut fixture, &output, Duration::from_millis(300));
    assert!(
        frames * 2 < retraces,
        "{frames} frames, {retraces} retraces"
    );
}

#[test]
fn ripple_on_a_paced_border_output_restores_the_full_rate() {
    if run_isolated(
        "TIDEWM_BORDER_PACING_RIPPLE_CHILD",
        concat!(
            module_path!(),
            "::ripple_on_a_paced_border_output_restores_the_full_rate"
        ),
        &border_cap_config(true, 60),
    ) {
        return;
    }
    ripple_restores_the_full_rate();
}

fn quantized_clock_moves_in_whole_steps() {
    let (fixture, _) = settled_border_fixture();
    let border = crate::config::BorderConfig {
        animate: true,
        animation_fps: 20,
        ..Default::default()
    };
    let step = 1.0 / 20.0;
    let mut seen = Vec::new();
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(5));
        let clock = f64::from(fixture.state.border_time_secs(&border));
        let steps = clock / step;
        assert!(
            (steps - steps.round()).abs() < 1e-3,
            "clock {clock} is not a whole 1/20 s step"
        );
        seen.push(steps.round() as i64);
    }
    // Wall-clock time still advances, one step at a time.
    assert!(seen.windows(2).all(|pair| pair[1] - pair[0] <= 1));
    assert!(seen.last() > seen.first(), "{seen:?}");
}

#[test]
fn border_clock_is_quantized_to_whole_steps() {
    if run_isolated(
        "TIDEWM_BORDER_PACING_CLOCK_CHILD",
        concat!(module_path!(), "::border_clock_is_quantized_to_whole_steps"),
        &border_cap_config(false, 60),
    ) {
        return;
    }
    quantized_clock_moves_in_whole_steps();
}

fn border_rides_along_with_other_damage() {
    let (mut fixture, output) = settled_border_fixture();
    let retrace = Duration::from_micros(6_944);
    let second = Duration::from_secs(1);
    let (alone, retraces) = run_chain_at(&mut fixture, &output, second, retrace, None);
    assert!(retraces > 130, "retraces {retraces}");
    assert!((45..=66).contains(&alone), "{alone} frames alone");

    // A client committing at about 63 fps: the output draws about as many
    // frames as the faster of the two sources, not the sum (about 120).
    let client = Duration::from_micros(15_873);
    run_chain_at(
        &mut fixture,
        &output,
        Duration::from_millis(200),
        retrace,
        Some(client),
    );
    let (shared, _) = run_chain_at(&mut fixture, &output, second, retrace, Some(client));
    assert!(
        (55..=72).contains(&shared),
        "{shared} frames with a 63 fps client and a 60 fps border"
    );

    // Once the client stops, the output returns to a frame per border step.
    run_chain_at(
        &mut fixture,
        &output,
        Duration::from_millis(200),
        retrace,
        None,
    );
    let (after, _) = run_chain_at(&mut fixture, &output, second, retrace, None);
    assert!(
        (45..=66).contains(&after),
        "{after} frames after the client"
    );
}

#[test]
fn border_rides_along_on_frames_other_damage_draws() {
    if run_isolated(
        "TIDEWM_BORDER_PACING_RIDE_CHILD",
        concat!(
            module_path!(),
            "::border_rides_along_on_frames_other_damage_draws"
        ),
        &border_cap_config(false, 60),
    ) {
        return;
    }
    border_rides_along_with_other_damage();
}

/// The native maintenance timer pacing a border-only output: each wake
/// samples the output, asks for a frame when a step is due (drawn at the
/// next retrace), and sleeps for `maintenance_delay`. Returns the timer's
/// wakes and the frames drawn over `duration`.
fn run_maintenance(fixture: &mut Fixture, output: &Output, duration: Duration) -> (u32, u32) {
    let start = Instant::now();
    let mut wake_at = start;
    let mut frame_at: Option<Instant> = None;
    let (mut wakes, mut frames) = (0, 0);
    while start.elapsed() < duration {
        if let Some(at) = frame_at.filter(|at| *at <= wake_at) {
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
            let state = &mut fixture.state;
            let placements = state.render_placements(output).unwrap();
            state.border_time_secs(&state.config.border);
            state.output_rearms_frame(output, &placements);
            frames += 1;
            frame_at = None;
            continue;
        }
        std::thread::sleep(wake_at.saturating_duration_since(Instant::now()));
        wakes += 1;
        let active = fixture.state.has_active_animation();
        let sample = OutputPacing::sample(&fixture.state, output, RETRACE, active);
        if frame_at.is_none() && sample.needs_wake(true) {
            let retraces = start.elapsed().as_nanos() / RETRACE.as_nanos() + 1;
            frame_at = Some(start + RETRACE * retraces as u32);
        }
        wake_at = Instant::now() + maintenance_delay(active, &[sample]);
    }
    (wakes, frames)
}

fn maintenance_wakes_once_per_border_step() {
    let (mut fixture, output) = settled_border_fixture();
    assert_eq!(fixture.state.config.border.animation_fps, 60);
    run_maintenance(&mut fixture, &output, Duration::from_millis(100));
    let (wakes, frames) = run_maintenance(&mut fixture, &output, Duration::from_secs(1));
    assert!(
        (50..=66).contains(&frames),
        "{frames} border frames at a cap of 60"
    );
    // One wake per step. Waking a retrace after each due step to learn the
    // next deadline made it two (the 2026-12-10 audit saw ~100 wakes/s).
    assert!(
        wakes <= frames + frames / 10 + 3,
        "{wakes} timer wakes for {frames} border frames"
    );
}

#[test]
fn border_only_output_wakes_the_timer_once_per_step() {
    if run_isolated(
        "TIDEWM_BORDER_PACING_TIMER_CHILD",
        concat!(
            module_path!(),
            "::border_only_output_wakes_the_timer_once_per_step"
        ),
        &border_cap_config(false, 60),
    ) {
        return;
    }
    maintenance_wakes_once_per_border_step();
}

fn depth_artwork_names_only_the_sleeping_output() {
    let (mut fixture, first, _, surface) = two_outputs();
    fixture
        .state
        .focus_window(None, SERIAL_COUNTER.next_serial());
    fixture.dispatch();
    std::thread::sleep(TICK);
    fixture.state.update_window_depths();
    assert!(fixture.state.depth_asleep(&surface));
    // A new artwork frame repaints these outputs, not every output.
    assert_eq!(fixture.state.depth_artwork_outputs(), vec![first]);
}

#[test]
fn depth_artwork_frames_repaint_only_outputs_with_a_sleeping_window() {
    if run_isolated(
        "TIDEWM_OUTPUT_PACING_DEPTH_ART_CHILD",
        concat!(
            module_path!(),
            "::depth_artwork_frames_repaint_only_outputs_with_a_sleeping_window"
        ),
        "engine = classic\nwater_effects = true\nwelcome_hint = false\ngaps = 0\nanimations {\n enabled = false\n}\nborder {\n animate = false\n}\ndepth {\n enabled = true\n after = 0\n look = color\n}\nebb_advanced {\n toast = false\n}\n",
    ) {
        return;
    }
    depth_artwork_names_only_the_sleeping_output();
}
