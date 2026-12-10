//! The window dispatchers with arguments (`move-window-to`,
//! `resize-window-to`, `kill-window`/`signal-window`, urgency), the monitor
//! step actions and `move-to-workspace-follow`, on the real-protocol
//! fixture. IPC answers are checked through the same `action` request
//! `tidectl` sends.

use super::pointer_fixture::{run_isolated, Fixture, SURFACE};
use crate::{
    config::{Action, MonitorStep, WorkspaceRef},
    ipc::test_response,
};
use smithay::{
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";

fn ipc(fixture: &mut Fixture, action: &str) -> serde_json::Value {
    test_response(
        &mut fixture.state,
        &serde_json::json!({ "request": "action", "action": action }).to_string(),
    )
}

fn ipc_error(fixture: &mut Fixture, action: &str) -> String {
    let reply = ipc(fixture, action);
    assert_eq!(reply["ok"], false, "{action}: {reply}");
    reply["error"].as_str().unwrap().to_string()
}

fn first_surface(fixture: &Fixture) -> WlSurface {
    fixture
        .state
        .space
        .elements()
        .next()
        .and_then(|window| window.toplevel())
        .map(|toplevel| toplevel.wl_surface().clone())
        .unwrap()
}

/// Shrinks the fixture's toplevel and floats it.
fn floating_window(fixture: &mut Fixture) -> WlSurface {
    fixture.request(SURFACE + 3, 2, &[400, 300], &[]);
    fixture.request(SURFACE, 6, &[], &[]);
    fixture.dispatch();
    fixture.state.run_action(Action::ToggleFloating);
    first_surface(fixture)
}

fn add_window(fixture: &mut Fixture, index: u32) -> WlSurface {
    super::workspace_actions_test::add_window_with_app_id(fixture, index, None)
}

fn add_output(fixture: &mut Fixture, name: &str, x: i32) -> Output {
    let output = Output::new(
        name.into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "test".into(),
            model: "test".into(),
            serial_number: name.into(),
        },
    );
    output.change_current_state(
        Some(Mode {
            size: (800, 500).into(),
            refresh: 60_000,
        }),
        None,
        Some(Scale::Integer(1)),
        Some((x, 0).into()),
    );
    fixture.state.connect_output(&output, (x, 0).into());
    fixture.state.retile();
    fixture.dispatch();
    output
}

fn rect_of(
    fixture: &Fixture,
    surface: &WlSurface,
) -> smithay::utils::Rectangle<i32, smithay::utils::Logical> {
    fixture
        .state
        .spatial
        .workspaces
        .floating_workspace
        .get(surface)
        .map(|tag| tag.rect)
        .expect("a floating tag")
}

