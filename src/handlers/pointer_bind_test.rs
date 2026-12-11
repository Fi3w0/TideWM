//! Pointer-button binds over a real client: `Super+BTN_MIDDLE` and friends
//! are consumed and fire on click, drag or release; every other button still
//! reaches the client; a lock, a modal or a pointer constraint cancels them.

use smithay::backend::input::{ButtonState, InputEvent, InputTime, KeyState};
use smithay::{input::pointer::MotionEvent, utils::SERIAL_COUNTER};

use super::action;
use crate::handlers::pointer_fixture::{
    count, run_isolated, Fixture, TestButton, TestKey, TestMotion, TestMouse, POINTER_CONSTRAINTS,
    SURFACE, WL_POINTER, WL_POINTER_BUTTON,
};
use crate::state::SessionLock;

const KEY_SUPER: u32 = 125;
const BTN_MIDDLE: u32 = 0x112;
const BTN_SIDE: u32 = 0x113;
const BTN_EXTRA: u32 = 0x114;
const BTN_FORWARD: u32 = 0x115;
const LOCKED_POINTER: u32 = crate::handlers::pointer_fixture::NEXT_ID;

const CONFIG: &str = "engine = classic\n\
welcome_hint = false\n\
water_effects = false\n\
gaps = 0\n\
animations {\n  enabled = false\n}\n\
overview {\n  live = true\n}\n\
mode a {\n  bind h { exit-mode }\n}\n\
mode b {\n  bind h { exit-mode }\n}\n\
mode c {\n  bind h { exit-mode }\n}\n\
bind Super+BTN_MIDDLE { mode:a }\n\
bind Super+BTN_SIDE:drag { mode:b }\n\
bind Super+BTN_SIDE:release { mode:c }\n\
bind Super+BTN_FORWARD:drag { begin-move }\n";

fn key(fixture: &mut Fixture, state: KeyState) {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::Keyboard {
            event: TestKey(KEY_SUPER, state),
        });
}

fn button(fixture: &mut Fixture, code: u32, state: ButtonState) -> usize {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerButton {
            event: TestButton(code, state),
        });
    count(&fixture.dispatch(), WL_POINTER, WL_POINTER_BUTTON)
}

fn motion(fixture: &mut Fixture, dx: f64, dy: f64) {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(dx, dy),
        });
    fixture.dispatch();
}

fn click(fixture: &mut Fixture, code: u32) -> usize {
    button(fixture, code, ButtonState::Pressed) + button(fixture, code, ButtonState::Released)
}

fn mode(fixture: &Fixture) -> Option<&str> {
    fixture.state.input.active_mode.as_deref()
}

fn reset(fixture: &mut Fixture) {
    assert_eq!(action(fixture, "exit-mode")["ok"], true);
}

/// Parks the pointer inside the window so clients see button events.
fn park(fixture: &mut Fixture, x: f64, y: f64) {
    let parked = (x, y).into();
    let under = fixture.state.surface_under(parked);
    assert!(under.is_some(), "no surface under the parked pointer");
    let pointer = fixture.state.seat.get_pointer().unwrap();
    pointer.motion(
        &mut fixture.state,
        under,
        &MotionEvent {
            location: parked,
            serial: SERIAL_COUNTER.next_serial(),
            time: InputTime::from_millis(1),
        },
    );
    pointer.frame(&mut fixture.state);
    fixture.dispatch();
}

