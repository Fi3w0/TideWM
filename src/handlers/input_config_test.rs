//! `input { numlock = true }` turns Num Lock on when the seat keyboard is
//! created.

use super::pointer_fixture::{run_isolated, Fixture};

#[test]
fn numlock_starts_enabled_when_configured() {
    if run_isolated(
        "TIDEWM_INPUT_CONFIG_NUMLOCK_CHILD",
        concat!(module_path!(), "::numlock_starts_enabled_when_configured"),
        "input {\n numlock = true\n}\nwelcome_hint = false\n",
    ) {
        return;
    }
    let (fixture, _) = Fixture::with_window();
    let keyboard = fixture.state.seat.get_keyboard().unwrap();
    assert!(keyboard.modifier_state().num_lock);
}

#[test]
fn numlock_stays_off_by_default() {
    if run_isolated(
        "TIDEWM_INPUT_CONFIG_NUMLOCK_DEFAULT_CHILD",
        concat!(module_path!(), "::numlock_stays_off_by_default"),
        "welcome_hint = false\n",
    ) {
        return;
    }
    let (fixture, _) = Fixture::with_window();
    let keyboard = fixture.state.seat.get_keyboard().unwrap();
    assert!(!keyboard.modifier_state().num_lock);
}

fn rewrite_config(contents: &str) {
    let dir = std::path::PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap());
    std::fs::write(dir.join("tidewm/config.wave"), contents).unwrap();
}

#[test]
fn config_reload_keeps_num_lock_the_user_has_on() {
    if run_isolated(
        "TIDEWM_INPUT_CONFIG_NUMLOCK_RELOAD_CHILD",
        concat!(
            module_path!(),
            "::config_reload_keeps_num_lock_the_user_has_on"
        ),
        "input {\n numlock = true\n}\nwelcome_hint = false\n",
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let keyboard = fixture.state.seat.get_keyboard().unwrap();
    assert!(keyboard.modifier_state().num_lock);

    // An unrelated edit still rebuilds the xkb state on reload.
    rewrite_config("input {\n numlock = true\n repeat_rate = 30\n}\nwelcome_hint = false\n");
    fixture.state.reload_config();
    assert!(keyboard.modifier_state().num_lock);

    // `numlock` is startup-only, so turning it off does not clear the lock.
    rewrite_config("input {\n numlock = false\n}\nwelcome_hint = false\n");
    fixture.state.reload_config();
    assert!(keyboard.modifier_state().num_lock);
}
