//! Key and wheel bind flags through `process_input_event` and the calloop
//! event loop: `:release`, `:locked`, `:cooldown=<ms>`, `:repeat`, wheel binds.

use std::time::{Duration, Instant};

use smithay::backend::input::{InputEvent, KeyState};

use super::{action, OUTPUT};
use crate::handlers::pointer_fixture::{run_isolated, Fixture, TestKey, TestMouse, TestWheel};
use crate::state::SessionLock;

const KEY_SUPER: u32 = 125;
const KEY_ALT: u32 = 56;
const KEY_F5: u32 = 63;
const KEY_F6: u32 = 64;
const KEY_F7: u32 = 65;
const KEY_F8: u32 = 66;
const KEY_F9: u32 = 67;
const KEY_F10: u32 = 68;

const CONFIG: &str = "engine = classic\n\
welcome_hint = false\n\
water_effects = false\n\
gaps = 0\n\
animations {\n  enabled = false\n}\n\
input {\n  repeat_delay = 80\n  repeat_rate = 50\n}\n\
bind Super+F5:release { workspace:2 }\n\
bind Alt_L:release { workspace:4 }\n\
bind Super+F6:cooldown=300 { workspace-down }\n\
bind Super+F7:locked { workspace-down }\n\
bind Super+F8 { workspace-down }\n\
bind Super+F9:repeat { workspace-down }\n\
bind Super+F10:release:locked { workspace-down }\n\
bind Super+WheelUp { workspace-up }\n\
bind Super+WheelDown:cooldown=300 { workspace-down }\n";

fn key(fixture: &mut Fixture, code: u32, state: KeyState) {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::Keyboard {
            event: TestKey(code, state),
        });
}

fn tap(fixture: &mut Fixture, code: u32) {
    key(fixture, code, KeyState::Pressed);
    key(fixture, code, KeyState::Released);
}

fn wheel(fixture: &mut Fixture, notches: i32) {
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerAxis {
            event: TestWheel(notches),
        });
}

fn workspace(fixture: &Fixture) -> u32 {
    fixture
        .state
        .spatial
        .workspaces
        .layout
        .active_workspace(OUTPUT)
}

fn reset(fixture: &mut Fixture) {
    assert_eq!(action(fixture, "workspace:1")["ok"], true);
    assert_eq!(workspace(fixture), 1);
}

fn dispatch_for(fixture: &mut Fixture, duration: Duration) {
    let deadline = Instant::now() + duration;
    while let Some(remaining) = deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
    {
        fixture
            .event_loop
            .dispatch(
                Some(remaining.min(Duration::from_millis(10))),
                &mut fixture.state,
            )
            .unwrap();
    }
}