fn exercise() {
    let (mut fixture, location) = Fixture::with_window();
    park(
        &mut fixture,
        f64::from(location.x) + 300.0,
        f64::from(location.y) + 300.0,
    );

    // Unbound buttons behave as before: plain middle click and a modifier
    // with a button nothing binds both reach the client.
    assert_eq!(click(&mut fixture, BTN_MIDDLE), 2);
    key(&mut fixture, KeyState::Pressed);
    assert_eq!(click(&mut fixture, BTN_EXTRA), 2, "unbound button passes");
    assert_eq!(mode(&fixture), None);

    // A bound click is consumed and fires on release, not on press.
    assert_eq!(button(&mut fixture, BTN_MIDDLE, ButtonState::Pressed), 0);
    assert_eq!(mode(&fixture), None, "click waits for the release");
    assert_eq!(button(&mut fixture, BTN_MIDDLE, ButtonState::Released), 0);
    assert_eq!(mode(&fixture), Some("a"));
    reset(&mut fixture);

    // Moving past the threshold turns the click into nothing.
    button(&mut fixture, BTN_MIDDLE, ButtonState::Pressed);
    motion(&mut fixture, 30.0, 0.0);
    assert_eq!(button(&mut fixture, BTN_MIDDLE, ButtonState::Released), 0);
    assert_eq!(mode(&fixture), None, "a dragged click must not fire");
    motion(&mut fixture, -30.0, 0.0);

    // :drag fires once when the threshold is crossed, :release on release.
    button(&mut fixture, BTN_SIDE, ButtonState::Pressed);
    motion(&mut fixture, 3.0, 0.0);
    assert_eq!(mode(&fixture), None, "inside the threshold");
    motion(&mut fixture, 20.0, 0.0);
    assert_eq!(mode(&fixture), Some("b"));
    reset(&mut fixture);
    motion(&mut fixture, 20.0, 0.0);
    assert_eq!(mode(&fixture), None, "drag fires once per press");
    assert_eq!(button(&mut fixture, BTN_SIDE, ButtonState::Released), 0);
    assert_eq!(mode(&fixture), Some("c"), "release fires after a drag");
    reset(&mut fixture);
    motion(&mut fixture, -43.0, 0.0);

    // A lock that arrives mid-press cancels the bind and swallows the release.
    button(&mut fixture, BTN_MIDDLE, ButtonState::Pressed);
    fixture.state.session_lock = SessionLock::Locked;
    fixture.state.end_input_sequences();
    fixture.state.session_lock = SessionLock::Unlocked;
    assert_eq!(button(&mut fixture, BTN_MIDDLE, ButtonState::Released), 0);
    assert_eq!(mode(&fixture), None, "a lock cancels the pending click");
    assert_eq!(click(&mut fixture, BTN_EXTRA), 2, "clean state afterwards");

    // A compositor modal (the overview) cancels it too.
    button(&mut fixture, BTN_MIDDLE, ButtonState::Pressed);
    assert_eq!(action(&mut fixture, "overview-open")["ok"], true);
    motion(&mut fixture, 5.0, 0.0);
    assert_eq!(action(&mut fixture, "overview-close")["ok"], true);
    assert_eq!(button(&mut fixture, BTN_MIDDLE, ButtonState::Released), 0);
    assert_eq!(mode(&fixture), None, "the overview cancels the bind");
    key(&mut fixture, KeyState::Released);
    assert_eq!(click(&mut fixture, BTN_MIDDLE), 2, "plain click is back");

    // :drag begin-move starts the interactive move grab and the release ends it.
    assert_eq!(action(&mut fixture, "toggle-floating")["ok"], true);
    fixture.dispatch();
    let window = fixture.state.space.elements().next().cloned().unwrap();
    let before = fixture.state.space.element_location(&window).unwrap();
    key(&mut fixture, KeyState::Pressed);
    let pointer = fixture.state.seat.get_pointer().unwrap();
    assert_eq!(button(&mut fixture, BTN_FORWARD, ButtonState::Pressed), 0);
    assert!(!pointer.is_grabbed(), "no grab before the drag threshold");
    motion(&mut fixture, 20.0, 0.0);
    assert!(pointer.is_grabbed(), "the drag starts the move grab");
    motion(&mut fixture, 10.0, 0.0);
    let moved = fixture.state.space.element_location(&window).unwrap();
    assert_eq!(moved.x - before.x, 10, "the grab moves the window");
    assert_eq!(button(&mut fixture, BTN_FORWARD, ButtonState::Released), 0);
    assert!(!pointer.is_grabbed(), "the release ends the grab");
    key(&mut fixture, KeyState::Released);

    // A locked pointer (a game) gets every button, bound or not.
    let surface = SURFACE;
    fixture.request(
        POINTER_CONSTRAINTS,
        1,
        &[LOCKED_POINTER, surface, WL_POINTER, 0, 2],
        &[],
    );
    let events = fixture.dispatch();
    assert!(
        events
            .iter()
            .any(|(object, opcode, _)| (*object, *opcode) == (LOCKED_POINTER, 0)),
        "the pointer lock never became active: {events:?}"
    );
    key(&mut fixture, KeyState::Pressed);
    assert_eq!(
        click(&mut fixture, BTN_MIDDLE),
        2,
        "locked pointer is unaffected"
    );
    assert_eq!(mode(&fixture), None);
    key(&mut fixture, KeyState::Released);
}

