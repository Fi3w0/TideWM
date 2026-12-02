//! IPC actions that name a workspace, Ocean bookmark or mode that does not
//! exist answer with an error instead of a false `ok`; known names still run.
use super::pointer_fixture::{run_isolated, Fixture};
use crate::ipc::test_response;

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\n\
animations {\n enabled = false\n}\nworkspace_name = \"3 web\"\nmode nav {\n bind h { focus-left }\n}\n";

fn action(fixture: &mut Fixture, action: &str) -> serde_json::Value {
    test_response(
        &mut fixture.state,
        &serde_json::json!({ "request": "action", "action": action }).to_string(),
    )
}

#[test]
fn unknown_workspace_names_and_modes_are_ipc_errors() {
    if run_isolated(
        "TIDEWM_IPC_ACTION_ERRORS_CHILD",
        concat!(
            module_path!(),
            "::unknown_workspace_names_and_modes_are_ipc_errors"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let output = fixture
        .state
        .space
        .outputs()
        .next()
        .cloned()
        .unwrap()
        .name();
    let active = |f: &Fixture| f.state.spatial.workspaces.layout.active_workspace(&output);

    for bad in [
        "workspace:nope",
        "move-to-workspace:nope",
        "move-column-to-workspace:nope",
    ] {
        let reply = action(&mut fixture, bad);
        assert_eq!(reply["ok"], false, "{bad}: {reply}");
        assert_eq!(reply["error"], "unknown workspace name: nope", "{bad}");
    }
    assert_eq!(
        active(&fixture),
        1,
        "a refused switch must not move the view"
    );

    let reply = action(&mut fixture, "workspace:web");
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(active(&fixture), 3);
    let reply = action(&mut fixture, "workspace:2");
    assert_eq!(reply["ok"], true, "numbers never need a name: {reply}");

    let reply = action(&mut fixture, "mode:nope");
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["error"], "unknown mode: nope");
    assert_eq!(fixture.state.input.active_mode, None);
    let reply = action(&mut fixture, "mode:nav");
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(fixture.state.input.active_mode.as_deref(), Some("nav"));

    // A batch stops at the bad step and reports it.
    let reply = test_response(
        &mut fixture.state,
        r#"{"request":"batch","actions":["exit-mode","workspace:nope"]}"#,
    );
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["error"], "unknown workspace name: nope");

    // Ocean resolves `workspace:<name>` as a bookmark instead.
    assert!(fixture
        .state
        .migrate_spatial_engine(crate::config::SpatialEngine::Ocean));
    let reply = action(&mut fixture, "workspace:nope");
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["error"], "unknown Ocean bookmark: nope");
    println!("ipc action errors checked");
}
