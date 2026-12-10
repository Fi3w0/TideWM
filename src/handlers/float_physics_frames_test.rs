//! A kicked full-tier body must move on every frame of a 144 Hz and a
//! 180 Hz schedule, not stall on the frames shorter than a fixed step.

use super::pointer_fixture::{run_isolated, Fixture};
use std::time::{Duration, Instant};

const BASE: &str = "welcome_hint = false\ngaps = 0\nanimations {\n enabled = false\n}\ndepth {\n enabled = false\n}\nebb_advanced {\n toast = false\n}\n";

fn frames_all_move(hz: f64) {
    let (mut fixture, _) = Fixture::with_window();
    let surface = fixture
        .state
        .space
        .elements()
        .next()
        .and_then(|window| window.toplevel().map(|t| t.wl_surface().clone()))
        .unwrap();
    fixture.state.toggle_floating(&surface);
    for _ in 0..3 {
        fixture.dispatch();
    }
    fixture.state.refresh_space();
    fixture.state.physics.window_float_bodies.clear();

    let base = Instant::now();
    fixture.state.physics.float_physics_last_tick = base;
    // A drag-sized kick: velocity 150 px/s toward the right.
    fixture.state.float_physics_kick(&surface, (1875.0, 0.0));
    let mut previous = 0.0;
    for frame in 1..=12 {
        let now = base + Duration::from_secs_f64(frame as f64 / hz);
        fixture.state.update_float_physics_full_at(now);
        let offset = fixture.state.physics.window_float_bodies[&surface].offset.0;
        assert!(
            offset - previous > 0.1,
            "{hz} Hz frame {frame}: moved {} px",
            offset - previous
        );
        previous = offset;
    }
}

fn run(hz: f64, name: &str, child: &str) {
    if run_isolated(
        child,
        name,
        &format!("engine = classic\nwater_effects = true\nphysics {{\n tier = full\n bounce_off_edges = false\n wave {{\n enabled = false\n }}\n}}\n{BASE}"),
    ) {
        return;
    }
    frames_all_move(hz);
}

#[test]
fn kicked_body_moves_every_frame_at_144_hz() {
    run(
        144.0,
        concat!(module_path!(), "::kicked_body_moves_every_frame_at_144_hz"),
        "TIDEWM_FLOAT_FRAMES_144_CHILD",
    );
}

#[test]
fn kicked_body_moves_every_frame_at_180_hz() {
    run(
        180.0,
        concat!(module_path!(), "::kicked_body_moves_every_frame_at_180_hz"),
        "TIDEWM_FLOAT_FRAMES_180_CHILD",
    );
}