#[test]
fn pointer_binds_click_drag_release_and_cancel() {
    if run_isolated(
        "TIDEWM_POINTER_BIND_CHILD",
        concat!(
            module_path!(),
            "::pointer_binds_click_drag_release_and_cancel"
        ),
        CONFIG,
    ) {
        return;
    }
    exercise();
}

/// A held bind acts on the window the press landed on, not on whatever is
/// under the pointer when a fast drag crosses the threshold.
fn exercise_press_origin() {
    let (mut fixture, _) = Fixture::with_window();
    assert_eq!(action(&mut fixture, "toggle-floating")["ok"], true);
    fixture.dispatch();
    let window = fixture.state.space.elements().next().cloned().unwrap();
    // Slide the window half off the output so its right half is empty
    // space the pointer can jump into.
    fixture
        .state
        .space
        .map_element(window.clone(), (-500, 0), false);
    park(&mut fixture, 400.0, 300.0);
    key(&mut fixture, KeyState::Pressed);
    let pointer = fixture.state.seat.get_pointer().unwrap();
    assert_eq!(button(&mut fixture, BTN_FORWARD, ButtonState::Pressed), 0);
    motion(&mut fixture, 200.0, 0.0);
    assert!(
        fixture
            .state
            .window_under(pointer.current_location())
            .is_none(),
        "the pointer left the window"
    );
    assert!(pointer.is_grabbed(), "the press origin picks the window");
    assert_eq!(button(&mut fixture, BTN_FORWARD, ButtonState::Released), 0);
    key(&mut fixture, KeyState::Released);
}

#[test]
fn pointer_bind_drag_grabs_the_window_under_the_press() {
    if run_isolated(
        "TIDEWM_POINTER_BIND_CHILD",
        concat!(
            module_path!(),
            "::pointer_bind_drag_grabs_the_window_under_the_press"
        ),
        CONFIG,
    ) {
        return;
    }
    exercise_press_origin();
}

/// A reload or a lost host focus drops the held bind: its release neither
/// fires the click nor reaches the client.
fn exercise_reload_and_focus_loss() {
    let (mut fixture, location) = Fixture::with_window();
    park(
        &mut fixture,
        f64::from(location.x) + 300.0,
        f64::from(location.y) + 300.0,
    );
    key(&mut fixture, KeyState::Pressed);

    assert_eq!(button(&mut fixture, BTN_MIDDLE, ButtonState::Pressed), 0);
    fixture.state.reload_config();
    assert_eq!(button(&mut fixture, BTN_MIDDLE, ButtonState::Released), 0);
    assert_eq!(mode(&fixture), None, "a reload cancels the held bind");

    assert_eq!(button(&mut fixture, BTN_MIDDLE, ButtonState::Pressed), 0);
    fixture.state.input_host_focus_lost();
    assert_eq!(button(&mut fixture, BTN_MIDDLE, ButtonState::Released), 0);
    assert_eq!(
        mode(&fixture),
        None,
        "losing host focus cancels the held bind"
    );

    assert_eq!(click(&mut fixture, BTN_EXTRA), 2, "clean state afterwards");
    key(&mut fixture, KeyState::Released);
}

#[test]
fn pointer_bind_is_cancelled_by_reload_and_host_focus_loss() {
    if run_isolated(
        "TIDEWM_POINTER_BIND_CHILD",
        concat!(
            module_path!(),
            "::pointer_bind_is_cancelled_by_reload_and_host_focus_loss"
        ),
        CONFIG,
    ) {
        return;
    }
    exercise_reload_and_focus_loss();
}
