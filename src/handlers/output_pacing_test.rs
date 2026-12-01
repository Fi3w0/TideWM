//! One output's animation must neither pace nor repaint another output.
//! Two outputs with one window on the first: an animated border keeps only
//! the first output re-arming, the maintenance timer does not tick at
//! either output's rate, and a ripple on the window names only its output.

use super::pointer_fixture::{run_isolated, Fixture};
use crate::backend::animation_pacing::{
    advance_frame_clocks, maintenance_delay, OutputPacing, IDLE_MAINTENANCE,
};
use smithay::{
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
