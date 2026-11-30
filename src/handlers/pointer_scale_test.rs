//! xwayland-satellite copies a surface's `wp_fractional_scale` preferred
//! scale onto the pointer when the pointer enters, and scales every later
//! motion by that copy. When the preferred scale changes while the pointer
//! stays inside (a window that first got another output's scale, or an
//! output whose scale changed), the X11 client keeps receiving coordinates
//! at the old scale and clicks land in the wrong place until it is entered
//! again. TideWM therefore re-enters the surface on such a change, once.

use super::pointer_fixture::{
    absolute_motions, count, run_isolated, string, Fixture, TestMotion, TestMouse, TestWheel,
    NEXT_ID, SURFACE, WL_POINTER, WL_POINTER_AXIS,
};
use smithay::{
    backend::input::InputEvent,
    output::Scale,
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    utils::{Logical, Point},
};

const WL_POINTER_ENTER: u16 = 0;
const WL_POINTER_LEAVE: u16 = 1;
const PREFERRED_SCALE: u16 = 0;

/// Binds wp_fractional_scale_manager_v1 and asks for the window's scale, as
/// xwayland-satellite does for every X11 window. Returns the
/// `wp_fractional_scale_v1` id and the events of that dispatch.
fn bind_fractional_scale(fixture: &mut Fixture) -> (u32, Vec<(u32, u16, Vec<u8>)>) {
    let registry = NEXT_ID;
    let manager = NEXT_ID + 1;
    let fractional = NEXT_ID + 2;
    fixture.request(1, 1, &[registry], &[]);
    let name = fixture
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            if object != registry || opcode != 0 {
                return None;
            }
            let length = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
            (body[8..8 + length - 1] == *b"wp_fractional_scale_manager_v1")
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("wp_fractional_scale_manager_v1 is advertised");
    let mut tail = string("wp_fractional_scale_manager_v1");
    tail.extend_from_slice(&1u32.to_ne_bytes());
    tail.extend_from_slice(&manager.to_ne_bytes());
    fixture.request(registry, 0, &[name], &tail);
    fixture.request(manager, 1, &[fractional, SURFACE], &[]);
    (fractional, fixture.dispatch())
}

/// Brings the pointer into the window with real motion (it may already have
/// entered when the window mapped under it).
fn move_pointer_inside(fixture: &mut Fixture, location: Point<i32, Logical>) {
    let start = fixture.state.seat.get_pointer().unwrap().current_location();
    let target = (location.x as f64 + 300.0, location.y as f64 + 200.0);
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(target.0 - start.x, target.1 - start.y),
        });
    let entered = fixture.dispatch();
    // The client hears the new position either as a motion or, when this
    // is its first contact with the window, as an enter.
    assert_eq!(
        absolute_motions(&entered).len() + count(&entered, WL_POINTER, WL_POINTER_ENTER),
        1,
        "{entered:?}"
    );
}

/// Exactly one leave, then one enter.
fn assert_reentered_once(events: &[(u32, u16, Vec<u8>)]) {
    assert_eq!(count(events, WL_POINTER, WL_POINTER_LEAVE), 1, "{events:?}");
    assert_eq!(count(events, WL_POINTER, WL_POINTER_ENTER), 1, "{events:?}");
    let leave = events
        .iter()
        .position(|(object, opcode, _)| (*object, *opcode) == (WL_POINTER, WL_POINTER_LEAVE))
        .unwrap();
    let enter = events
        .iter()
        .position(|(object, opcode, _)| (*object, *opcode) == (WL_POINTER, WL_POINTER_ENTER))
        .unwrap();
    assert!(leave < enter, "{events:?}");
}

/// Once re-entered, wheel steps add no leave, enter or motion again.
fn assert_wheel_sends_no_reenter(fixture: &mut Fixture) {
    let mut events = Vec::new();
    for notch in [1, -1] {
        fixture
            .state
            .process_input_event(InputEvent::<TestMouse>::PointerAxis {
                event: TestWheel(notch),
            });
        events.extend(fixture.dispatch());
    }
    assert_eq!(count(&events, WL_POINTER, WL_POINTER_AXIS), 2, "{events:?}");
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_ENTER),
        0,
        "{events:?}"
    );
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_LEAVE),
        0,
        "{events:?}"
    );
    assert!(absolute_motions(&events).is_empty(), "{events:?}");
}

