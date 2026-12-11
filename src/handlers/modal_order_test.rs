//! The order of input gates through the real `process_input_event` path:
//! session lock, then the compositor-owned modals (picker, overview, minimap
//! peek), then clients and keybinds. The precedence between the modals
//! themselves is pinned by the unit tests in `input/modal.rs`; these tests
//! pin where the modal intercept sits relative to the lock, to clients and to
//! the keybind table.

use super::{action, query, CONFIG as OVERVIEW_CONFIG};
use crate::handlers::pointer_fixture::{
    absolute_motions, count, run_isolated, Fixture, TestButton, TestKey, TestMotion, TestMouse,
    TestWheel, BTN_LEFT, RELATIVE_POINTER, WL_POINTER, WL_POINTER_AXIS, WL_POINTER_BUTTON,
};
use crate::state::SessionLock;
use smithay::backend::input::{ButtonState, InputEvent, KeyState};

const KEY_ESCAPE: u32 = 1;
const KEY_SUPER: u32 = 125;
const KEY_F9: u32 = 67;

/// The fixture window with the pointer inside it, and a client-visible
/// baseline: the one motion that brings the pointer in has been delivered.
fn pointer_in_window() -> Fixture {
    let (mut fixture, location) = Fixture::with_window();
    let start = fixture.state.seat.get_pointer().unwrap().current_location();
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(
                location.x as f64 + 300.0 - start.x,
                location.y as f64 + 200.0 - start.y,
            ),
        });
    fixture.dispatch();
    fixture
}

fn motion(fixture: &mut Fixture) {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(5.0, 3.0),
        });
}

fn wheel(fixture: &mut Fixture) {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerAxis {
            event: TestWheel(1),
        });
}

fn button(fixture: &mut Fixture, state: ButtonState) {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerButton {
            event: TestButton(BTN_LEFT, state),
        });
}

fn key(fixture: &mut Fixture, code: u32, state: KeyState) {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::Keyboard {
            event: TestKey(code, state),
        });
}

fn overview_is_open(fixture: &mut Fixture) -> bool {
    query(fixture)["open"] == true
}

fn open_overview_swallows_pointer_input_and_closing_returns_it() {
    let mut fixture = pointer_in_window();
    assert_eq!(action(&mut fixture, "overview-open")["ok"], true);
    assert!(overview_is_open(&mut fixture));
    fixture.dispatch();

    // Open: nothing reaches the client, whatever the event.
    motion(&mut fixture);
    wheel(&mut fixture);
    button(&mut fixture, ButtonState::Pressed);
    button(&mut fixture, ButtonState::Released);
    let events = fixture.dispatch();
    assert_eq!(count(&events, WL_POINTER, WL_POINTER_AXIS), 0, "{events:?}");
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_BUTTON),
        0,
        "{events:?}"
    );
    assert_eq!(count(&events, RELATIVE_POINTER, 0), 0, "{events:?}");
    assert!(absolute_motions(&events).is_empty(), "{events:?}");

    // Closed again: the same events are an ordinary client's.
    assert_eq!(action(&mut fixture, "overview-close")["ok"], true);
    fixture.state.has_active_animation();
    assert!(!overview_is_open(&mut fixture));
    fixture.dispatch();
    motion(&mut fixture);
    wheel(&mut fixture);
    button(&mut fixture, ButtonState::Pressed);
    button(&mut fixture, ButtonState::Released);
    let events = fixture.dispatch();
    assert_eq!(count(&events, WL_POINTER, WL_POINTER_AXIS), 1, "{events:?}");
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_BUTTON),
        2,
        "{events:?}"
    );
    assert_eq!(count(&events, RELATIVE_POINTER, 0), 1, "{events:?}");
}

#[test]
fn an_open_overview_takes_pointer_input_before_the_client() {
    if run_isolated(
        "TIDEWM_MODAL_ORDER_POINTER_CHILD",
        concat!(
            module_path!(),
            "::an_open_overview_takes_pointer_input_before_the_client"
        ),
        OVERVIEW_CONFIG,
    ) {
        return;
    }
    open_overview_swallows_pointer_input_and_closing_returns_it();
}

fn lock_gate_comes_before_the_overview_intercept() {
    let mut fixture = pointer_in_window();
    assert_eq!(action(&mut fixture, "overview-open")["ok"], true);
    fixture.dispatch();

    // Locked, but the overview has not been dropped yet (that happens on
    // the next animation tick): the lock gate decides first, so neither a
    // press nor a key reaches the overview.
    fixture.state.session_lock = SessionLock::Locked;
    button(&mut fixture, ButtonState::Pressed);
    assert!(
        fixture.state.input.suppressed_pointer_buttons.is_empty(),
        "a locked press must not be consumed by the overview"
    );
    button(&mut fixture, ButtonState::Released);
    key(&mut fixture, KEY_ESCAPE, KeyState::Pressed);
    key(&mut fixture, KEY_ESCAPE, KeyState::Released);
    assert!(
        fixture.state.live_overview.is_some(),
        "a locked Escape must not close the overview"
    );

    // Unlocked: the same press is the overview's and the same key closes it.
    fixture.state.session_lock = SessionLock::Unlocked;
    button(&mut fixture, ButtonState::Pressed);
    assert!(
        fixture
            .state
            .input
            .suppressed_pointer_buttons
            .contains(&BTN_LEFT),
        "an unlocked press goes to the overview and its release is swallowed"
    );
    button(&mut fixture, ButtonState::Released);
    fixture.state.has_active_animation();
    if overview_is_open(&mut fixture) {
        key(&mut fixture, KEY_ESCAPE, KeyState::Pressed);
        key(&mut fixture, KEY_ESCAPE, KeyState::Released);
        fixture.state.has_active_animation();
    }
    assert!(!overview_is_open(&mut fixture));
}

#[test]
fn the_session_lock_gate_comes_before_the_overview_intercept() {
    if run_isolated(
        "TIDEWM_MODAL_ORDER_LOCK_CHILD",
        concat!(
            module_path!(),
            "::the_session_lock_gate_comes_before_the_overview_intercept"
        ),
        OVERVIEW_CONFIG,
    ) {
        return;
    }
    lock_gate_comes_before_the_overview_intercept();
}

fn chords_reach_the_keybind_table_while_the_overview_is_open() {
    let mut fixture = pointer_in_window();
    assert_eq!(action(&mut fixture, "overview-open")["ok"], true);
    fixture.dispatch();
    // The overview takes plain keys, but a chord with Super is the keybind
    // table's: this one closes the overview from the table.
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    key(&mut fixture, KEY_F9, KeyState::Pressed);
    key(&mut fixture, KEY_F9, KeyState::Released);
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    fixture.state.has_active_animation();
    assert!(!overview_is_open(&mut fixture));
}

#[test]
fn a_chord_reaches_the_keybind_table_while_the_overview_is_open() {
    if run_isolated(
        "TIDEWM_MODAL_ORDER_CHORD_CHILD",
        concat!(
            module_path!(),
            "::a_chord_reaches_the_keybind_table_while_the_overview_is_open"
        ),
        &format!("{OVERVIEW_CONFIG}bind Super+F9 {{ overview-close }}\n"),
    ) {
        return;
    }
    chords_reach_the_keybind_table_while_the_overview_is_open();
}
