//! An idle desktop must not wake its outputs. With a mapped window whose
//! client never commits again (a stopped client) and effects off, the
//! maintenance work both backends run on their timers must not request a
//! redraw or report an active animation. Each request becomes a rendered,
//! usually empty, frame on every output it names.

use super::pointer_fixture::{run_isolated, Fixture};
use std::time::Duration;

/// Longer than the 100ms gates on the depth and urgent-pulse ticks, so every
/// maintenance tick below runs their full bodies.
const TICK: Duration = Duration::from_millis(110);

fn idle_desktop_requests_no_redraw() {
    let (mut fixture, _) = Fixture::with_window();
    // Settle the map: its retile, focus and layout requests are real damage.
    for _ in 0..3 {
        fixture.dispatch();
    }
    fixture.state.take_redraw_requests();
    let outputs: Vec<_> = fixture.state.space.outputs().cloned().collect();
    assert!(!outputs.is_empty());

    for tick in 0..4 {
        std::thread::sleep(TICK);
        let state = &mut fixture.state;
        // The shared part of udev's maintenance timer and redraw wakeup and
        // winit's frame timer.
        state.ebb_tick(false);
        state.ebb_maintain(false);
        state.update_window_depths();
        state.update_urgent_pulses();
        state.update_float_physics_full();
        state.update_currents();
        assert!(
            state.physics.window_currents.is_empty(),
            "tick {tick}: disabled currents must not populate window_currents"
        );
        state.update_buoyancy();
        for output in &outputs {
            assert_eq!(state.caustics_redraw_delay_for_output(output), None);
        }
        assert!(
            !state.has_active_animation(),
            "tick {tick}: animation active"
        );
        state.refresh_space();
        state.popups.cleanup();
        state.refresh_popup_grab();
        state.cleanup_capture();
        fixture.dispatch();

        let requests = fixture.state.take_redraw_requests();
        for output in &outputs {
            assert!(
                !requests.includes(output),
                "tick {tick}: idle maintenance requested a redraw of {}",
                output.name()
            );
        }
    }
}

const IDLE_CONFIG: &str = "welcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\nborder {\n animate = false\n}\ndepth {\n enabled = false\n}\nebb_advanced {\n toast = false\n}\n";

#[test]
fn classic_idle_desktop_requests_no_redraw() {
    if run_isolated(
        "TIDEWM_IDLE_REDRAW_CLASSIC_CHILD",
        concat!(module_path!(), "::classic_idle_desktop_requests_no_redraw"),
        &format!("engine = classic\n{IDLE_CONFIG}"),
    ) {
        return;
    }
    idle_desktop_requests_no_redraw();
}

#[test]
fn scroll_idle_desktop_requests_no_redraw() {
    if run_isolated(
        "TIDEWM_IDLE_REDRAW_SCROLL_CHILD",
        concat!(module_path!(), "::scroll_idle_desktop_requests_no_redraw"),
        &format!("engine = scroll\n{IDLE_CONFIG}"),
    ) {
        return;
    }
    idle_desktop_requests_no_redraw();
}

#[test]
fn ocean_idle_desktop_requests_no_redraw() {
    if run_isolated(
        "TIDEWM_IDLE_REDRAW_OCEAN_CHILD",
        concat!(module_path!(), "::ocean_idle_desktop_requests_no_redraw"),
        &format!("engine = ocean\n{IDLE_CONFIG}"),
    ) {
        return;
    }
    idle_desktop_requests_no_redraw();
}

#[test]
fn ocean_currents_run_for_ocean_floating_windows() {
    let config = "engine = ocean\nwelcome_hint = false\nwater_effects = true\ncurrents {\n enabled = true\n strength = 1.0\n}\nanimations {\n enabled = false\n}\nocean {\n placement = reef\n}\n";
    if run_isolated(
        "TIDEWM_OCEAN_CURRENTS_CHILD",
        concat!(
            module_path!(),
            "::ocean_currents_run_for_ocean_floating_windows"
        ),
        config,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    for _ in 0..3 {
        fixture.dispatch();
    }
    let surface = fixture
        .state
        .focused_window_surface()
        .expect("mapped window should be focused");
    fixture.state.toggle_floating(&surface);
    fixture.dispatch();
    assert!(
        fixture
            .state
            .spatial
            .ocean
            .floating_rect(&surface)
            .is_some(),
        "window should be floating in Ocean"
    );
    assert!(
        fixture
            .state
            .spatial
            .workspaces
            .floating_workspace
            .is_empty(),
        "Ocean floaters live in ocean.floating, not Classic floating_workspace"
    );

    fixture.state.update_currents();
    assert!(
        !fixture.state.physics.window_currents.is_empty(),
        "Ocean currents should populate window_currents for Ocean floating windows"
    );
}

/// A camera glide marks buoyancy for a resync on every tick. A floater that
/// was already settling on screen keeps its output animating by itself, so
/// those resyncs must not ask for another frame each tick: the redraw
/// wakeup runs the same clocks again before the output's VBlank and would
/// spin until the glide ends.
#[test]
fn camera_glide_does_not_rewake_a_settling_floater() {
    let config = "engine = ocean\nwelcome_hint = false\nwater_effects = true\ngaps = 0\ncurrents {\n enabled = false\n}\nbuoyancy {\n enabled = true\n default_weight = 1.0\n settle = 5000ms\n}\nanimations {\n enabled = false\n}\nocean {\n placement = reef\n}\n";
    if run_isolated(
        "TIDEWM_BUOYANCY_GLIDE_CHILD",
        concat!(
            module_path!(),
            "::camera_glide_does_not_rewake_a_settling_floater"
        ),
        config,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    for _ in 0..3 {
        fixture.dispatch();
    }
    let surface = fixture
        .state
        .focused_window_surface()
        .expect("mapped window should be focused");
    fixture.state.toggle_floating(&surface);
    // Unfocused, the floater sinks toward its weight over the settle time.
    fixture
        .state
        .focus_window(None, smithay::utils::SERIAL_COUNTER.next_serial());
    fixture.dispatch();
    let output = fixture.state.space.outputs().next().cloned().unwrap();

    // The floater starts settling: that start wakes its output once.
    fixture.state.update_buoyancy();
    assert!(fixture
        .state
        .physics
        .window_buoyancy
        .get(&surface)
        .is_some_and(crate::buoyancy::BuoyancyState::needs_frame));
    assert!(fixture.state.take_redraw_requests().includes(&output));

    // A short glide that keeps the floater on screen.
    fixture
        .state
        .spatial
        .ocean
        .animate_pan(&output.name(), 10.0, 0.0, Duration::from_secs(5), 0.0);
    for tick in 0..3 {
        std::thread::sleep(Duration::from_millis(5));
        fixture.state.update_buoyancy();
        assert!(fixture
            .state
            .physics
            .window_buoyancy
            .get(&surface)
            .is_some_and(crate::buoyancy::BuoyancyState::needs_frame));
        assert!(
            !fixture.state.take_redraw_requests().includes(&output),
            "tick {tick}: a glide resync re-woke an output already showing the floater"
        );
    }
}

#[path = "redraw_sources_test.rs"]
mod redraw_sources_test;