/// Marks the fixture's Wayland client as xwayland-satellite using the same
/// peer-PID check the compositor uses at runtime.
fn mark_as_satellite(fixture: &mut Fixture) {
    let window = fixture.state.space.elements().next().unwrap().clone();
    let surface = window.toplevel().unwrap().wl_surface().clone();
    let pid = fixture
        .state
        .client_pid(&surface)
        .expect("test client has peer credentials");
    fixture.state.xwayland_satellite_pid = Some(pid);
    assert!(fixture.state.is_xwayland_surface(&surface));
}

fn scale_change_reenters_the_pointer_surface() {
    let (mut fixture, location) = Fixture::with_window();
    mark_as_satellite(&mut fixture);
    let (fractional, _) = bind_fractional_scale(&mut fixture);
    move_pointer_inside(&mut fixture, location);

    // The output's scale changes under a still pointer.
    let output = fixture.state.space.outputs().next().unwrap().clone();
    output.change_current_state(None, None, Some(Scale::Fractional(1.25)), None);
    let window = fixture.state.space.elements().next().unwrap().clone();
    fixture.state.set_window_fractional_scale(&window, &output);
    let events = fixture.dispatch();
    let preferred: Vec<u32> = events
        .iter()
        .filter(|(object, opcode, _)| (*object, *opcode) == (fractional, PREFERRED_SCALE))
        .map(|(_, _, body)| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        .collect();
    assert_eq!(preferred, vec![150], "{events:?}");
    assert_reentered_once(&events);
    assert_wheel_sends_no_reenter(&mut fixture);
}

/// The first preferred scale arrives while the pointer is already on the
/// window: satellite copied its default scale at the enter.
fn first_scale_reenters_the_pointer_surface() {
    let (mut fixture, location) = Fixture::with_window();
    mark_as_satellite(&mut fixture);
    move_pointer_inside(&mut fixture, location);
    let (fractional, events) = bind_fractional_scale(&mut fixture);
    assert_eq!(count(&events, fractional, PREFERRED_SCALE), 1, "{events:?}");
    assert_reentered_once(&events);
    assert_wheel_sends_no_reenter(&mut fixture);
}

/// The window under a still pointer goes fullscreen. A windowed/fullscreen
/// toggle is what fixes a stale satellite pointer scale, by entering again.
fn fullscreen_reenters_the_pointer_surface() {
    let (mut fixture, location) = Fixture::with_window();
    mark_as_satellite(&mut fixture);
    bind_fractional_scale(&mut fixture);
    move_pointer_inside(&mut fixture, location);

    // xdg_toplevel.set_fullscreen(null), then ack and commit the configure.
    fixture.request(SURFACE + 2, 11, &[0], &[]);
    let mut events = fixture.dispatch();
    let serial = events
        .iter()
        .rev()
        .find_map(|(object, opcode, body)| {
            (*object == SURFACE + 1 && *opcode == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("the fullscreen request is configured");
    fixture.request(SURFACE + 1, 4, &[serial], &[]);
    fixture.request(SURFACE, 6, &[], &[]);
    events.extend(fixture.dispatch());
    let window = fixture.state.space.elements().next().unwrap().clone();
    let fullscreen = window.toplevel().unwrap().with_committed_state(|state| {
        state.is_some_and(|state| state.states.contains(xdg_toplevel::State::Fullscreen))
    });
    assert!(fullscreen, "{events:?}");
    assert_reentered_once(&events);

    // Later commits of the same state re-enter nothing.
    fixture.request(SURFACE, 6, &[], &[]);
    let events = fixture.dispatch();
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_LEAVE),
        0,
        "{events:?}"
    );
    assert_wheel_sends_no_reenter(&mut fixture);
}

/// Native Wayland clients handle scale, resize and fullscreen without an
/// extra leave/enter pair, even while xwayland-satellite is running.
fn native_client_gets_no_reenter_on_scale_resize_or_fullscreen() {
    let (mut fixture, location) = Fixture::with_window();
    let window = fixture.state.space.elements().next().unwrap().clone();
    let surface = window.toplevel().unwrap().wl_surface().clone();
    let pid = fixture
        .state
        .client_pid(&surface)
        .expect("test client has peer credentials");
    fixture.state.xwayland_satellite_pid = Some(if pid == i32::MAX { 1 } else { pid + 1 });
    assert!(!fixture.state.is_xwayland_surface(&surface));

    move_pointer_inside(&mut fixture, location);

    // Binding wp_fractional_scale sends preferred_scale but no leave/enter.
    let (fractional, events) = bind_fractional_scale(&mut fixture);
    assert_eq!(count(&events, fractional, PREFERRED_SCALE), 1, "{events:?}");
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_LEAVE),
        0,
        "{events:?}"
    );
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_ENTER),
        0,
        "{events:?}"
    );

    // Resizing the window sends no leave/enter.
    fixture.request(SURFACE + 3, 2, &[700, 400], &[]);
    fixture.request(SURFACE, 6, &[], &[]);
    let events = fixture.dispatch();
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_LEAVE),
        0,
        "{events:?}"
    );
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_ENTER),
        0,
        "{events:?}"
    );

    // Going fullscreen sends no leave/enter.
    fixture.request(SURFACE + 2, 11, &[0], &[]);
    let mut events = fixture.dispatch();
    let serial = events
        .iter()
        .rev()
        .find_map(|(object, opcode, body)| {
            (*object == SURFACE + 1 && *opcode == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("the fullscreen request is configured");
    fixture.request(SURFACE + 1, 4, &[serial], &[]);
    fixture.request(SURFACE, 6, &[], &[]);
    events.extend(fixture.dispatch());
    let fullscreen = window.toplevel().unwrap().with_committed_state(|state| {
        state.is_some_and(|state| state.states.contains(xdg_toplevel::State::Fullscreen))
    });
    assert!(fullscreen, "{events:?}");
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_LEAVE),
        0,
        "{events:?}"
    );
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_ENTER),
        0,
        "{events:?}"
    );

    // Output scale change sends preferred_scale but no leave/enter.
    let output = fixture.state.space.outputs().next().unwrap().clone();
    output.change_current_state(None, None, Some(Scale::Fractional(1.25)), None);
    fixture.state.set_window_fractional_scale(&window, &output);
    let events = fixture.dispatch();
    assert_eq!(count(&events, fractional, PREFERRED_SCALE), 1, "{events:?}");
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_LEAVE),
        0,
        "{events:?}"
    );
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_ENTER),
        0,
        "{events:?}"
    );

    // Subsequent motion inside the surface also triggers no leave/enter.
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(1.0, 0.0),
        });
    let events = fixture.dispatch();
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_LEAVE),
        0,
        "{events:?}"
    );
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_ENTER),
        0,
        "{events:?}"
    );
}

