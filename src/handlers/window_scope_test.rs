//! Scoped actions (`on <criteria>: <action>`) on the real-protocol fixture:
//! several windows, every-match and one-window actions, no match, partial
//! refusals, and the keybind path. IPC answers are checked through the same
//! `action` request `tidectl` sends.

use super::pointer_fixture::{run_isolated, Fixture};
use super::workspace_actions_test::add_window_with_app_id;
use crate::{config::parse_action, ipc::test_response};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";

fn ipc(fixture: &mut Fixture, action: &str) -> serde_json::Value {
    test_response(
        &mut fixture.state,
        &serde_json::json!({ "request": "action", "action": action }).to_string(),
    )
}

fn ipc_ok(fixture: &mut Fixture, action: &str) {
    let reply = ipc(fixture, action);
    assert_eq!(reply["ok"], true, "{action}: {reply}");
}

fn ipc_error(fixture: &mut Fixture, action: &str) -> String {
    let reply = ipc(fixture, action);
    assert_eq!(reply["ok"], false, "{action}: {reply}");
    reply["error"].as_str().unwrap().to_string()
}

/// Three windows besides the fixture's own: two `alpha` and one `beta`.
fn windows(fixture: &mut Fixture) -> (WlSurface, WlSurface, WlSurface) {
    let a1 = add_window_with_app_id(fixture, 0, Some("alpha"));
    let a2 = add_window_with_app_id(fixture, 1, Some("alpha"));
    let b = add_window_with_app_id(fixture, 2, Some("beta"));
    (a1, a2, b)
}

fn id(fixture: &Fixture, surface: &WlSurface) -> u64 {
    fixture.state.foreign_toplevel_numeric_ids[surface]
}

fn tagged(fixture: &Fixture, surface: &WlSurface, tag: &str) -> bool {
    fixture
        .state
        .window_tags
        .get(surface)
        .is_some_and(|tags| tags.contains(tag))
}

