//! Live keyboard integration tests for long-press (hold) keybinds through
//! `process_input_event` and the calloop event loop.

use std::time::{Duration, Instant};

use smithay::backend::input::{InputEvent, KeyState};

use super::{action, OUTPUT};
use crate::handlers::pointer_fixture::{run_isolated, Fixture, TestKey, TestMouse};
use crate::state::SessionLock;

const KEY_SUPER: u32 = 125;
const KEY_F9: u32 = 67;
const KEY_F10: u32 = 68;

const HOLD_CONFIG: &str = "engine = classic\n\
welcome_hint = false\n\
water_effects = false\n\
gaps = 0\n\
animations {\n  enabled = false\n}\n\
input {\n  hold_delay = 150\n}\n\
bind Super+F9 { workspace:2 }\n\
bind Super+F9:hold { workspace:3 }\n\
bind Super+F10:hold { workspace:4 }\n";

fn key(fixture: &mut Fixture, code: u32, state: KeyState) {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::Keyboard {
            event: TestKey(code, state),
        });
}

fn active_workspace(fixture: &Fixture) -> u32 {
    fixture
        .state
        .spatial
        .workspaces
        .layout
        .active_workspace(OUTPUT)
}

fn dispatch_for(fixture: &mut Fixture, duration: Duration) {
    let deadline = Instant::now() + duration;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        fixture
            .event_loop
            .dispatch(
                Some(remaining.min(Duration::from_millis(10))),
                &mut fixture.state,
            )
            .unwrap();
    }
}

fn exercise_hold_binds() {
    let (mut fixture, _) = Fixture::with_window();
    fixture.dispatch();
    assert_eq!(active_workspace(&fixture), 1);

    // 1. Tap fires on early release; cancelled hold timer never fires later.
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    key(&mut fixture, KEY_F9, KeyState::Pressed);
    assert_eq!(active_workspace(&fixture), 1, "tap must wait for release");
    key(&mut fixture, KEY_F9, KeyState::Released);
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    assert_eq!(active_workspace(&fixture), 2, "tap should fire on release");
    dispatch_for(&mut fixture, Duration::from_millis(220));
    assert_eq!(
        active_workspace(&fixture),
        2,
        "hold timer must not fire after early release"
    );

    // 2. Hold fires once after the delay; later release does not fire tap.
    assert_eq!(action(&mut fixture, "workspace:1")["ok"], true);
    assert_eq!(active_workspace(&fixture), 1);
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    key(&mut fixture, KEY_F9, KeyState::Pressed);
    dispatch_for(&mut fixture, Duration::from_millis(220));
    assert_eq!(active_workspace(&fixture), 3, "hold should fire on timer");
    key(&mut fixture, KEY_F9, KeyState::Released);
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    assert_eq!(
        active_workspace(&fixture),
        3,
        "release after hold must not fire tap"
    );

    // 3. Hold-only short press does nothing.
    assert_eq!(action(&mut fixture, "workspace:1")["ok"], true);
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    key(&mut fixture, KEY_F10, KeyState::Pressed);
    key(&mut fixture, KEY_F10, KeyState::Released);
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    dispatch_for(&mut fixture, Duration::from_millis(220));
    assert_eq!(
        active_workspace(&fixture),
        1,
        "short press of hold-only bind must do nothing"
    );

    // 4. Releasing the modifier early cancels the hold (neither fires).
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    key(&mut fixture, KEY_F9, KeyState::Pressed);
    dispatch_for(&mut fixture, Duration::from_millis(30));
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    dispatch_for(&mut fixture, Duration::from_millis(220));
    assert_eq!(
        active_workspace(&fixture),
        1,
        "modifier release must cancel hold"
    );
    key(&mut fixture, KEY_F9, KeyState::Released);
    assert_eq!(
        active_workspace(&fixture),
        1,
        "trigger release after modifier cancellation must not fire tap"
    );

    // 5. Repeat press does not restart the timer or fire tap.
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    key(&mut fixture, KEY_F9, KeyState::Pressed);
    dispatch_for(&mut fixture, Duration::from_millis(60));
    key(&mut fixture, KEY_F9, KeyState::Pressed);
    assert_eq!(
        active_workspace(&fixture),
        1,
        "repeat press must not fire prematurely"
    );
    dispatch_for(&mut fixture, Duration::from_millis(130));
    assert_eq!(
        active_workspace(&fixture),
        3,
        "repeat press must not restart the hold timer"
    );
    key(&mut fixture, KEY_F9, KeyState::Released);
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    assert_eq!(active_workspace(&fixture), 3);

    // 6. Session lock mid-hold prevents firing (both hold and later release).
    assert_eq!(action(&mut fixture, "workspace:1")["ok"], true);
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    key(&mut fixture, KEY_F9, KeyState::Pressed);
    fixture.state.session_lock = SessionLock::Locked;
    dispatch_for(&mut fixture, Duration::from_millis(220));
    assert_eq!(
        active_workspace(&fixture),
        1,
        "locked session must prevent hold from firing"
    );
    fixture.state.session_lock = SessionLock::Unlocked;
    key(&mut fixture, KEY_F9, KeyState::Released);
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    assert_eq!(
        active_workspace(&fixture),
        1,
        "release after lock-cancelled hold must not fire tap"
    );
}

#[test]
fn hold_binds_follow_tap_hold_cancel_repeat_and_lock_rules() {
    if run_isolated(
        "TIDEWM_HOLD_BIND_CHILD",
        concat!(
            module_path!(),
            "::hold_binds_follow_tap_hold_cancel_repeat_and_lock_rules"
        ),
        HOLD_CONFIG,
    ) {
        return;
    }
    exercise_hold_binds();
}
