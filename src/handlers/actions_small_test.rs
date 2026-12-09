//! State-level coverage for the small bindable actions added together in
//! this batch, on the real-protocol pointer fixture.

use super::pointer_fixture::{
    run_isolated, Fixture, TestButton, TestKey, TestMotion, TestMouse, TestTouchDown, TestTouchUp,
    NEXT_ID, SURFACE,
};
use crate::config::{Action, Direction};
use smithay::{
    backend::input::{ButtonState, InputEvent, KeyState},
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
};
use std::{cell::RefCell, rc::Rc};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";

const SCROLL_CONFIG: &str = "engine = scroll\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";

/// A second output to the right of the fixture's `pointer-output`.
fn add_second_output(fixture: &mut Fixture) -> Output {
    let second = Output::new(
        "second-output".into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "test".into(),
            model: "test".into(),
            serial_number: "second-output".into(),
        },
    );
    second.change_current_state(
        Some(Mode {
            size: (1100, 700).into(),
            refresh: 60_000,
        }),
        None,
        Some(Scale::Integer(1)),
        Some((1000, 0).into()),
    );
    fixture.state.connect_output(&second, (1000, 0).into());
    fixture.state.retile();
    fixture.dispatch();
    second
}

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

    // Centering again finds the window already in place and must not map
    // it again: mapping raises the window and would repaint for nothing.
    fixture.state.take_redraw_requests();
    fixture.state.run_action(Action::CenterWindow);
    assert_eq!(
        fixture.state.space.element_geometry(&window),
        Some(centered)
    );
    let requests = fixture.state.take_redraw_requests();
    assert!(
        !requests.is_global() && !requests.includes(&output),
        "an already centered floater must not repaint"
    );

    // A tiled window has no free position to center: the action must leave
    // its placement untouched and request no frame. (`retile` would put a
    // lone tile back, so the redraw request is what shows the guard worked.)
    let (mut fixture, _) = Fixture::with_window();
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    let window = fixture.state.space.elements().next().cloned().unwrap();
    let before = fixture.state.space.element_geometry(&window).unwrap();
    fixture.state.take_redraw_requests();
    fixture.state.run_action(Action::CenterWindow);
    assert_eq!(fixture.state.space.element_geometry(&window), Some(before));
    let requests = fixture.state.take_redraw_requests();
    assert!(
        !requests.is_global() && !requests.includes(&output),
        "a tiled window must not be touched"
    );
}

