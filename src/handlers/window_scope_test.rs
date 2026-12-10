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
