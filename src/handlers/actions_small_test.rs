//! State-level coverage for the small bindable actions added together in
//! this batch, on the real-protocol pointer fixture.

use super::pointer_fixture::{run_isolated, Fixture, SURFACE};
use crate::config::{Action, Direction};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";

/// Shrinks the fixture's only toplevel so centering has room to move it.
fn shrink_to_400x300(fixture: &mut Fixture) {
    fixture.request(SURFACE + 3, 2, &[400, 300], &[]); // wp_viewport.set_destination
    fixture.request(SURFACE, 6, &[], &[]); // wl_surface.commit
    fixture.dispatch();
}

#[test]
fn center_window_centers_the_focused_floater_and_leaves_a_tile_alone() {
    if run_isolated(
        "TIDEWM_ACTIONS_SMALL_CENTER_CHILD",
        concat!(
            module_path!(),
            "::center_window_centers_the_focused_floater_and_leaves_a_tile_alone"
        ),
        CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    shrink_to_400x300(&mut fixture);
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    let area = fixture.state.output_tiling_area(&output).unwrap();
    let window = fixture.state.space.elements().next().cloned().unwrap();

    fixture.state.run_action(Action::ToggleFloating);
    for _ in 0..4 {
        fixture
            .state
            .run_action(Action::MoveFloating(Direction::Right));
        fixture
            .state
            .run_action(Action::MoveFloating(Direction::Down));
    }
    let before = fixture.state.space.element_geometry(&window).unwrap();
    assert_eq!(before.size, (400, 300).into(), "the test window size");
    assert_ne!(before.loc, area.loc);

    fixture.state.run_action(Action::CenterWindow);
    let centered = fixture.state.space.element_geometry(&window).unwrap();
    assert_eq!(centered.size, before.size, "centering must not resize");
    assert!(
        ((centered.loc.x + centered.size.w / 2) - (area.loc.x + area.size.w / 2)).abs() <= 1,
        "{centered:?} should be centered in {area:?}"
    );
    assert!(
        ((centered.loc.y + centered.size.h / 2) - (area.loc.y + area.size.h / 2)).abs() <= 1,
        "{centered:?} should be centered in {area:?}"
    );

    // A tiled window has no free position to center: the action must leave
    // its placement untouched.
    let (mut fixture, _) = Fixture::with_window();
    let window = fixture.state.space.elements().next().cloned().unwrap();
    let before = fixture.state.space.element_geometry(&window).unwrap();
    fixture.state.run_action(Action::CenterWindow);
    assert_eq!(fixture.state.space.element_geometry(&window), Some(before));
}

#[test]
fn power_actions_set_every_output_without_toggling() {
    if run_isolated(
        "TIDEWM_ACTIONS_SMALL_POWER_CHILD",
        concat!(
            module_path!(),
            "::power_actions_set_every_output_without_toggling"
        ),
        CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    let power = |fixture: &Fixture| {
        fixture
            .state
            .wlr_output_power_management_state
            .is_on(&output)
    };
    assert!(power(&fixture));

    fixture.state.run_action(Action::PowerOffMonitors);
    assert!(!power(&fixture));
    // Explicit power is a target, not a toggle, so repeating it changes
    // nothing.
    fixture.state.run_action(Action::PowerOffMonitors);
    assert!(!power(&fixture));

    fixture.state.run_action(Action::PowerOnMonitors);
    assert!(power(&fixture));
    fixture.state.run_action(Action::PowerOnMonitors);
    assert!(power(&fixture));

    // `toggle-dpms` still flips the shared state it always did.
    fixture.state.run_action(Action::ToggleDpms);
    assert!(!power(&fixture));
    fixture.state.run_action(Action::ToggleDpms);
    assert!(power(&fixture));
}

#[test]
fn focus_workspace_previous_alternates_between_the_last_two_workspaces() {
    if run_isolated(
        "TIDEWM_ACTIONS_SMALL_WORKSPACE_CHILD",
        concat!(
            module_path!(),
            "::focus_workspace_previous_alternates_between_the_last_two_workspaces"
        ),
        CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    let name = output.name();
    let active = |fixture: &Fixture| {
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&name)
    };

    // No history yet: nothing to go back to.
    fixture.state.run_action(Action::FocusWorkspacePrevious);
    assert_eq!(active(&fixture), 1);

    fixture.state.switch_workspace_immediate(&output, 3);
    fixture.state.switch_workspace_immediate(&output, 5);
    assert_eq!(active(&fixture), 5);

    fixture.state.run_action(Action::FocusWorkspacePrevious);
    assert_eq!(active(&fixture), 3);
    // The switch recorded 5 as the new previous, so a second press
    // alternates instead of moving further back.
    fixture.state.run_action(Action::FocusWorkspacePrevious);
    assert_eq!(active(&fixture), 5);
}
