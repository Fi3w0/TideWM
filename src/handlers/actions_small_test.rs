//! State-level coverage for the small bindable actions added together in
//! this batch, on the real-protocol pointer fixture.

use super::pointer_fixture::{run_isolated, Fixture, NEXT_ID, SURFACE};
use crate::config::{Action, Direction};
use smithay::reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource};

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

/// Maps a second toplevel on the fixture's client and returns its surface.
fn add_window(fixture: &mut Fixture) -> WlSurface {
    let surface = NEXT_ID;
    fixture.request(3, 0, &[surface], &[]); // wl_compositor.create_surface
    fixture.request(4, 2, &[surface + 1, surface], &[]); // get_xdg_surface
    fixture.request(surface + 1, 1, &[surface + 2], &[]); // get_toplevel
    fixture.request(6, 1, &[surface + 3, surface], &[]); // get_viewport
    fixture.request(surface, 6, &[], &[]); // initial commit
    let serial = fixture
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            (object == surface + 1 && opcode == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .unwrap();
    fixture.request(surface + 1, 4, &[serial], &[]); // ack_configure
    fixture.request(surface + 3, 2, &[400, 300], &[]); // set_destination
    fixture.request(5, 1, &[surface + 4, u32::MAX, 0, 0, u32::MAX], &[]); // buffer
    fixture.request(surface, 1, &[surface + 4, 0, 0], &[]); // attach
    fixture.request(surface, 6, &[], &[]); // commit
    fixture.dispatch();
    fixture
        .state
        .space
        .elements()
        .find_map(|window| {
            window
                .toplevel()
                .map(|toplevel| toplevel.wl_surface().clone())
                .filter(|candidate| candidate.id().protocol_id() == surface)
        })
        .unwrap()
}

#[test]
fn focus_window_previous_returns_to_the_last_focused_window() {
    if run_isolated(
        "TIDEWM_ACTIONS_SMALL_WINDOW_CHILD",
        concat!(
            module_path!(),
            "::focus_window_previous_returns_to_the_last_focused_window"
        ),
        CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let a = fixture
        .state
        .space
        .elements()
        .next()
        .and_then(|window| window.toplevel())
        .map(|toplevel| toplevel.wl_surface().clone())
        .unwrap();
    let b = add_window(&mut fixture);

    // Focus `a` with `b` one step back in the history.
    fixture.state.input.focus_history = vec![b.clone(), a.clone()];
    fixture.state.activate_toplevel(&a);
    assert_eq!(fixture.state.focused_window_surface(), Some(a.clone()));
    assert_eq!(fixture.state.input.focus_history.first(), Some(&a));

    fixture.state.run_action(Action::FocusWindowPrevious);
    assert_eq!(fixture.state.focused_window_surface(), Some(b.clone()));
    // Activation moved `b` to the front, so the next press alternates.
    fixture.state.run_action(Action::FocusWindowPrevious);
    assert_eq!(fixture.state.focused_window_surface(), Some(a));
}

#[test]
fn previous_window_selection_skips_the_focus_and_dead_entries() {
    use crate::tide_core::state::previous_in_history;

    assert_eq!(previous_in_history::<u8>(&[], None, |_| true), None);
    assert_eq!(previous_in_history(&[1], Some(&1), |_| true), None);
    assert_eq!(previous_in_history(&[1, 2], Some(&1), |_| true), Some(2));
    assert_eq!(previous_in_history(&[2, 1], None, |_| true), Some(2));
    assert_eq!(
        previous_in_history(&[1, 2, 3], Some(&1), |entry| *entry != 2),
        Some(3)
    );
}