#[test]
fn scroll_scale_change_reenters_the_pointer_surface() {
    if run_isolated(
        "TIDEWM_POINTER_SCALE_SCROLL_CHILD",
        concat!(module_path!(), "::scroll_scale_change_reenters_the_pointer_surface"),
        "engine = scroll\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nscroll {\n tile_proportion = 1.0\n}\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    scale_change_reenters_the_pointer_surface();
}

#[test]
fn classic_scale_change_reenters_the_pointer_surface() {
    if run_isolated(
        "TIDEWM_POINTER_SCALE_CLASSIC_CHILD",
        concat!(module_path!(), "::classic_scale_change_reenters_the_pointer_surface"),
        "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    scale_change_reenters_the_pointer_surface();
}

#[test]
fn scroll_first_scale_reenters_the_pointer_surface() {
    if run_isolated(
        "TIDEWM_POINTER_FIRST_SCROLL_CHILD",
        concat!(module_path!(), "::scroll_first_scale_reenters_the_pointer_surface"),
        "engine = scroll\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nscroll {\n tile_proportion = 1.0\n}\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    first_scale_reenters_the_pointer_surface();
}

#[test]
fn classic_first_scale_reenters_the_pointer_surface() {
    if run_isolated(
        "TIDEWM_POINTER_FIRST_CLASSIC_CHILD",
        concat!(module_path!(), "::classic_first_scale_reenters_the_pointer_surface"),
        "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    first_scale_reenters_the_pointer_surface();
}

#[test]
fn scroll_fullscreen_reenters_the_pointer_surface() {
    if run_isolated(
        "TIDEWM_POINTER_FULLSCREEN_SCROLL_CHILD",
        concat!(module_path!(), "::scroll_fullscreen_reenters_the_pointer_surface"),
        "engine = scroll\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nscroll {\n tile_proportion = 1.0\n}\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    fullscreen_reenters_the_pointer_surface();
}

#[test]
fn classic_fullscreen_reenters_the_pointer_surface() {
    if run_isolated(
        "TIDEWM_POINTER_FULLSCREEN_CLASSIC_CHILD",
        concat!(module_path!(), "::classic_fullscreen_reenters_the_pointer_surface"),
        "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    fullscreen_reenters_the_pointer_surface();
}

#[test]
fn native_client_gets_no_pointer_reenter() {
    if run_isolated(
        "TIDEWM_POINTER_NATIVE_CLASSIC_CHILD",
        concat!(module_path!(), "::native_client_gets_no_pointer_reenter"),
        "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    native_client_gets_no_reenter_on_scale_resize_or_fullscreen();
}