#[test]
fn scopes_pick_every_match_or_the_most_recent_one() {
    if run_isolated(
        "TIDEWM_WINDOW_SCOPE_MATCH_CHILD",
        concat!(
            module_path!(),
            "::scopes_pick_every_match_or_the_most_recent_one"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let (a1, a2, b) = windows(&mut fixture);
    fixture.state.activate_toplevel(&b);

    // Every match: both alpha windows, and nothing else.
    ipc_ok(&mut fixture, "on app=alpha: tag-window:work");
    assert!(tagged(&fixture, &a1, "work") && tagged(&fixture, &a2, "work"));
    assert!(!tagged(&fixture, &b, "work"));
    // Focus did not move.
    assert_eq!(fixture.state.focused_window_surface(), Some(b.clone()));

    // Criteria combine: the tag, plus an id.
    let id_a2 = id(&fixture, &a2);
    ipc_ok(
        &mut fixture,
        &format!("on tag=work id={id_a2}: tag-window:only"),
    );
    assert!(tagged(&fixture, &a2, "only") && !tagged(&fixture, &a1, "only"));

    // `focused=no` leaves the focused window out.
    fixture.state.activate_toplevel(&a1);
    ipc_ok(&mut fixture, "on app=alpha focused=no: tag-window:rest");
    assert!(tagged(&fixture, &a2, "rest") && !tagged(&fixture, &a1, "rest"));
    ipc_ok(&mut fixture, "on focused: tag-window:here");
    assert!(tagged(&fixture, &a1, "here") && !tagged(&fixture, &a2, "here"));

    // One window: focus goes to the most recently focused match.
    fixture.state.activate_toplevel(&a2);
    fixture.state.activate_toplevel(&b);
    ipc_ok(&mut fixture, "on app=alpha: focus-window");
    assert_eq!(fixture.state.focused_window_surface(), Some(a2.clone()));
    fixture.state.activate_toplevel(&a1);
    fixture.state.activate_toplevel(&b);
    ipc_ok(&mut fixture, "on app=ALPHA: focus-window");
    assert_eq!(fixture.state.focused_window_surface(), Some(a1.clone()));

    // Floating and urgency on windows that are not focused.
    ipc_ok(&mut fixture, "on app=alpha focused=no: toggle-floating");
    assert!(fixture
        .state
        .spatial
        .workspaces
        .floating_workspace
        .contains_key(&a2));
    assert!(fixture.state.spatial.workspaces.layout.contains(&a1));
    ipc_ok(&mut fixture, "on floating: tag-window:floater");
    assert!(tagged(&fixture, &a2, "floater") && !tagged(&fixture, &a1, "floater"));
    ipc_ok(&mut fixture, "on tiled app=beta: set-urgent");
    assert!(fixture.state.urgent.contains(&b));
    ipc_ok(&mut fixture, "on urgent: unset-urgent");
    assert!(fixture.state.urgent.is_empty());
}

#[test]
fn no_match_refusals_and_workspaces() {
    if run_isolated(
        "TIDEWM_WINDOW_SCOPE_REFUSE_CHILD",
        concat!(module_path!(), "::no_match_refusals_and_workspaces"),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let (a1, a2, b) = windows(&mut fixture);
    fixture.state.activate_toplevel(&b);

    // No match is an error over IPC and a quiet no-op from a bind.
    assert_eq!(
        ipc_error(&mut fixture, "on app=gamma: close-window"),
        "no window matches app=gamma"
    );
    let bind = parse_action("on app=gamma title=x: toggle-floating").unwrap();
    fixture.state.run_action(bind);
    assert!(fixture.state.spatial.workspaces.layout.contains(&b));

    // Some matches refuse: the others still run, the error counts them.
    let id_a1 = id(&fixture, &a1);
    ipc_ok(&mut fixture, &format!("on id={id_a1}: toggle-floating"));
    let error = ipc_error(&mut fixture, "on app=alpha: move-window-to:30,40");
    assert!(error.starts_with("1 of 2 windows refused:"), "{error}");
    assert!(error.contains("floating"), "{error}");
    let rect = fixture.state.spatial.workspaces.floating_workspace[&a1].rect;
    assert_eq!((rect.loc.x, rect.loc.y), (30, 40));
    // One window, one refusal: the plain reason.
    let id_a2 = id(&fixture, &a2);
    let error = ipc_error(
        &mut fixture,
        &format!("on id={id_a2}: resize-window-to:300x200"),
    );
    assert!(
        error.contains("floating") && !error.contains("refused:"),
        "{error}"
    );

    // Move both alpha windows to workspace 2 without following, then find
    // them there by workspace.
    ipc_ok(&mut fixture, "on app=alpha: move-to-workspace:2");
    let output = fixture.state.space.outputs().next().unwrap().name();
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&output),
        1
    );
    assert_eq!(fixture.state.focused_window_surface(), Some(b.clone()));
    ipc_ok(&mut fixture, "on workspace=2: tag-window:moved");
    assert!(tagged(&fixture, &a1, "moved") && tagged(&fixture, &a2, "moved"));
    assert!(!tagged(&fixture, &b, "moved"));
    assert_eq!(
        ipc_error(&mut fixture, "on workspace=7: tag-window:none"),
        "no window matches workspace=7"
    );

    // Follow picks one window and brings the view along.
    ipc_ok(&mut fixture, "on app=alpha: move-to-workspace-follow:3");
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&output),
        3
    );
    let followed = fixture.state.focused_window_surface().unwrap();
    assert!(followed == a1 || followed == a2);

    // Ocean has no workspaces for a scope either.
    assert!(fixture
        .state
        .migrate_spatial_engine(crate::config::SpatialEngine::Ocean));
    assert_eq!(
        ipc_error(&mut fixture, "on app=beta: move-to-workspace:2"),
        "Ocean has no workspaces"
    );
    assert_eq!(
        ipc_error(&mut fixture, "on workspace=2: close-window"),
        "no window matches workspace=2"
    );
}