#[test]
fn center_window_uses_the_owning_output_of_a_scroll_floater() {
    if run_isolated(
        "TIDEWM_ACTIONS_SMALL_CENTER_SCROLL_CHILD",
        concat!(
            module_path!(),
            "::center_window_uses_the_owning_output_of_a_scroll_floater"
        ),
        SCROLL_CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    shrink_to_400x300(&mut fixture);
    let first = fixture.state.space.outputs().next().cloned().unwrap();
    let second = add_second_output(&mut fixture);
    let window = fixture.state.space.elements().next().cloned().unwrap();
    fixture.state.run_action(Action::ToggleFloating);

    // Park the floater mostly over the neighbor while it still belongs to
    // the first output, as a strip-anchored floater can after a scroll.
    fixture
        .state
        .space
        .map_element(window.clone(), (900, 100), false);
    let surface = window.toplevel().unwrap().wl_surface().clone();
    let tag = fixture
        .state
        .spatial
        .workspaces
        .floating_workspace
        .get_mut(&surface)
        .expect("a floated Scroll window carries a floating tag");
    assert_eq!(tag.output, first.name());
    tag.rect.loc = (900, 100).into();
    assert_eq!(
        fixture.state.output_for_window(&window),
        Some(second.clone()),
        "the geometry lookup alone would pick the neighbor"
    );

    fixture.state.run_action(Action::CenterWindow);
    let area = fixture.state.output_tiling_area(&first).unwrap();
    let centered = fixture.state.space.element_geometry(&window).unwrap();
    assert_eq!(centered.size, (400, 300).into());
    assert!(
        ((centered.loc.x + centered.size.w / 2) - (area.loc.x + area.size.w / 2)).abs() <= 1,
        "{centered:?} should be centered in the owner's {area:?}"
    );
    assert!(
        ((centered.loc.y + centered.size.h / 2) - (area.loc.y + area.size.h / 2)).abs() <= 1,
        "{centered:?} should be centered in the owner's {area:?}"
    );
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
fn power_actions_touch_only_outputs_that_need_a_transition() {
    if run_isolated(
        "TIDEWM_ACTIONS_SMALL_POWER_HOOK_CHILD",
        concat!(
            module_path!(),
            "::power_actions_touch_only_outputs_that_need_a_transition"
        ),
        CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let first = fixture.state.space.outputs().next().cloned().unwrap();
    let second = add_second_output(&mut fixture);
    // Mixed start: the first output is on, the second already off.
    fixture
        .state
        .wlr_output_power_management_state
        .set(&second, false);
    let calls: Rc<RefCell<Vec<(String, bool)>>> = Rc::default();
    let log = calls.clone();
    fixture.state.set_output_power = Some(Box::new(move |output, on| {
        log.borrow_mut().push((output.name(), on));
        true
    }));
    let take = || std::mem::take(&mut *calls.borrow_mut());

    fixture.state.run_action(Action::PowerOffMonitors);
    assert_eq!(take(), vec![(first.name(), false)]);
    fixture.state.run_action(Action::PowerOffMonitors);
    assert_eq!(take(), vec![], "a repeat must not reach the backend");

    fixture.state.run_action(Action::PowerOnMonitors);
    let mut on = take();
    on.sort();
    assert_eq!(on, vec![(first.name(), true), (second.name(), true)]);
    fixture.state.run_action(Action::PowerOnMonitors);
    assert_eq!(take(), vec![], "a repeat must not reach the backend");
}

#[test]
fn dpms_input_wakes_action_blanks_and_consumes_the_wake_key() {
    if run_isolated(
        "TIDEWM_DPMS_WAKE_INPUT_CHILD",
        concat!(
            module_path!(),
            "::dpms_input_wakes_action_blanks_and_consumes_the_wake_key"
        ),
        CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let first = fixture.state.space.outputs().next().cloned().unwrap();
    let second = add_second_output(&mut fixture);
    fixture
        .state
        .wlr_output_power_management_state
        .set(&second, false);
    fixture.state.run_action(Action::PowerOffMonitors);

    let keyboard = fixture.state.seat.get_keyboard().unwrap();
    let send_key = |fixture: &mut Fixture, state| {
        fixture
            .state
            .process_input_event(InputEvent::<TestMouse>::Keyboard {
                event: TestKey(29, state), // Left Ctrl
            });
    };
    send_key(&mut fixture, KeyState::Pressed);
    assert!(keyboard.pressed_keys().is_empty());
    let power = &fixture.state.wlr_output_power_management_state;
    assert!(power.is_on(&first));
    assert!(!power.is_on(&second));
    send_key(&mut fixture, KeyState::Released);
    send_key(&mut fixture, KeyState::Pressed);
    assert_eq!(keyboard.pressed_keys().len(), 1);
    send_key(&mut fixture, KeyState::Released);

    fixture.state.run_action(Action::ToggleDpms);
    let pointer = fixture.state.seat.get_pointer().unwrap();
    let before = pointer.current_location();
    // Releases from whatever triggered DPMS off must not immediately wake.
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerButton {
            event: TestButton(0x110, ButtonState::Released),
        });
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::TouchUp { event: TestTouchUp });
    assert!(!fixture
        .state
        .wlr_output_power_management_state
        .is_on(&first));

    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(5.0, 0.0),
        });
    assert_ne!(pointer.current_location(), before);
    assert!(fixture
        .state
        .wlr_output_power_management_state
        .is_on(&first));

    // Button press and touch down wake and continue normal dispatch.
    fixture.state.run_action(Action::PowerOffMonitors);
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerButton {
            event: TestButton(0x110, ButtonState::Pressed),
        });
    assert!(fixture
        .state
        .wlr_output_power_management_state
        .is_on(&first));
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerButton {
            event: TestButton(0x110, ButtonState::Released),
        });

    fixture.state.run_action(Action::PowerOffMonitors);
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::TouchDown {
            event: TestTouchDown(10.0, 10.0),
        });
    assert!(fixture
        .state
        .wlr_output_power_management_state
        .is_on(&first));

    // Disabling `dpms_wake_on_input` keeps monitors off and delivers the key.
    fixture.state.config.dpms_wake_on_input = false;
    fixture.state.run_action(Action::PowerOffMonitors);
    send_key(&mut fixture, KeyState::Pressed);
    assert!(!fixture
        .state
        .wlr_output_power_management_state
        .is_on(&first));
    assert_eq!(keyboard.pressed_keys().len(), 1);
    send_key(&mut fixture, KeyState::Released);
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

