//! Ocean camera and focus behaviour on real windows: a window that is
//! already fully on screen is never recentred, directional focus brings a
//! clipped window into view, the canvas has no Classic snap zones, and a
//! window drag near an output edge pans the canvas.
#[path = "finger_scroll_fixture.rs"]
mod finger_scroll_fixture;
use super::engine_transition_test::{run_isolated_in, two_output_fixture};
use super::floating_placement_test::Fixture;
use crate::ocean::framing::{visibility, Visibility};
use smithay::{
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
    utils::{Logical, Rectangle, SERIAL_COUNTER},
};

const CONFIG: &str = "engine = ocean\nwelcome_hint = false\nwater_effects = false\ngaps = 8\n\
    animations {\n enabled = false\n}\nocean {\n camera_animation_ms = 0\n placement = reef\n}\n\
    rule {\n app_id = a\n output = A\n}\n";

fn map(f: &mut Fixture) -> WlSurface {
    let id = f.window("a", None, (400, 300));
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

fn world_rect(f: &Fixture, surface: &WlSurface) -> Rectangle<i32, Logical> {
    f.state
        .spatial
        .ocean
        .world_rect(surface, f.state.config.gaps, f.state.config.bsp_split_bias)
        .unwrap()
}

fn viewport(f: &Fixture) -> smithay::utils::Size<i32, Logical> {
    let output = f.state.output_by_name("A").unwrap();
    f.state.space.output_geometry(&output).unwrap().size
}

fn fully_visible(f: &Fixture, surface: &WlSurface) -> bool {
    visibility(
        viewport(f),
        f.state.spatial.ocean.camera_target("A"),
        world_rect(f, surface),
    ) == Visibility::Full
}

#[test]
fn activating_a_fully_visible_window_leaves_the_camera_alone() {
    if run_isolated_in(
        module_path!(),
        "activating_a_fully_visible_window_leaves_the_camera_alone",
        CONFIG,
        "activation checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let first = map(&mut f);
    let second = map(&mut f);
    assert!(fully_visible(&f, &first) && fully_visible(&f, &second));

    let before = f.state.spatial.ocean.camera("A");
    f.state.activate_toplevel(&first);
    assert_eq!(
        f.state.spatial.ocean.camera("A"),
        before,
        "recentred a visible window"
    );

    // Panned far away, the same activation does bring it back.
    f.state.spatial.ocean.pan("A", 5000.0, 0.0);
    assert!(!fully_visible(&f, &first));
    f.state.activate_toplevel(&first);
    assert!(
        fully_visible(&f, &first),
        "activation left the window off screen"
    );
    println!("activation checked");
}

#[test]
fn directional_focus_scrolls_a_partly_visible_window_into_view() {
    if run_isolated_in(
        module_path!(),
        "directional_focus_scrolls_a_partly_visible_window_into_view",
        CONFIG,
        "directional focus checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let left = map(&mut f);
    let right = map(&mut f);
    assert!(world_rect(&f, &left).loc.x < world_rect(&f, &right).loc.x);
    assert!(fully_visible(&f, &left));

    // Pan so the left window is clipped by the screen edge but still shown.
    f.state.spatial.ocean.pan("A", 150.0, 0.0);
    assert_eq!(
        visibility(
            viewport(&f),
            f.state.spatial.ocean.camera_target("A"),
            world_rect(&f, &left)
        ),
        Visibility::Partial
    );
    f.state
        .focus_window(Some(right.clone()), SERIAL_COUNTER.next_serial());
    f.state.focus_direction(crate::config::Direction::Left);
    assert_eq!(f.state.focused_window_surface(), Some(left.clone()));
    assert!(
        fully_visible(&f, &left),
        "focus landed on a window still clipped by the edge: {:?}",
        f.state.spatial.ocean.camera("A")
    );

    // Focusing a window that is fully visible never moves the camera.
    let settled = f.state.spatial.ocean.camera("A");
    f.state.focus_direction(crate::config::Direction::Right);
    assert_eq!(f.state.focused_window_surface(), Some(right));
    assert_eq!(f.state.spatial.ocean.camera("A"), settled);
    println!("directional focus checked");
}

#[test]
fn the_canvas_has_no_classic_snap_zones() {
    if run_isolated_in(
        module_path!(),
        "the_canvas_has_no_classic_snap_zones",
        &format!("{CONFIG}snap {{\n enabled = true\n}}\n"),
        "snap checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let surface = map(&mut f);
    f.state.toggle_floating(&surface);
    assert!(f.state.spatial.ocean.floating_rect(&surface).is_some());
    for point in [(2.0, 450.0), (1198.0, 450.0), (600.0, 2.0), (2.0, 2.0)] {
        assert!(
            f.state.snap_target_at(&surface, point.into()).is_none(),
            "{point:?} snapped on the canvas"
        );
    }
    println!("snap checked");
}

#[test]
fn a_window_drag_in_the_edge_band_pans_toward_that_edge() {
    if run_isolated_in(
        module_path!(),
        "a_window_drag_in_the_edge_band_pans_toward_that_edge",
        CONFIG,
        "edge pan checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    // Output A spans x 0..1200 and B sits to its right: only A's left, top
    // and bottom edges are open.
    f.state.ocean_edge_pan_update((600.0, 450.0).into());
    assert!(
        f.state.input.ocean_nav.edge_pan.is_none(),
        "middle of the screen"
    );
    f.state.ocean_edge_pan_update((1195.0, 450.0).into());
    assert!(
        f.state.input.ocean_nav.edge_pan.is_none(),
        "edge shared with B"
    );
    f.state.ocean_edge_pan_update((3.0, 450.0).into());
    assert!(f.state.input.ocean_nav.edge_pan.is_some(), "open left edge");
    f.state.ocean_edge_pan_update((600.0, 450.0).into());
    assert!(f.state.input.ocean_nav.edge_pan.is_none(), "left the band");
    f.state.config.ocean.nav.edge_pan = false;
    f.state.ocean_edge_pan_update((3.0, 450.0).into());
    assert!(f.state.input.ocean_nav.edge_pan.is_none(), "switched off");
    println!("edge pan checked");
}

#[test]
fn fit_all_frames_every_window_and_frame_window_the_focused_one() {
    if run_isolated_in(
        module_path!(),
        "fit_all_frames_every_window_and_frame_window_the_focused_one",
        CONFIG,
        "framing checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let first = map(&mut f);
    let second = map(&mut f);
    // Push the camera far away, then frame everything from there.
    f.state.spatial.ocean.pan("A", 9000.0, 4000.0);
    f.state.run_action(crate::config::Action::OceanFitAll);
    assert!(fully_visible(&f, &first) && fully_visible(&f, &second));
    assert!(f.state.spatial.ocean.camera("A").zoom <= 1.0);

    f.state
        .focus_window(Some(first.clone()), SERIAL_COUNTER.next_serial());
    f.state.spatial.ocean.pan("A", -7000.0, 0.0);
    f.state.run_action(crate::config::Action::OceanFrameWindow);
    assert!(fully_visible(&f, &first));
    // Centred on the window, with padding to spare.
    let camera = f.state.spatial.ocean.camera("A");
    let rect = world_rect(&f, &first);
    let centre_x = camera.origin.x + f64::from(viewport(&f).w) / (2.0 * camera.zoom);
    assert!((centre_x - (f64::from(rect.loc.x) + f64::from(rect.size.w) / 2.0)).abs() < 1.0);
    println!("framing checked");
}

mod input {
    use super::finger_scroll_fixture::{FingerScroll, TestPad};
    use super::*;
    use crate::handlers::pointer_fixture::{
        TestButton, TestKey, TestMotion, TestMouse, TestWheel, BTN_LEFT,
    };
    use smithay::backend::input::{ButtonState, InputEvent, InputTime, KeyState};
    use std::time::Duration;

    const KEY_LEFTSHIFT: u32 = 42;
    const KEY_LEFTMETA: u32 = 125;

    const SLOW: &str = "engine = ocean\nwelcome_hint = false\nwater_effects = false\ngaps = 8\n\
        animations {\n enabled = true\n}\nocean {\n drift = 0\n camera_speed = 1\n}\n\
        rule {\n app_id = a\n output = A\n}\n";

    fn key(f: &mut Fixture, code: u32, state: KeyState) {
        f.state
            .process_input_event(InputEvent::<TestMouse>::Keyboard {
                event: TestKey(code, state),
            });
    }

    fn move_pointer_to(f: &mut Fixture, x: f64, y: f64) {
        let at = f.state.seat.get_pointer().unwrap().current_location();
        f.state
            .process_input_event(InputEvent::<TestMouse>::PointerMotion {
                event: TestMotion(x - at.x, y - at.y),
            });
    }

    fn button(f: &mut Fixture, state: ButtonState) {
        f.state
            .process_input_event(InputEvent::<TestMouse>::PointerButton {
                event: TestButton(BTN_LEFT, state),
            });
    }

    #[test]
    fn modifier_drag_pans_over_a_window_and_shift_hands_it_to_the_window() {
        if run_isolated_in(
            module_path!(),
            "modifier_drag_pans_over_a_window_and_shift_hands_it_to_the_window",
            &CONFIG.replace(
                "camera_animation_ms = 0",
                "camera_animation_ms = 0\n drift = 0",
            ),
            "modifier drag checked",
        ) {
            return;
        }
        let mut f = two_output_fixture();
        let surface = map(&mut f);
        let rect = world_rect(&f, &surface);
        let (x, y) = (
            f64::from(rect.loc.x + rect.size.w / 2),
            f64::from(rect.loc.y + rect.size.h / 2),
        );
        move_pointer_to(&mut f, x, y);
        assert!(
            f.state.window_under((x, y).into()).is_some(),
            "pointer is over the window"
        );

        // Super + left drag over the window pans the canvas, and the window stays put.
        let before = f.state.spatial.ocean.camera("A");
        key(&mut f, KEY_LEFTMETA, KeyState::Pressed);
        button(&mut f, ButtonState::Pressed);
        f.state
            .process_input_event(InputEvent::<TestMouse>::PointerMotion {
                event: TestMotion(60.0, 25.0),
            });
        button(&mut f, ButtonState::Released);
        let after = f.state.spatial.ocean.camera("A");
        assert!(
            (after.origin.x - (before.origin.x - 60.0)).abs() < 1e-6,
            "{before:?} -> {after:?}"
        );
        assert!((after.origin.y - (before.origin.y - 25.0)).abs() < 1e-6);
        assert_eq!(world_rect(&f, &surface), rect, "the pan moved the window");
        assert!(
            !f.state.has_active_animation(),
            "drift = 0 must stop dead on release"
        );

        // With Shift added the press is the window's: the camera stays still.
        let (x, y) = (x + 60.0, y + 25.0);
        move_pointer_to(&mut f, x, y);
        key(&mut f, KEY_LEFTSHIFT, KeyState::Pressed);
        button(&mut f, ButtonState::Pressed);
        f.state
            .process_input_event(InputEvent::<TestMouse>::PointerMotion {
                event: TestMotion(30.0, 0.0),
            });
        button(&mut f, ButtonState::Released);
        assert_eq!(f.state.spatial.ocean.camera("A"), after);
        key(&mut f, KEY_LEFTSHIFT, KeyState::Released);
        key(&mut f, KEY_LEFTMETA, KeyState::Released);

        // The key restores the old behaviour: left-drag moves the window.
        f.state.config.ocean.nav.modifier_drag_pans = false;
        key(&mut f, KEY_LEFTMETA, KeyState::Pressed);
        button(&mut f, ButtonState::Pressed);
        f.state
            .process_input_event(InputEvent::<TestMouse>::PointerMotion {
                event: TestMotion(40.0, 0.0),
            });
        button(&mut f, ButtonState::Released);
        assert_eq!(f.state.spatial.ocean.camera("A"), after, "pan is off");
        println!("modifier drag checked");
    }

    #[test]
    fn modifier_wheel_zoom_adds_up_and_keeps_the_pointer_point_fixed() {
        if run_isolated_in(
            module_path!(),
            "modifier_wheel_zoom_adds_up_and_keeps_the_pointer_point_fixed",
            SLOW,
            "wheel zoom checked",
        ) {
            return;
        }
        let mut f = two_output_fixture();
        map(&mut f);
        move_pointer_to(&mut f, 400.0, 300.0);
        let before = f.state.spatial.ocean.camera("A");
        let world = (before.origin.x + 400.0, before.origin.y + 300.0);
        key(&mut f, KEY_LEFTMETA, KeyState::Pressed);
        // Five notches in a burst, with the camera hardly started on the first.
        for _ in 0..5 {
            f.state
                .process_input_event(InputEvent::<TestMouse>::PointerAxis {
                    event: TestWheel(-1),
                });
        }
        let target = f.state.spatial.ocean.camera_target("A");
        assert!(
            (target.zoom - 1.2f64.powi(5)).abs() < 1e-9,
            "lost notches: {target:?}"
        );
        assert!(f.state.spatial.ocean.camera("A").zoom < target.zoom);
        let under = (
            target.origin.x + 400.0 / target.zoom,
            target.origin.y + 300.0 / target.zoom,
        );
        assert!((under.0 - world.0).abs() < 1e-6 && (under.1 - world.1).abs() < 1e-6);
        // Past the limits it clamps rather than running off.
        for _ in 0..40 {
            f.state
                .process_input_event(InputEvent::<TestMouse>::PointerAxis {
                    event: TestWheel(-1),
                });
        }
        assert_eq!(f.state.spatial.ocean.camera_target("A").zoom, 4.0);
        println!("wheel zoom checked");
    }

    #[test]
    fn scroll_pan_glides_on_release_unless_drift_is_zero() {
        if run_isolated_in(
            module_path!(),
            "scroll_pan_glides_on_release_unless_drift_is_zero",
            &SLOW.replace(" drift = 0\n", " drift = 0.5\n"),
            "scroll pan checked",
        ) {
            return;
        }
        let mut f = two_output_fixture();
        map(&mut f);
        // Two-finger scroll over empty canvas (the gap at the corner).
        move_pointer_to(&mut f, 2.0, 2.0);
        assert!(f.state.window_under((2.0, 2.0).into()).is_none());
        let start = f.state.spatial.ocean.camera("A").origin;
        for step in 0..8u32 {
            f.state.ocean_scroll_pan(
                "A",
                (0.0, -12.0),
                InputTime::from_millis(1000 + step * 8),
                false,
            );
        }
        let panned = f.state.spatial.ocean.camera("A").origin;
        // Scrolling down moves the view down by gain (1.5) times the amount.
        assert!(
            (panned.y - start.y - 8.0 * 12.0 * 1.5).abs() < 1e-6,
            "{start:?} -> {panned:?}"
        );
        assert!(
            !f.state.spatial.ocean.has_active_camera_motion(),
            "no glide while fingers move"
        );

        // Fingers lift: it keeps gliding the same way.
        f.state
            .ocean_scroll_pan("A", (0.0, 0.0), InputTime::from_millis(1064), true);
        assert!(f.state.spatial.ocean.has_active_camera_motion());
        std::thread::sleep(Duration::from_millis(30));
        let glided = f.state.spatial.ocean.camera("A").origin;
        assert!(glided.y > panned.y && (glided.x - panned.x).abs() < 1e-6);

        // A touchpad that sends no stop: the tick ends the pan after a pause.
        f.state.spatial.ocean.pan("A", 0.0, 0.0);
        assert!(!f.state.spatial.ocean.has_active_camera_motion());
        for step in 0..8u32 {
            f.state.ocean_scroll_pan(
                "A",
                (0.0, -12.0),
                InputTime::from_millis(2000 + step * 8),
                false,
            );
        }
        assert!(f.state.input.ocean_nav.active());
        std::thread::sleep(Duration::from_millis(80));
        assert!(f.state.has_active_animation());
        // The pause ended the pan. A flick that sat still for 80 ms is not a
        // flick any more, so it stops where it is instead of lurching.
        f.state.tick_ocean_navigation();
        assert!(
            !f.state.input.ocean_nav.active(),
            "idle scroll never released"
        );
        assert!(
            !f.state.spatial.ocean.has_active_camera_motion(),
            "a stale velocity glided"
        );

        // drift = 0 stops dead.
        f.state.config.ocean.nav.drift = 0.0;
        f.state.spatial.ocean.pan("A", 0.0, 0.0);
        for step in 0..8u32 {
            f.state.ocean_scroll_pan(
                "A",
                (0.0, -12.0),
                InputTime::from_millis(3000 + step * 8),
                false,
            );
        }
        f.state
            .ocean_scroll_pan("A", (0.0, 0.0), InputTime::from_millis(3064), true);
        assert!(!f.state.spatial.ocean.has_active_camera_motion());
        println!("scroll pan checked");
    }

    #[test]
    fn swipe_pans_anywhere_and_a_cancelled_swipe_does_not_glide() {
        if run_isolated_in(
            module_path!(),
            "swipe_pans_anywhere_and_a_cancelled_swipe_does_not_glide",
            &SLOW.replace(" drift = 0\n", " drift = 0.5\n"),
            "swipe pan checked",
        ) {
            return;
        }
        let mut f = two_output_fixture();
        let surface = map(&mut f);
        let rect = world_rect(&f, &surface);
        // Over a window, anywhere: the swipe is still the camera's.
        move_pointer_to(
            &mut f,
            f64::from(rect.loc.x + 50),
            f64::from(rect.loc.y + 50),
        );
        assert!(
            !f.state.ocean_swipe_begin(4),
            "only the configured finger count"
        );
        assert!(f.state.ocean_swipe_begin(3));
        let start = f.state.spatial.ocean.camera("A").origin;
        for step in 0..6u32 {
            f.state
                .ocean_swipe_update((10.0, 0.0).into(), InputTime::from_millis(500 + step * 8));
        }
        let panned = f.state.spatial.ocean.camera("A").origin;
        // Fingers moving right drag the canvas right: the camera goes left.
        assert!(
            (panned.x - (start.x - 6.0 * 10.0 * 1.5)).abs() < 1e-6,
            "{start:?} -> {panned:?}"
        );
        f.state.ocean_swipe_end(false);
        assert!(f.state.spatial.ocean.has_active_camera_motion());
        assert!(f.state.spatial.ocean.camera_target("A").origin.x < panned.x);

        f.state.spatial.ocean.pan("A", 0.0, 0.0);
        assert!(f.state.ocean_swipe_begin(3));
        for step in 0..6u32 {
            f.state
                .ocean_swipe_update((10.0, 0.0).into(), InputTime::from_millis(900 + step * 8));
        }
        f.state.ocean_swipe_end(true);
        assert!(!f.state.spatial.ocean.has_active_camera_motion());

        f.state.config.ocean.nav.swipe_pan_fingers = 0;
        assert!(!f.state.ocean_swipe_begin(3), "turned off");
        println!("swipe pan checked");
    }

    #[test]
    fn pinch_zooms_around_the_pointer_over_empty_canvas_only() {
        if run_isolated_in(
            module_path!(),
            "pinch_zooms_around_the_pointer_over_empty_canvas_only",
            SLOW,
            "pinch checked",
        ) {
            return;
        }
        let mut f = two_output_fixture();
        let surface = map(&mut f);
        let rect = world_rect(&f, &surface);
        // Over a window and no modifier: the window keeps the pinch.
        move_pointer_to(
            &mut f,
            f64::from(rect.loc.x + 50),
            f64::from(rect.loc.y + 50),
        );
        assert!(!f.state.ocean_pinch_begin());
        // Over empty canvas the camera takes it.
        move_pointer_to(&mut f, 3.0, 3.0);
        let before = f.state.spatial.ocean.camera("A");
        let world = (before.origin.x + 3.0, before.origin.y + 3.0);
        assert!(f.state.ocean_pinch_begin());
        f.state.ocean_pinch_update(1.5);
        f.state.ocean_pinch_update(2.0);
        let camera = f.state.spatial.ocean.camera("A");
        assert!(
            (camera.zoom - 2.0).abs() < 1e-9,
            "follows the fingers: {camera:?}"
        );
        assert!((camera.origin.x + 3.0 / camera.zoom - world.0).abs() < 1e-6);
        f.state.config.ocean.nav.pinch_zoom = false;
        assert!(!f.state.ocean_pinch_begin());
        println!("pinch checked");
    }

    fn finger(f: &mut Fixture, h: Option<f64>, v: Option<f64>, at_ms: u32) {
        f.state
            .process_input_event(InputEvent::<TestPad>::PointerAxis {
                event: FingerScroll { h, v, at_ms },
            });
    }

    #[test]
    fn a_touchpad_stop_with_an_absent_axis_ends_the_pan_and_stays_off_the_client() {
        if run_isolated_in(
            module_path!(),
            "a_touchpad_stop_with_an_absent_axis_ends_the_pan_and_stays_off_the_client",
            &SLOW.replace(" drift = 0\n", " drift = 0.5\n"),
            "scroll stop checked",
        ) {
            return;
        }
        let mut f = two_output_fixture();
        map(&mut f);
        move_pointer_to(&mut f, 2.0, 2.0);
        // libinput leaves the horizontal axis absent while only the vertical
        // one scrolled, and reports the lift as the present axis at zero.
        for step in 0..6u32 {
            finger(&mut f, None, Some(12.0), 1000 + step * 8);
        }
        assert!(f.state.input.ocean_nav.stop_owed);
        let at_lift = f.state.spatial.ocean.camera("A").origin;
        finger(&mut f, None, Some(0.0), 1048);
        assert!(!f.state.input.ocean_nav.stop_owed, "the stop was not taken");
        assert!(
            f.state.spatial.ocean.has_active_camera_motion(),
            "the glide did not start at the lift"
        );
        assert!(f.state.input.ocean_nav.scroll_pan.is_none());
        assert!((f.state.spatial.ocean.camera("A").origin.y - at_lift.y).abs() < 3.0);

        // A stop nobody panned for belongs to the client under the pointer.
        move_pointer_to(&mut f, 600.0, 450.0);
        finger(&mut f, Some(0.0), None, 2000);
        assert!(!f.state.input.ocean_nav.stop_owed);
        println!("scroll stop checked");
    }

    #[test]
    fn a_pause_before_the_lift_does_not_glide_and_a_late_stop_is_still_the_cameras() {
        if run_isolated_in(
            module_path!(),
            "a_pause_before_the_lift_does_not_glide_and_a_late_stop_is_still_the_cameras",
            &SLOW.replace(" drift = 0\n", " drift = 0.5\n"),
            "paused release checked",
        ) {
            return;
        }
        let mut f = two_output_fixture();
        map(&mut f);
        move_pointer_to(&mut f, 2.0, 2.0);
        for step in 0..6u32 {
            finger(&mut f, Some(0.0), Some(12.0), 1000 + step * 8);
        }
        // Held still for 300 ms, then lifted: no flick to carry on.
        finger(&mut f, Some(0.0), Some(0.0), 1340);
        assert!(!f.state.spatial.ocean.has_active_camera_motion());
        assert!(!f.state.input.ocean_nav.stop_owed);

        // The idle tick already ended a pan; the lift that follows is still
        // the camera's to swallow, and does not glide either.
        for step in 0..6u32 {
            finger(&mut f, Some(0.0), Some(12.0), 2000 + step * 8);
        }
        std::thread::sleep(Duration::from_millis(80));
        f.state.tick_ocean_navigation();
        assert!(f.state.input.ocean_nav.scroll_pan.is_none());
        assert!(f.state.input.ocean_nav.stop_owed);
        finger(&mut f, Some(0.0), Some(0.0), 2200);
        assert!(!f.state.input.ocean_nav.stop_owed);
        assert!(!f.state.spatial.ocean.has_active_camera_motion());

        // No glide at all when the session is locked under the release.
        for step in 0..6u32 {
            finger(&mut f, Some(0.0), Some(12.0), 3000 + step * 8);
        }
        f.state.session_lock = crate::state::SessionLock::Locked;
        f.state
            .ocean_scroll_pan("A", (0.0, 0.0), InputTime::from_millis(3048), true);
        assert!(!f.state.spatial.ocean.has_active_camera_motion());
        println!("paused release checked");
    }

    #[test]
    fn a_window_drag_across_outputs_keeps_the_camera_follow_it_had() {
        if run_isolated_in(
            module_path!(),
            "a_window_drag_across_outputs_keeps_the_camera_follow_it_had",
            CONFIG,
            "cross-output drag checked",
        ) {
            return;
        }
        let mut f = two_output_fixture();
        map(&mut f);
        let on_a = (600.0, 450.0).into();
        let on_b = (1800.0, 450.0).into();
        assert_eq!(f.state.ocean_drag_camera_delta(on_a), (0.0, 0.0));
        f.state.spatial.ocean.pan("A", 90.0, 40.0);
        assert_eq!(f.state.ocean_drag_camera_delta(on_a), (90.0, 40.0));
        // Crossing onto B keeps what A's camera did; the window must not
        // snap back by that much.
        assert_eq!(f.state.ocean_drag_camera_delta(on_b), (90.0, 40.0));
        f.state.spatial.ocean.pan("B", 10.0, 0.0);
        assert_eq!(f.state.ocean_drag_camera_delta(on_b), (100.0, 40.0));
        // Back on A, B's share is kept and A has not moved since.
        assert_eq!(f.state.ocean_drag_camera_delta(on_a), (100.0, 40.0));
        f.state.ocean_drag_end();
        assert_eq!(f.state.ocean_drag_camera_delta(on_a), (0.0, 0.0));
        println!("cross-output drag checked");
    }
}