#[test]
fn closing_by_scope_sends_close_to_each_match_only() {
    if run_isolated(
        "TIDEWM_WINDOW_SCOPE_CLOSE_CHILD",
        concat!(
            module_path!(),
            "::closing_by_scope_sends_close_to_each_match_only"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let (a1, a2, b) = windows(&mut fixture);
    fixture.dispatch();
    ipc_ok(&mut fixture, "on app=alpha: close-window");
    // xdg_toplevel.close is event 1 on the toplevel object (surface id + 2).
    let closed: Vec<u32> = fixture
        .dispatch()
        .into_iter()
        .filter(|(_, opcode, body)| *opcode == 1 && body.is_empty())
        .map(|(object, ..)| object)
        .collect();
    let toplevel = |surface: &WlSurface| {
        use smithay::reexports::wayland_server::Resource;
        surface.id().protocol_id() + 2
    };
    assert!(closed.contains(&toplevel(&a1)), "{closed:?}");
    assert!(closed.contains(&toplevel(&a2)), "{closed:?}");
    assert!(!closed.contains(&toplevel(&b)), "{closed:?}");
}

fn add_output(fixture: &mut Fixture, name: &str, x: i32) -> smithay::output::Output {
    use smithay::output::{Mode, Output, PhysicalProperties, Scale, Subpixel};
    let output = Output::new(
        name.into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "Acme".into(),
            model: "Panel".into(),
            serial_number: "SN-7".into(),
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

#[test]
fn moving_another_monitors_window_keeps_focus_where_it_is() {
    if run_isolated(
        "TIDEWM_WINDOW_SCOPE_FOCUS_CHILD",
        concat!(
            module_path!(),
            "::moving_another_monitors_window_keeps_focus_where_it_is"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let first_output = fixture.state.space.outputs().next().unwrap().name();
    add_output(&mut fixture, "second-output", 1000);
    let (a1, a2, b) = windows(&mut fixture);
    // `b` goes to the second monitor and keeps focus there.
    fixture.state.activate_toplevel(&b);
    fixture
        .state
        .run_action(crate::config::Action::MoveWindowToMonitorNamed(
            "second-output".into(),
        ));
    assert_eq!(fixture.state.focused_window_surface(), Some(b.clone()));
    let on_output = |f: &Fixture, surface: &WlSurface| {
        f.state
            .spatial
            .workspaces
            .layout
            .output_of(surface)
            .map(str::to_string)
            .or_else(|| {
                f.state
                    .spatial
                    .workspaces
                    .floating_workspace
                    .get(surface)
                    .map(|tag| tag.output.clone())
            })
    };
    assert_eq!(on_output(&fixture, &b).as_deref(), Some("second-output"));
    assert_eq!(on_output(&fixture, &a1), Some(first_output.clone()));

    // `output=` matches the connector or the `make model serial` description.
    ipc_ok(&mut fixture, "on output=second-output: tag-window:far");
    assert!(tagged(&fixture, &b, "far") && !tagged(&fixture, &a1, "far"));
    ipc_ok(&mut fixture, "on output='acme panel SN-7': tag-window:desc");
    assert!(tagged(&fixture, &b, "desc") && !tagged(&fixture, &a2, "desc"));
    ipc_ok(
        &mut fixture,
        &format!("on output={first_output} app=alpha workspace=1: tag-window:near"),
    );
    assert!(tagged(&fixture, &a1, "near") && tagged(&fixture, &a2, "near"));
    assert!(!tagged(&fixture, &b, "near"));

    // A floating and a tiled window on the first monitor move away; focus
    // stays on the second monitor's window.
    let id_a2 = id(&fixture, &a2);
    ipc_ok(&mut fixture, &format!("on id={id_a2}: toggle-floating"));
    assert_eq!(fixture.state.focused_window_surface(), Some(b.clone()));
    ipc_ok(&mut fixture, &format!("on id={id_a2}: move-to-workspace:3"));
    assert_eq!(fixture.state.focused_window_surface(), Some(b.clone()));
    ipc_ok(&mut fixture, "on app=alpha: move-to-workspace:3");
    assert_eq!(fixture.state.focused_window_surface(), Some(b.clone()));
    ipc_ok(&mut fixture, "on output=second-output: move-to-scratchpad");
    assert_ne!(fixture.state.focused_window_surface(), Some(b.clone()));

    // A window on a hidden workspace cannot go fullscreen: refused, not a
    // silent success.
    let id_a1 = id(&fixture, &a1);
    let error = ipc_error(&mut fixture, &format!("on id={id_a1}: toggle-fullscreen"));
    assert!(error.contains("not on screen"), "{error}");
    assert!(!fixture.state.fullscreen.contains_key(&a1));
}

#[test]
fn pick_recent_narrows_an_every_match_action_to_one_window() {
    if run_isolated(
        "TIDEWM_WINDOW_SCOPE_PICK_CHILD",
        concat!(
            module_path!(),
            "::pick_recent_narrows_an_every_match_action_to_one_window"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let (a1, a2, b) = windows(&mut fixture);
    fixture.state.activate_toplevel(&a1);
    fixture.state.activate_toplevel(&b);
    ipc_ok(&mut fixture, "on app=alpha pick=recent: tag-window:last");
    assert!(tagged(&fixture, &a1, "last") && !tagged(&fixture, &a2, "last"));
    ipc_ok(&mut fixture, "on app=alpha pick=all: tag-window:all");
    assert!(tagged(&fixture, &a1, "all") && tagged(&fixture, &a2, "all"));
    assert_eq!(
        ipc_error(&mut fixture, "on app=gamma pick=recent: close-window"),
        "no window matches app=gamma pick=recent"
    );
}