#[test]
fn focus_workspace_previous_without_history_leaves_the_step_output_alone() {
    if run_isolated(
        "TIDEWM_ACTIONS_SMALL_WORKSPACE_OUTPUT_CHILD",
        concat!(
            module_path!(),
            "::focus_workspace_previous_without_history_leaves_the_step_output_alone"
        ),
        CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let second = add_second_output(&mut fixture);
    fixture.state.spatial.workspaces.workspace_step_output = Some(second.name());

    // Nothing to go back to: the press must not retarget later steps at the
    // focused window's output.
    fixture.state.run_action(Action::FocusWorkspacePrevious);
    assert_eq!(
        fixture.state.spatial.workspaces.workspace_step_output,
        Some(second.name())
    );
}

#[test]
fn focus_workspace_previous_twice_before_the_switch_runs_cancels_it() {
    if run_isolated(
        "TIDEWM_ACTIONS_SMALL_WORKSPACE_PENDING_CHILD",
        concat!(
            module_path!(),
            "::focus_workspace_previous_twice_before_the_switch_runs_cancels_it"
        ),
        CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    let name = output.name();
    fixture.state.switch_workspace_immediate(&output, 3);
    fixture.state.switch_workspace_immediate(&output, 5);
    // A deferred switch, as the workspace animation does on a real session.
    fixture.state.config.animations.enabled = true;
    fixture.state.config.animations.workspace.enabled = true;

    fixture.state.run_action(Action::FocusWorkspacePrevious);
    assert_eq!(
        fixture
            .state
            .render
            .motion
            .pending_workspace_transitions
            .get(&name),
        Some(&3)
    );
    // The second press asks for the way back before a frame ran: it must
    // cancel the pending switch, not queue the same target again.
    fixture.state.run_action(Action::FocusWorkspacePrevious);
    assert!(!fixture
        .state
        .render
        .motion
        .pending_workspace_transitions
        .contains_key(&name));
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&name),
        5
    );
}

/// Maps another toplevel on the fixture's client and returns its surface.
/// `index` is the nth window added: each takes five client object ids.
fn add_window(fixture: &mut Fixture, index: u32) -> WlSurface {
    let surface = NEXT_ID + 5 * index;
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
    let b = add_window(&mut fixture, 0);

    // Focus `a` with `b` one step back in the history.
    fixture.state.activate_toplevel(&b);
    fixture.state.activate_toplevel(&a);
    assert_eq!(fixture.state.focused_window_surface(), Some(a.clone()));

    fixture.state.run_action(Action::FocusWindowPrevious);
    assert_eq!(fixture.state.focused_window_surface(), Some(b.clone()));
    // Activation moved `b` to the front, so the next press alternates.
    fixture.state.run_action(Action::FocusWindowPrevious);
    assert_eq!(fixture.state.focused_window_surface(), Some(a));
}

#[test]
fn focus_window_previous_follows_cycle_focus_handoffs() {
    if run_isolated(
        "TIDEWM_ACTIONS_SMALL_WINDOW_CYCLE_CHILD",
        concat!(
            module_path!(),
            "::focus_window_previous_follows_cycle_focus_handoffs"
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
    let b = add_window(&mut fixture, 0);
    let c = add_window(&mut fixture, 1);
    for surface in [&a, &b, &c] {
        fixture.state.activate_toplevel(surface);
    }
    // `cycle-focus` walks the frozen history C -> B -> A.
    fixture.state.run_action(Action::CycleFocus);
    assert_eq!(fixture.state.focused_window_surface(), Some(b.clone()));
    fixture.state.run_action(Action::CycleFocus);
    assert_eq!(fixture.state.focused_window_surface(), Some(a.clone()));

    // Focus came to `a` from `b`, not from the front of the frozen history.
    fixture.state.run_action(Action::FocusWindowPrevious);
    assert_eq!(fixture.state.focused_window_surface(), Some(b));
    fixture.state.run_action(Action::FocusWindowPrevious);
    assert_eq!(fixture.state.focused_window_surface(), Some(a));
}

#[test]
fn focus_window_previous_reveals_a_window_on_a_hidden_workspace() {
    if run_isolated(
        "TIDEWM_ACTIONS_SMALL_WINDOW_HIDDEN_CHILD",
        concat!(
            module_path!(),
            "::focus_window_previous_reveals_a_window_on_a_hidden_workspace"
        ),
        CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    let name = output.name();
    let a = fixture
        .state
        .space
        .elements()
        .next()
        .and_then(|window| window.toplevel())
        .map(|toplevel| toplevel.wl_surface().clone())
        .unwrap();
    // `b` opens on workspace 2 while `a` stays behind on workspace 1.
    fixture.state.switch_workspace_immediate(&output, 2);
    let b = add_window(&mut fixture, 0);
    fixture.state.activate_toplevel(&b);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&name),
        2
    );
    assert_eq!(fixture.state.focused_window_surface(), Some(b));

    fixture.state.run_action(Action::FocusWindowPrevious);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&name),
        1
    );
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

