//! The spread's cards that have no place on the real desktop fade with the
//! zoom, so none of them pops in at the start of an open or out at the end of
//! a close.

use super::{action, populate};
use crate::handlers::pointer_fixture::{run_isolated, Fixture};
use crate::tide_core::overview::model::OverviewScene;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use std::time::{Duration, Instant};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\n\
animations {\n enabled = true\n}\noverview {\n live = true\n}\n";

fn isolated(child: &str, name: &str, config: &str) -> bool {
    run_isolated(child, &format!("{}::{name}", module_path!()), config)
}

/// How much of a card's window is drawn: its opacity after the dim and fade.
fn drawn(scene: &OverviewScene, surface: &WlSurface) -> f32 {
    let placement = scene
        .placements
        .iter()
        .find(|p| p.surface() == Some(surface))
        .expect("the window has a card");
    (1.0 - placement.dim) * placement.fade
}

#[test]
fn cards_of_other_workspaces_fade_with_the_zoom_and_current_ones_do_not() {
    if isolated(
        "TIDEWM_SPREAD_FADE_CHILD",
        "cards_of_other_workspaces_fade_with_the_zoom_and_current_ones_do_not",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    assert_eq!(action(&mut f, "overview-open:spread")["ok"], true);
    let output = f.state.space.outputs().next().unwrap().clone();
    let at = |f: &Fixture, p: f64| f.state.overview_scene(&output, p, 0.0).unwrap();

    // windows[0] and [1] are on the current workspace, [2] and [3] elsewhere.
    for (progress, expected) in [(1.0, 0.7), (0.5, 0.425), (0.1, 0.097), (0.0, 0.0)] {
        let scene = at(&f, progress);
        for other in &windows[2..] {
            let opacity = drawn(&scene, other);
            assert!(
                (opacity - expected).abs() < 1e-5,
                "p={progress}: {opacity} vs {expected}"
            );
        }
        for current in &windows[..2] {
            assert_eq!(drawn(&scene, current), 1.0, "p={progress}");
        }
    }
    // The open's overshoot never brightens a card past its faded value.
    for other in &windows[2..] {
        assert!(drawn(&at(&f, 1.2), other) <= 0.7 + 1e-5);
    }

    // Let the open run to its end, then close.
    let started = Instant::now();
    while f.state.live_overview.as_ref().unwrap().needs_frame() {
        assert!(started.elapsed() < Duration::from_secs(10), "never opened");
        std::thread::sleep(Duration::from_millis(10));
        f.state.tick_live_overview();
    }
    // Closing: it starts at the faded value, ends gone, and is not drawn once
    // the zoom has settled and the overview ended.
    action(&mut f, "overview-close");
    let overview = f.state.live_overview.as_ref().expect("closing, not gone");
    assert!(overview.closing);
    let first = drawn(&f.state.overview_scene_now(&output).unwrap(), &windows[3]);
    assert!(first > 0.5 && first <= 0.7 + 1e-5, "{first}");
    let started = Instant::now();
    let mut last = first;
    while f.state.live_overview.is_some() {
        assert!(started.elapsed() < Duration::from_secs(10), "never settled");
        std::thread::sleep(Duration::from_millis(10));
        f.state.tick_live_overview();
        if f.state.live_overview.is_some() {
            let scene = f.state.overview_scene_now(&output).unwrap();
            last = drawn(&scene, &windows[3]);
            assert_eq!(drawn(&scene, &windows[0]), 1.0);
        }
    }
    assert!(last < 0.05, "the last frame still shows the card: {last}");
    assert!(f.state.overview_scene_now(&output).is_none());
}

#[test]
fn a_faded_cards_backing_fades_with_it_and_goes_at_zero() {
    if isolated(
        "TIDEWM_SPREAD_FADE_BACKING_CHILD",
        "a_faded_cards_backing_fades_with_it_and_goes_at_zero",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    assert_eq!(action(&mut f, "overview-open:spread")["ok"], true);
    let output = f.state.space.outputs().next().unwrap().clone();
    let Some(mut renderer) = crate::shader_effect::software_renderer() else {
        println!("spread fade backing checked (software GLES unavailable)");
        return;
    };
    let mut cache = None;
    let program = crate::decoration::border_program(&mut cache, &mut renderer).unwrap();
    let scene = f.state.overview_scene(&output, 1.0, 0.0).unwrap();
    let placement = scene
        .placements
        .iter()
        .find(|p| p.surface() == Some(&windows[3]))
        .unwrap()
        .clone();
    let backing = |placement: &crate::placement::PlacedWindow| {
        f.state.window_dim_backing(
            &output,
            placement,
            placement.surface().unwrap(),
            program.clone(),
        )
    };
    assert!(backing(&placement).is_some());
    assert!(backing(&placement.clone().with_fade(0.4)).is_some());
    assert!(backing(&placement.with_fade(0.0)).is_none());
    println!("spread fade backing checked");
}
