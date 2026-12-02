//! A window's ripple is drawn on that window while the view moves: a Scroll
//! workspace slide or an Ocean camera pan must carry the ripple with the
//! window instead of leaving it at the screen spot where it spawned. A
//! cursor-anchored ripple belongs to the screen and stays put, and a window
//! on a hidden workspace gets no ripple on the visible one.
use super::engine_transition_test::{run_isolated_in, two_output_fixture};
use super::floating_placement_test::Fixture;
use crate::config::{Action, RippleTrigger};
use smithay::{
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
    utils::{Logical, Point, SERIAL_COUNTER},
};
use std::time::Duration;

/// Long enough that no ripple or slide finishes while a test samples it.
const SCROLL_CONFIG: &str = r#"engine = scroll
welcome_hint = false
water_effects = true
animations {
 enabled = false
}
depth {
 enabled = false
}
scroll {
 workspaces = separate
 workspace_scroll = true
 workspace_scroll_duration = 10s
}
rule {
 app_id = a
 output = A
}
"#;

const RIPPLE: &str = "ripple {\n triggers = [map, urgent]\n duration = 60s\n}\n";

fn map(f: &mut Fixture, app: &str) -> WlSurface {
    let id = f.window(app, None, (400, 300));
    let surface = f
        .state
        .foreign_toplevels
        .keys()
        .find(|s| s.id().protocol_id() == id)
        .cloned()
        .unwrap();
    f.state
        .focus_window(Some(surface.clone()), SERIAL_COUNTER.next_serial());
    f.dispatch();
    surface
}

/// The window's drawn top-left on output A, in A-local logical pixels.
fn drawn_loc(f: &Fixture, surface: &WlSurface) -> Option<Point<i32, Logical>> {
    let output = f.state.output_by_name("A").unwrap();
    let origin = f.state.space.output_geometry(&output).unwrap().loc;
    f.state
        .render_placements(&output)
        .unwrap()
        .into_iter()
        .find(|p| p.surface() == Some(surface))
        .map(|p| crate::placement::translated_rect(p.rect, p.view_offset).loc - origin)
}

/// Rebuilds A's scene the way a frame does and returns the one ripple's
/// center, or `None` when it is not drawn this frame.
fn drawn_ripple(f: &mut Fixture) -> Option<Point<f64, Logical>> {
    let output = f.state.output_by_name("A").unwrap();
    let placements = f.state.render_placements(&output).unwrap();
    f.state.sync_ripple_anchors(&output, &placements);
    assert_eq!(f.state.render.motion.ripples.len(), 1);
    let ripple = &f.state.render.motion.ripples[0];
    (!ripple.hidden).then_some(ripple.center)
}

fn fresh_ripple(f: &mut Fixture, surface: &WlSurface) -> Point<f64, Logical> {
    f.state.render.motion.ripples.clear();
    f.state.spawn_ripple(surface, RippleTrigger::Urgent);
    assert_eq!(f.state.render.motion.ripples.len(), 1, "no ripple spawned");
    f.state.render.motion.ripples[0].center
}

/// Holds A's vertical slide half way between the previous workspace and
/// the active one, the way a frame samples it mid-animation.
fn hold_slide_half_way(f: &mut Fixture, from: f32, previous: u32) {
    f.state.render.motion.workspace_scroll_cameras.insert(
        "A".into(),
        crate::swim::WorkspaceScrollCamera::start(from * 0.5, previous, Duration::from_secs(60)),
    );
}

fn close(a: Point<f64, Logical>, b: Point<f64, Logical>) -> bool {
    // The held slide still advances a hair between samples.
    (a.x - b.x).abs() <= 2.0 && (a.y - b.y).abs() <= 2.0
}