#[test]
fn global_shortcut_keys_activate_on_press_and_deactivate_on_release() {
    use crate::tide_core::global_shortcuts::{
        PortalRequest, PortalSignal, ShortcutReport, ShortcutRequest,
    };
    const SHORTCUT_CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\nbind Super+F10 { \"global-shortcut:test.app:wave\" }\n";
    if run_isolated(
        "TIDEWM_GLOBAL_SHORTCUT_KEYS_CHILD",
        concat!(
            module_path!(),
            "::global_shortcut_keys_activate_on_press_and_deactivate_on_release"
        ),
        SHORTCUT_CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    fixture
        .state
        .handle_global_shortcuts_request(PortalRequest::CreateSession {
            session: "/session/1".into(),
            owner: ":1.5".into(),
            app_id: "test.app".into(),
            reply,
        });
    answer.recv().unwrap().unwrap();
    let request = |id: &str, trigger: Option<&str>| ShortcutRequest {
        id: id.into(),
        description: id.into(),
        preferred_trigger: trigger.map(str::to_string),
    };
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    fixture
        .state
        .handle_global_shortcuts_request(PortalRequest::Bind {
            session: "/session/1".into(),
            owner: ":1.5".into(),
            shortcuts: vec![
                request("ptt", Some("LOGO+F9")),
                request("wave", Some("LOGO+F9")),
            ],
            reply,
        });
    let reports = answer.recv().unwrap().unwrap();
    let report = |id: &str, trigger: &str| ShortcutReport {
        id: id.into(),
        description: id.into(),
        trigger_description: trigger.into(),
    };
    assert_eq!(
        reports,
        vec![report("ptt", "Super+F9"), report("wave", "Super+F10")]
    );

    let key = |fixture: &mut Fixture, code, state| {
        fixture
            .state
            .process_input_event(InputEvent::<TestMouse>::Keyboard {
                event: TestKey(code, state),
            });
    };
    const SUPER: u32 = 125;
    const F9: u32 = 67;
    const F10: u32 = 68;
    for code in [F9, F10] {
        key(&mut fixture, SUPER, KeyState::Pressed);
        key(&mut fixture, code, KeyState::Pressed);
        key(&mut fixture, SUPER, KeyState::Released);
        // The trigger key's release ends the shortcut even after the
        // modifier went up first.
        key(&mut fixture, code, KeyState::Released);
    }
    // A plain F9 is not the trigger.
    key(&mut fixture, F9, KeyState::Pressed);
    key(&mut fixture, F9, KeyState::Released);

    let ids: Vec<(bool, String)> = fixture
        .state
        .global_shortcuts
        .sent
        .iter()
        .map(|signal| match signal {
            PortalSignal::Activated(activation, time) => {
                assert_eq!(*time, 4);
                (true, activation.shortcut_id.clone())
            }
            PortalSignal::Deactivated(activation, _) => (false, activation.shortcut_id.clone()),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(
        ids,
        [
            (true, "ptt".to_string()),
            (false, "ptt".to_string()),
            (true, "wave".to_string()),
            (false, "wave".to_string()),
        ]
    );

    // IPC fires a tap; an unknown target is an error.
    let reply = crate::ipc::test_response(
        &mut fixture.state,
        r#"{"request":"action","action":"global-shortcut:test.app:ptt"}"#,
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(fixture.state.global_shortcuts.sent.len(), 6);
    let reply = crate::ipc::test_response(
        &mut fixture.state,
        r#"{"request":"action","action":"global-shortcut:test.app:missing"}"#,
    );
    assert_eq!(reply["ok"], false, "{reply}");
    let listing =
        crate::ipc::test_response(&mut fixture.state, r#"{"request":"global-shortcuts"}"#);
    assert_eq!(listing["data"][0]["shortcuts"][1]["source"], "wave");
}
