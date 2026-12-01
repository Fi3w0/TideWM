//! `input { numlock = true }` lights Num Lock when the seat keyboard is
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