#[test]
fn move_and_resize_window_to_use_output_relative_pixels() {
    if run_isolated(
        "TIDEWM_WINDOW_DISPATCH_MOVE_CHILD",
        concat!(
            module_path!(),
            "::move_and_resize_window_to_use_output_relative_pixels"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let second = add_output(&mut fixture, "second-output", 1000);

    // A tiled window has no free position or size.
    let error = ipc_error(&mut fixture, "move-window-to:10,20");
    assert!(error.contains("floating"), "{error}");
    let error = ipc_error(&mut fixture, "resize-window-to:300x200");
    assert!(error.contains("floating"), "{error}");

    let surface = floating_window(&mut fixture);
    let reply = ipc(&mut fixture, "move-window-to:120,45");
    assert_eq!(reply["ok"], true, "{reply}");
    let rect = rect_of(&fixture, &surface);
    assert_eq!(rect.loc, (120, 45).into());
    let window = fixture.state.space.elements().next().cloned().unwrap();
    assert_eq!(
        fixture.state.space.element_location(&window),
        Some((120, 45).into()),
        "the mapped window moved with the tag"
    );

    // Same path from a keybind, relative to the owning output's corner.
    fixture
        .state
        .space
        .map_element(window.clone(), (1100, 50), false);
    fixture
        .state
        .spatial
        .workspaces
        .floating_workspace
        .get_mut(&surface)
        .unwrap()
        .output = second.name();
    fixture
        .state
        .run_action(Action::Window(crate::config::WindowAction::MoveTo {
            x: 30,
            y: 40,
        }));
    assert_eq!(rect_of(&fixture, &surface).loc, (1030, 40).into());

    // A target that leaves no part of the window on the output is refused
    // and nothing moves. (The fixture client never answers configures, so
    // pin the size the compositor asked for first.)
    assert_eq!(ipc(&mut fixture, "resize-window-to:400x300")["ok"], true);
    let before = rect_of(&fixture, &surface);
    let error = ipc_error(&mut fixture, "move-window-to:5000,0");
    assert!(
        error.contains("entirely outside output second-output"),
        "{error}"
    );
    let error = ipc_error(&mut fixture, "move-window-to:-500,0");
    assert!(error.contains("entirely outside"), "{error}");
    assert_eq!(rect_of(&fixture, &surface), before);
    // Partly off-screen is fine.
    let reply = ipc(&mut fixture, "move-window-to:-100,-50");
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(rect_of(&fixture, &surface).loc, (900, -50).into());

    // Resize keeps the corner and applies the exact size.
    let corner = rect_of(&fixture, &surface).loc;
    let reply = ipc(&mut fixture, "resize-window-to:500x350");
    assert_eq!(reply["ok"], true, "{reply}");
    let rect = rect_of(&fixture, &surface);
    assert_eq!((rect.loc, rect.size), (corner, (500, 350).into()));
    let pending = fixture
        .state
        .mapped_toplevel_window(&surface)
        .and_then(|window| {
            window
                .toplevel()
                .and_then(|t| t.with_pending_state(|s| s.size))
        });
    assert_eq!(pending, Some((500, 350).into()));

    // Bad arguments say what is valid.
    let error = ipc_error(&mut fixture, "resize-window-to:0x10");
    assert!(error.starts_with("usage: resize-window-to"), "{error}");
    let error = ipc_error(&mut fixture, "move-window-to:1");
    assert!(error.starts_with("usage: move-window-to"), "{error}");

    // Fullscreen windows are refused too.
    fixture.state.run_action(Action::ToggleFullscreen);
    let error = ipc_error(&mut fixture, "move-window-to:10,10");
    assert!(error.contains("fullscreen"), "{error}");
}

#[test]
fn a_move_right_after_a_resize_keeps_the_new_size() {
    if run_isolated(
        "TIDEWM_WINDOW_DISPATCH_BATCH_CHILD",
        concat!(
            module_path!(),
            "::a_move_right_after_a_resize_keeps_the_new_size"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let surface = floating_window(&mut fixture);
    let pending = |fixture: &Fixture| {
        fixture
            .state
            .mapped_toplevel_window(&surface)
            .and_then(|window| {
                window
                    .toplevel()
                    .and_then(|t| t.with_pending_state(|s| s.size))
            })
    };

    // The client has not committed the 500x350 yet when the move runs.
    let reply = test_response(
        &mut fixture.state,
        r#"{"request":"batch","actions":["resize-window-to:500x350","move-window-to:200,100"]}"#,
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let rect = rect_of(&fixture, &surface);
    assert_eq!(
        (rect.loc, rect.size),
        ((200, 100).into(), (500, 350).into())
    );
    assert_eq!(pending(&fixture), Some((500, 350).into()));

    // The off-output check sees the new size too: a 900 wide window moved
    // to x = -850 still shows its right edge, which the old 400 would not.
    let reply = test_response(
        &mut fixture.state,
        r#"{"request":"batch","actions":["resize-window-to:900x300","move-window-to:-850,10"]}"#,
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let rect = rect_of(&fixture, &surface);
    assert_eq!(
        (rect.loc, rect.size),
        ((-850, 10).into(), (900, 300).into())
    );
}

#[test]
fn exact_floating_actions_refuse_in_ocean() {
    if run_isolated(
        "TIDEWM_WINDOW_DISPATCH_OCEAN_CHILD",
        concat!(module_path!(), "::exact_floating_actions_refuse_in_ocean"),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    floating_window(&mut fixture);
    assert!(fixture
        .state
        .migrate_spatial_engine(crate::config::SpatialEngine::Ocean));
    for action in ["move-window-to:10,10", "resize-window-to:300x200"] {
        let error = ipc_error(&mut fixture, action);
        assert!(error.contains("does not apply in Ocean"), "{error}");
    }
}

#[test]
fn signal_actions_only_reach_an_ordinary_client_process() {
    if run_isolated(
        "TIDEWM_WINDOW_DISPATCH_SIGNAL_CHILD",
        concat!(
            module_path!(),
            "::signal_actions_only_reach_an_ordinary_client_process"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    // The fixture's client lives in this process, so its pid is the
    // compositor's own: the one pid a window action must never signal.
    for action in ["kill-window", "signal-window", "signal-window:HUP"] {
        let error = ipc_error(&mut fixture, action);
        assert!(
            error.starts_with("refusing to signal pid"),
            "{action}: {error}"
        );
    }
    // A client behind the X11 bridge shares its pid with every X11 app.
    fixture.state.xwayland_satellite_pid = Some(std::process::id() as i32);
    let error = ipc_error(&mut fixture, "kill-window");
    assert!(error.contains("X11"), "{error}");
    fixture.state.xwayland_satellite_pid = None;

    let error = ipc_error(&mut fixture, "signal-window:SEGV");
    assert!(error.starts_with("usage: signal-window"), "{error}");
    fixture.state.run_action(Action::CloseWindow);
    fixture
        .state
        .focus_window(None, smithay::utils::SERIAL_COUNTER.next_serial());
    let error = ipc_error(&mut fixture, "kill-window");
    assert_eq!(error, "no focused window");
}

#[test]
fn urgent_actions_name_a_window_by_id() {
    if run_isolated(
        "TIDEWM_WINDOW_DISPATCH_URGENT_CHILD",
        concat!(module_path!(), "::urgent_actions_name_a_window_by_id"),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let a = first_surface(&fixture);
    let b = add_window(&mut fixture, 0);
    fixture.state.activate_toplevel(&a);
    let id_b = fixture.state.foreign_toplevel_numeric_ids[&b];

    assert_eq!(ipc(&mut fixture, &format!("set-urgent:{id_b}"))["ok"], true);
    assert!(fixture.state.urgent.contains(&b));
    // Repeating is harmless; toggling flips; unset clears.
    assert_eq!(ipc(&mut fixture, &format!("set-urgent:{id_b}"))["ok"], true);
    assert_eq!(
        ipc(&mut fixture, &format!("toggle-urgent:{id_b}"))["ok"],
        true
    );
    assert!(!fixture.state.urgent.contains(&b));
    assert_eq!(
        ipc(&mut fixture, &format!("toggle-urgent:{id_b}"))["ok"],
        true
    );
    assert!(fixture.state.urgent.contains(&b));
    assert_eq!(
        ipc(&mut fixture, &format!("unset-urgent:{id_b}"))["ok"],
        true
    );
    assert!(!fixture.state.urgent.contains(&b));

    // The focused window cannot be urgent; unset on it is a no-op.
    let error = ipc_error(&mut fixture, "set-urgent");
    assert!(error.contains("focused window cannot be urgent"), "{error}");
    assert_eq!(ipc(&mut fixture, "unset-urgent")["ok"], true);
    assert!(fixture.state.urgent.is_empty());

    let error = ipc_error(&mut fixture, "set-urgent:999999");
    assert_eq!(error, "no live window with id 999999");

    // Focusing an urgent window still clears it.
    assert_eq!(ipc(&mut fixture, &format!("set-urgent:{id_b}"))["ok"], true);
    fixture.state.activate_toplevel(&b);
    assert!(!fixture.state.urgent.contains(&b));
}

#[test]
fn move_to_workspace_follow_keeps_the_window_focused_on_its_workspace() {
    if run_isolated(
        "TIDEWM_WINDOW_DISPATCH_FOLLOW_CHILD",
        concat!(
            module_path!(),
            "::move_to_workspace_follow_keeps_the_window_focused_on_its_workspace"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let a = first_surface(&fixture);
    let b = add_window(&mut fixture, 0);
    let output = fixture
        .state
        .space
        .outputs()
        .next()
        .cloned()
        .unwrap()
        .name();
    let active = |f: &Fixture| f.state.spatial.workspaces.layout.active_workspace(&output);

    fixture.state.activate_toplevel(&b);
    // The plain action leaves the view and the focus where they are.
    fixture
        .state
        .run_action(Action::MoveToWorkspace(WorkspaceRef::Number(2)));
    assert_eq!(active(&fixture), 1);
    assert_ne!(fixture.state.focused_window_surface(), Some(b.clone()));

    // The follow variant switches and focuses the moved window.
    fixture.state.activate_toplevel(&a);
    let reply = ipc(&mut fixture, "move-to-workspace-follow:3");
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(active(&fixture), 3);
    assert_eq!(fixture.state.focused_window_surface(), Some(a.clone()));
    assert_eq!(
        fixture.state.spatial.workspaces.layout.workspace_of(&a),
        Some(3)
    );
    // `focus-workspace-previous` still comes back to where we were.
    fixture.state.run_action(Action::FocusWorkspacePrevious);
    assert_eq!(active(&fixture), 1);

    let error = ipc_error(&mut fixture, "move-to-workspace-follow:nope");
    assert_eq!(error, "unknown workspace name: nope");
    assert!(fixture
        .state
        .migrate_spatial_engine(crate::config::SpatialEngine::Ocean));
    assert_eq!(
        ipc_error(&mut fixture, "move-to-workspace-follow:2"),
        "Ocean has no workspaces"
    );
}

#[test]
fn focus_monitor_next_previous_and_last_walk_the_monitors() {
    if run_isolated(
        "TIDEWM_WINDOW_DISPATCH_MONITOR_CHILD",
        concat!(
            module_path!(),
            "::focus_monitor_next_previous_and_last_walk_the_monitors"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let left = fixture.state.space.outputs().next().cloned().unwrap();
    let middle = add_output(&mut fixture, "middle-output", 1000);
    let right = add_output(&mut fixture, "right-output", 1800);
    let here = |f: &Fixture| f.state.primary_output().unwrap().name();

    fixture.state.focus_monitor(&left);
    assert_eq!(here(&fixture), left.name());
    for expected in [&middle, &right, &left] {
        fixture
            .state
            .run_action(Action::FocusMonitorStep(MonitorStep::Next));
        assert_eq!(
            here(&fixture),
            expected.name(),
            "next wraps in screen order"
        );
    }
    for expected in [&right, &middle, &left] {
        fixture
            .state
            .run_action(Action::FocusMonitorStep(MonitorStep::Previous));
        assert_eq!(here(&fixture), expected.name(), "previous wraps backwards");
    }

    // `last` bounces between the two most recent monitors.
    fixture.state.focus_monitor(&right);
    fixture
        .state
        .run_action(Action::FocusMonitorStep(MonitorStep::Last));
    assert_eq!(here(&fixture), left.name());
    fixture
        .state
        .run_action(Action::FocusMonitorStep(MonitorStep::Last));
    assert_eq!(here(&fixture), right.name());
    assert_eq!(ipc(&mut fixture, "focus-monitor-previous")["ok"], true);
    assert_eq!(here(&fixture), middle.name());
}

const FOLLOW_MONITOR_CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\ninput {\n focus_follows_mouse = true\n}\nworkspace_rule {\n workspace = 2\n output = \"second-output\"\n}\n";

#[test]
fn move_to_workspace_follow_brings_the_pointer_to_the_windows_new_monitor() {
    if run_isolated(
        "TIDEWM_WINDOW_DISPATCH_FOLLOW_MONITOR_CHILD",
        concat!(
            module_path!(),
            "::move_to_workspace_follow_brings_the_pointer_to_the_windows_new_monitor"
        ),
        FOLLOW_MONITOR_CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let first = fixture.state.space.outputs().next().cloned().unwrap();
    let window = fixture.state.focused_window_surface().unwrap();
    let second = add_output(&mut fixture, "second-output", 1000);
    fixture.state.focus_monitor(&first);
    assert_eq!(fixture.state.primary_output(), Some(first.clone()));

    let reply = ipc(&mut fixture, "move-to-workspace-follow:2");
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(
        fixture.state.spatial.workspaces.layout.output_of(&window),
        Some(second.name().as_str()),
        "workspace_rule put the window on the second monitor"
    );
    assert_eq!(fixture.state.focused_window_surface(), Some(window));
    let pointer = fixture.state.seat.get_pointer().unwrap().current_location();
    let area = fixture.state.space.output_geometry(&second).unwrap();
    assert!(
        area.to_f64().contains(pointer),
        "pointer {pointer:?} should be on {area:?}"
    );
    assert_eq!(fixture.state.primary_output(), Some(second));
}