#[test]
fn scroll_workspace_slide_carries_the_window_ripple() {
    if run_isolated_in(
        module_path!(),
        "scroll_workspace_slide_carries_the_window_ripple",
        &format!("{SCROLL_CONFIG}{RIPPLE}"),
        "scroll slide ripple checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let a = map(&mut f, "a");
    let spawned = fresh_ripple(&mut f, &a);
    let before = drawn_loc(&f, &a).unwrap();
    assert!(close(drawn_ripple(&mut f).unwrap(), spawned));

    // Step down: workspace 1 slides up and out while 2 slides in.
    f.state.run_action(Action::WorkspaceStep(1));
    f.dispatch();
    hold_slide_half_way(&mut f, -1.0, 1);
    let during = drawn_loc(&f, &a).expect("outgoing window still drawn mid-slide");
    let moved = during - before;
    assert!(moved.y.abs() > 300, "window did not slide: {moved:?}");
    let expected = spawned + moved.to_f64();
    let drawn = drawn_ripple(&mut f).expect("ripple hidden while its window is drawn");
    assert!(
        close(drawn, expected),
        "ripple drawn at {drawn:?}, its window moved it to {expected:?} (spawned at {spawned:?})"
    );

    // Once the slide ends the window is off screen, and so is its ripple.
    f.state.render.motion.workspace_scroll_cameras.clear();
    assert!(drawn_loc(&f, &a).is_none());
    assert_eq!(
        drawn_ripple(&mut f),
        None,
        "ripple of an off-screen window drawn"
    );
    println!("scroll slide ripple checked");
}

#[test]
fn scroll_workspace_slide_leaves_a_cursor_ripple_on_screen() {
    let config = format!(
        "{SCROLL_CONFIG}ripple {{\n triggers = [map, urgent]\n duration = 60s\n anchor = cursor\n}}\n"
    );
    if run_isolated_in(
        module_path!(),
        "scroll_workspace_slide_leaves_a_cursor_ripple_on_screen",
        &config,
        "cursor ripple checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let a = map(&mut f, "a");
    let spawned = fresh_ripple(&mut f, &a);
    f.state.run_action(Action::WorkspaceStep(1));
    f.dispatch();
    hold_slide_half_way(&mut f, -1.0, 1);
    assert_eq!(drawn_ripple(&mut f), Some(spawned));
    println!("cursor ripple checked");
}

#[test]
fn hidden_workspace_window_gets_no_ripple_on_the_visible_one() {
    let config = format!(
        "{}{RIPPLE}",
        SCROLL_CONFIG.replace("workspace_scroll = true", "workspace_scroll = false")
    );
    if run_isolated_in(
        module_path!(),
        "hidden_workspace_window_gets_no_ripple_on_the_visible_one",
        &config,
        "hidden ripple checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let a = map(&mut f, "a");
    let output = f.state.output_by_name("A").unwrap();
    f.state.switch_workspace_immediate(&output, 2);
    f.dispatch();
    assert!(drawn_loc(&f, &a).is_none());
    f.state.render.motion.ripples.clear();
    f.state.spawn_ripple(&a, RippleTrigger::Urgent);
    let drawn: Vec<_> = f
        .state
        .render
        .motion
        .ripples
        .iter()
        .filter(|r| !r.hidden)
        .map(|r| r.center)
        .collect();
    assert!(drawn.is_empty(), "hidden window rippled at {drawn:?}");
    println!("hidden ripple checked");
}

#[test]
fn ocean_camera_pan_carries_the_window_ripple() {
    let config = format!(
        "engine = ocean\nwelcome_hint = false\nwater_effects = true\ngaps = 8\n\
         animations {{\n enabled = false\n}}\ndepth {{\n enabled = false\n}}\n\
         ocean {{\n camera_animation_ms = 0\n}}\nrule {{\n app_id = a\n output = A\n}}\n{RIPPLE}"
    );
    if run_isolated_in(
        module_path!(),
        "ocean_camera_pan_carries_the_window_ripple",
        &config,
        "ocean pan ripple checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let a = map(&mut f, "a");
    let spawned = fresh_ripple(&mut f, &a);
    let before = drawn_loc(&f, &a).unwrap();

    // Pan the canvas up and left by less than the window, so it stays on A.
    f.state.spatial.ocean.pan("A", 120.0, 90.0);
    let after = drawn_loc(&f, &a).expect("window still on screen after the pan");
    let moved = after - before;
    assert!(
        moved.x < 0 && moved.y < 0,
        "camera pan did not move the window: {moved:?}"
    );
    let expected = spawned + moved.to_f64();
    let drawn = drawn_ripple(&mut f).expect("ripple hidden while its window is drawn");
    assert!(
        close(drawn, expected),
        "ripple drawn at {drawn:?}, its window moved it to {expected:?} (spawned at {spawned:?})"
    );
    println!("ocean pan ripple checked");
}

/// A newly mapped window is visible in every engine, so the hidden-window
/// guard must not swallow its map ripple, and the ripple follows it.
fn map_ripples_in(engine: &str, test: &str) {
    let config = format!(
        "engine = {engine}\nwelcome_hint = false\nwater_effects = true\n\
         animations {{\n enabled = false\n}}\nrule {{\n app_id = a\n output = A\n}}\n{RIPPLE}"
    );
    if run_isolated_in(module_path!(), test, &config, "map ripple checked") {
        return;
    }
    let mut f = two_output_fixture();
    let a = map(&mut f, "a");
    let output = f.state.output_by_name("A").unwrap();
    let placements = f.state.render_placements(&output).unwrap();
    f.state.sync_ripple_anchors(&output, &placements);
    let ripple = f.state.render.motion.ripples.last().expect("no map ripple");
    assert!(!ripple.hidden);
    assert!(ripple
        .follow
        .as_ref()
        .is_some_and(|follow| follow.surface == a));
    println!("map ripple checked");
}

#[test]
fn classic_map_still_ripples() {
    map_ripples_in("classic", "classic_map_still_ripples");
}

#[test]
fn scroll_map_still_ripples() {
    map_ripples_in("scroll", "scroll_map_still_ripples");
}

#[test]
fn ocean_map_still_ripples() {
    map_ripples_in("ocean", "ocean_map_still_ripples");
}
