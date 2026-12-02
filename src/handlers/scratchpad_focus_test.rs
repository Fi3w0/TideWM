//! Showing a scratchpad hands keyboard focus to a window on it, and hiding
//! it again returns focus to the workspace underneath. Focus must never stay
//! on a window the switch just hid.
use super::engine_transition_test::{run_isolated_in, two_output_fixture};
use super::floating_placement_test::Fixture;
use crate::config::Action;
use smithay::{
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
    utils::SERIAL_COUNTER,
};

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

fn config(engine: &str) -> String {
    format!(
        "engine = {engine}\nwelcome_hint = false\nwater_effects = false\n\
         animations {{\n enabled = false\n}}\ndepth {{\n enabled = false\n}}\n\
         rule {{\n app_id = a\n output = A\n}}\nrule {{\n app_id = b\n output = A\n}}\n"
    )
}

fn scratchpad_toggle_moves_focus(engine: &str, test: &str) {
    if run_isolated_in(
        module_path!(),
        test,
        &config(engine),
        "scratchpad focus checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let a = map(&mut f, "a");
    let b = map(&mut f, "b");
    assert_eq!(f.state.focused_window_surface(), Some(b.clone()));

    f.state.run_action(Action::MoveToScratchpad(None));
    f.dispatch();
    assert_eq!(
        f.state.focused_window_surface(),
        Some(a.clone()),
        "moving b away leaves a focused"
    );

    f.state.run_action(Action::ToggleScratchpad(None));
    f.dispatch();
    assert_eq!(
        f.state.focused_window_surface(),
        Some(b.clone()),
        "showing the scratchpad must focus its window, not the hidden one"
    );

    f.state.run_action(Action::ToggleScratchpad(None));
    f.dispatch();
    assert_eq!(
        f.state.focused_window_surface(),
        Some(a),
        "hiding the scratchpad must return focus to the workspace underneath"
    );
    println!("scratchpad focus checked");
}

#[test]
fn classic_scratchpad_toggle_moves_focus() {
    scratchpad_toggle_moves_focus("classic", "classic_scratchpad_toggle_moves_focus");
}

#[test]
fn scroll_scratchpad_toggle_moves_focus() {
    scratchpad_toggle_moves_focus("scroll", "scroll_scratchpad_toggle_moves_focus");
}
