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
use smithay::{backend::input::InputEvent, output::Scale};

const WL_POINTER_ENTER: u16 = 0;
const WL_POINTER_LEAVE: u16 = 1;
const PREFERRED_SCALE: u16 = 0;

fn scale_change_reenters_the_pointer_surface() {
    let (mut fixture, location) = Fixture::with_window();

    // Bind wp_fractional_scale_manager_v1 and ask for the window's scale,
    // as xwayland-satellite does for every X11 window.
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
    fixture.dispatch();

    // Bring the pointer into the window with real motion (it may already
    // have entered when the window mapped under it).
    let start = fixture.state.seat.get_pointer().unwrap().current_location();
    let target = (location.x as f64 + 300.0, location.y as f64 + 200.0);
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(target.0 - start.x, target.1 - start.y),
        });
    let entered = fixture.dispatch();
    assert_eq!(absolute_motions(&entered).len(), 1, "{entered:?}");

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
    let leave = events
        .iter()
        .position(|(object, opcode, _)| (*object, *opcode) == (WL_POINTER, WL_POINTER_LEAVE))
        .expect("the client is left so it can be entered at the new scale");
    let enter = events
        .iter()
        .position(|(object, opcode, _)| (*object, *opcode) == (WL_POINTER, WL_POINTER_ENTER))
        .expect("and entered again");
    assert!(leave < enter, "{events:?}");

    // Once re-entered, wheel steps add no leave, enter or motion again.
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