fn exercise() {
    let (mut fixture, _) = Fixture::with_window();
    fixture.dispatch();
    assert_eq!(workspace(&fixture), 1);

    // Release bind: nothing on press, fires when the key comes up, even when
    // the modifier went first.
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    key(&mut fixture, KEY_F5, KeyState::Pressed);
    assert_eq!(workspace(&fixture), 1, "a release bind must wait");
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    assert_eq!(workspace(&fixture), 1);
    key(&mut fixture, KEY_F5, KeyState::Released);
    assert_eq!(workspace(&fixture), 2, "fires on the key release");
    // A second release without a press does nothing.
    reset(&mut fixture);
    key(&mut fixture, KEY_F5, KeyState::Released);
    assert_eq!(workspace(&fixture), 1);
    // Without its modifier the combo is not armed.
    tap(&mut fixture, KEY_F5);
    assert_eq!(workspace(&fixture), 1, "F5 alone is not Super+F5");

    // A modifier key as the trigger: Alt_L alone, fires when Alt comes up.
    key(&mut fixture, KEY_ALT, KeyState::Pressed);
    assert_eq!(workspace(&fixture), 1);
    key(&mut fixture, KEY_ALT, KeyState::Released);
    assert_eq!(workspace(&fixture), 4, "Alt release commits");
    reset(&mut fixture);
    // Shift held before Alt (Shift+Alt+Tab) still commits on the Alt release.
    key(&mut fixture, 42, KeyState::Pressed);
    key(&mut fixture, KEY_ALT, KeyState::Pressed);
    key(&mut fixture, KEY_ALT, KeyState::Released);
    key(&mut fixture, 42, KeyState::Released);
    assert_eq!(
        workspace(&fixture),
        4,
        "extra modifier still arms a bare Alt_L"
    );
    reset(&mut fixture);

    // Cooldown: a burst fires once, a later press fires again.
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    for _ in 0..4 {
        tap(&mut fixture, KEY_F6);
    }
    assert_eq!(workspace(&fixture), 2, "cooldown allows one of the burst");
    dispatch_for(&mut fixture, Duration::from_millis(350));
    tap(&mut fixture, KEY_F6);
    assert_eq!(workspace(&fixture), 3, "fires again after the cooldown");
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    reset(&mut fixture);

    // Locked: only a bind with `:locked` fires while the session is locked.
    fixture.state.session_lock = SessionLock::Locked;
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    tap(&mut fixture, KEY_F8);
    assert_eq!(workspace(&fixture), 1, "a plain bind stays off when locked");
    tap(&mut fixture, KEY_F7);
    assert_eq!(workspace(&fixture), 2, ":locked bind fires when locked");
    // A locked release bind arms and fires while locked too.
    tap(&mut fixture, KEY_F10);
    assert_eq!(workspace(&fixture), 3, ":release:locked fires when locked");
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    fixture.state.session_lock = SessionLock::Unlocked;
    reset(&mut fixture);
    // Unlocked, the locked bind works as an ordinary one.
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    tap(&mut fixture, KEY_F7);
    assert_eq!(workspace(&fixture), 2);
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    reset(&mut fixture);

    // Repeat: held key fires again after the delay, at the rate, until release.
    key(&mut fixture, KEY_F9, KeyState::Pressed);
    assert_eq!(workspace(&fixture), 1, "F9 alone is not Super+F9");
    key(&mut fixture, KEY_F9, KeyState::Released);
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    key(&mut fixture, KEY_F9, KeyState::Pressed);
    let first = workspace(&fixture);
    assert_eq!(first, 2);
    dispatch_for(&mut fixture, Duration::from_millis(60));
    assert_eq!(workspace(&fixture), first, "no repeat before the delay");
    dispatch_for(&mut fixture, Duration::from_millis(200));
    let held = workspace(&fixture);
    assert!(held >= first + 3, "repeat fired {} times", held - first);
    key(&mut fixture, KEY_F9, KeyState::Released);
    dispatch_for(&mut fixture, Duration::from_millis(100));
    let stopped = workspace(&fixture);
    dispatch_for(&mut fixture, Duration::from_millis(100));
    assert_eq!(workspace(&fixture), stopped, "release stops the repeat");
    // Letting go of the modifier first also stops it.
    reset(&mut fixture);
    key(&mut fixture, KEY_F9, KeyState::Pressed);
    dispatch_for(&mut fixture, Duration::from_millis(150));
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    let at_release = workspace(&fixture);
    dispatch_for(&mut fixture, Duration::from_millis(150));
    assert_eq!(
        workspace(&fixture),
        at_release,
        "modifier release stops repeat"
    );
    key(&mut fixture, KEY_F9, KeyState::Released);
    reset(&mut fixture);

    // Wheel binds: consumed with the modifier held, ignored without it.
    assert_eq!(action(&mut fixture, "workspace:2")["ok"], true);
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    wheel(&mut fixture, -1);
    assert_eq!(workspace(&fixture), 1, "Super+WheelUp goes up");
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    wheel(&mut fixture, 1);
    assert_eq!(workspace(&fixture), 1, "no modifier, no bind");
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    for _ in 0..3 {
        wheel(&mut fixture, 1);
    }
    assert_eq!(workspace(&fixture), 2, "wheel cooldown limits the burst");
    dispatch_for(&mut fixture, Duration::from_millis(350));
    wheel(&mut fixture, 1);
    assert_eq!(workspace(&fixture), 3);
    // Not `:locked`: the lock screen keeps its scrolling.
    fixture.state.session_lock = SessionLock::Locked;
    dispatch_for(&mut fixture, Duration::from_millis(350));
    wheel(&mut fixture, 1);
    wheel(&mut fixture, -1);
    assert_eq!(workspace(&fixture), 3, "wheel binds are off when locked");
    fixture.state.session_lock = SessionLock::Unlocked;
    key(&mut fixture, KEY_SUPER, KeyState::Released);
}

