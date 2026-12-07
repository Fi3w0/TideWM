//! `border.animation_fps` paces an output whose only animation is a border.
//! A native-style frame chain is simulated at a 180 Hz retrace: a frame is
//! drawn when the previous one left the output animating (the `dirty`
//! re-arm of `render_surface`) or when the border step the previous frame
//! scheduled has passed (the maintenance timer and the winit tick).

use super::pointer_fixture::{run_isolated, Fixture};
use smithay::output::Output;
use std::time::{Duration, Instant};

const RETRACE: Duration = Duration::from_micros(5_556);
const BASE: &str = "welcome_hint = false\ngaps = 0\nanimations {\n enabled = false\n}\ndepth {\n enabled = false\n}\nebb_advanced {\n toast = false\n}\n";

fn config(water: bool, fps: u32) -> String {
    format!(
        "engine = classic\nwater_effects = {water}\nborder {{\n animate = true\n animation_fps = {fps}\n}}\n{BASE}"
    )
}

fn settled() -> (Fixture, Output) {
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
    let start = Instant::now();
    let mut next = start;
    let (mut frames, mut retraces) = (0, 0);
    let mut dirty = true;
    while start.elapsed() < duration {
        next += RETRACE;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        retraces += 1;
        let state = &mut fixture.state;
        state.has_active_animation();
        if dirty || state.border_step_passed(output) {
            let placements = state.render_placements(output).unwrap();
            state.border_time_secs(state.config.border.animation_fps);
            frames += 1;
            dirty = state.output_rearms_frame(output, &placements);
        }
    }
    (frames, retraces)
}

fn capped_border_rearms_at_the_cap() {
    let (mut fixture, output) = settled();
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
        &config(false, 60),
    ) {
        return;
    }
    capped_border_rearms_at_the_cap();
}

fn zero_follows_the_refresh_rate() {
    let (mut fixture, output) = settled();
    assert_eq!(fixture.state.config.border.animation_fps, 0);
    let (frames, retraces) = run_chain(&mut fixture, &output, Duration::from_millis(400));
    assert_eq!(frames, retraces, "every retrace draws a frame");
}

#[test]
fn zero_cap_draws_every_retrace() {
    if run_isolated(
        "TIDEWM_BORDER_PACING_ZERO_CHILD",
        concat!(module_path!(), "::zero_cap_draws_every_retrace"),
        &config(false, 0),
    ) {
        return;
    }
    zero_follows_the_refresh_rate();
}

fn ripple_restores_the_full_rate() {
    let (mut fixture, output) = settled();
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
        &config(true, 60),
    ) {
        return;
    }
    ripple_restores_the_full_rate();
}

fn quantized_clock_moves_in_whole_steps() {
    let (fixture, _) = settled();
    let step = 1.0 / 20.0;
    let mut seen = Vec::new();
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(5));
        let clock = f64::from(fixture.state.border_time_secs(20));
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
        &config(false, 60),
    ) {
        return;
    }
    quantized_clock_moves_in_whole_steps();
}