#[test]
fn key_and_wheel_flags_follow_release_cooldown_locked_and_repeat_rules() {
    if run_isolated(
        "TIDEWM_BIND_FLAGS_CHILD",
        concat!(
            module_path!(),
            "::key_and_wheel_flags_follow_release_cooldown_locked_and_repeat_rules"
        ),
        CONFIG,
    ) {
        return;
    }
    exercise();
}

const HOLD_CONFIG: &str = "engine = classic\n\
welcome_hint = false\n\
water_effects = false\n\
gaps = 0\n\
animations {\n  enabled = false\n}\n\
input {\n  hold_delay = 150\n}\n\
bind Super+F5:hold { workspace:3 }\n\
bind Super+F5:release { workspace:2 }\n\
bind Super+F6:cooldown=400 { workspace-down }\n\
bind Super+F6:hold { workspace:5 }\n";

fn exercise_hold_beside_release() {
    let (mut fixture, _) = Fixture::with_window();
    fixture.dispatch();

    // A hold bind and a release bind on one combo: a quick tap fires the
    // release bind (the hold handler must not keep it from running).
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    tap(&mut fixture, KEY_F5);
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    assert_eq!(
        workspace(&fixture),
        2,
        "release bind fires beside a hold bind"
    );
    dispatch_for(&mut fixture, Duration::from_millis(220));
    assert_eq!(workspace(&fixture), 2, "the cancelled hold stays quiet");

    // Nothing stays armed: a plain F5 afterwards does nothing.
    reset(&mut fixture);
    tap(&mut fixture, KEY_F5);
    assert_eq!(
        workspace(&fixture),
        1,
        "a stale armed release must not fire"
    );

    // After a hold fires, its release is not left armed either.
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    key(&mut fixture, KEY_F5, KeyState::Pressed);
    dispatch_for(&mut fixture, Duration::from_millis(220));
    assert_eq!(workspace(&fixture), 3, "the hold fires");
    key(&mut fixture, KEY_F5, KeyState::Released);
    key(&mut fixture, KEY_SUPER, KeyState::Released);
    reset(&mut fixture);
    tap(&mut fixture, KEY_F5);
    assert_eq!(workspace(&fixture), 1, "no armed release is left behind");

    // A tap deferred by a hold sibling keeps its cooldown.
    key(&mut fixture, KEY_SUPER, KeyState::Pressed);
    for _ in 0..3 {
        tap(&mut fixture, KEY_F6);
    }
    assert_eq!(workspace(&fixture), 2, "the cooldown limits deferred taps");
    dispatch_for(&mut fixture, Duration::from_millis(450));
    tap(&mut fixture, KEY_F6);
    assert_eq!(workspace(&fixture), 3, "fires again after the cooldown");
    key(&mut fixture, KEY_SUPER, KeyState::Released);
}

#[test]
fn a_release_bind_runs_beside_a_hold_bind_and_a_deferred_tap_keeps_its_cooldown() {
    if run_isolated(
        "TIDEWM_BIND_FLAGS_HOLD_CHILD",
        concat!(
            module_path!(),
            "::a_release_bind_runs_beside_a_hold_bind_and_a_deferred_tap_keeps_its_cooldown"
        ),
        HOLD_CONFIG,
    ) {
        return;
    }
    exercise_hold_beside_release();
}
