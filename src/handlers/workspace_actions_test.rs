//! Integration tests for runtime workspace rename, workspace reordering
//! (`move-workspace-up/down/to-index`), and `workspace_rule { output }`.

use super::pointer_fixture::{run_isolated, string, Fixture, NEXT_ID};
use crate::config::{LayoutAlgorithm, SpatialEngine};
use crate::ipc::test_response;
use smithay::{
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
};

const RENAME_CONFIG: &str = "\
engine = classic
welcome_hint = false
water_effects = false
gaps = 0
workspace_count = 4
workspace_name = \"3 web\"
animations {
 enabled = false
}
";

const REORDER_CLASSIC_CONFIG: &str = "\
engine = classic
welcome_hint = false
water_effects = false
gaps = 0
workspace_count = 4
workspace_name = \"1 alpha\"
workspace_name = \"2 beta\"
depth_deck {
 enabled = true
 animation = false
}
animations {
 enabled = false
}
";

const REORDER_SCROLL_CONFIG: &str = "\
engine = scroll
welcome_hint = false
water_effects = false
gaps = 0
workspace_count = 4
workspace_name = \"1 alpha\"
workspace_name = \"2 beta\"
scroll {
 workspaces = separate
 workspace_scroll = false
}
animations {
 enabled = false
}
";

const OUTPUT_RULE_CONFIG: &str = "\
engine = classic
welcome_hint = false
water_effects = false
gaps = 0
workspace_count = 4
animations {
 enabled = false
}
workspace_rule {
 workspace = 2
 output = \"second-output\"
}
workspace_rule {
 workspace = 3
 output = \"acme panel-x sn-99\"
}
workspace_rule {
 workspace = 4
 output = \"missing-output\"
}
rule {
 app_id = \"bound-app\"
 workspace = 2
}
";

fn ipc_action(fixture: &mut Fixture, action: &str) -> serde_json::Value {
    test_response(
        &mut fixture.state,
        &serde_json::json!({ "request": "action", "action": action }).to_string(),
    )
}

fn ipc_workspaces(fixture: &mut Fixture) -> serde_json::Value {
    test_response(&mut fixture.state, r#"{"request":"workspaces"}"#)
}

fn workspace_entry<'a>(
    workspaces: &'a serde_json::Value,
    output: &str,
    ws: u32,
) -> Option<&'a serde_json::Value> {
    workspaces["data"].as_array()?.iter().find(|entry| {
        entry["output"].as_str() == Some(output)
            && entry["workspace"].as_u64() == Some(u64::from(ws))
    })
}

fn wire_string(body: &[u8]) -> String {
    let length = u32::from_ne_bytes(body[..4].try_into().unwrap()) as usize;
    String::from_utf8(body[4..4 + length - 1].to_vec()).unwrap()
}

fn bind_ext_workspace_manager(
    fixture: &mut Fixture,
    registry: u32,
    manager: u32,
) -> Vec<(String, u32)> {
    fixture.state.refresh_ext_workspaces();
    fixture.request(1, 1, &[registry], &[]);
    let global_name = fixture
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            ((object, opcode) == (registry, 0)
                && wire_string(&body[4..]) == "ext_workspace_manager_v1")
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("ext_workspace_manager_v1 global advertised");

    let mut tail = string("ext_workspace_manager_v1");
    tail.extend_from_slice(&1u32.to_ne_bytes());
    tail.extend_from_slice(&manager.to_ne_bytes());
    fixture.request(registry, 0, &[global_name], &tail);
    let events = fixture.dispatch();
    let handles: Vec<u32> = events
        .iter()
        .filter(|(object, opcode, _)| (*object, *opcode) == (manager, 1))
        .map(|(_, _, body)| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        .collect();
    handles
        .into_iter()
        .map(|handle| {
            let name = events
                .iter()
                .find(|(object, opcode, _)| (*object, *opcode) == (handle, 1))
                .map(|(_, _, body)| wire_string(body))
                .expect("every workspace handle has a name");
            (name, handle)
        })
        .collect()
}

pub(super) fn add_window_with_app_id(
    fixture: &mut Fixture,
    index: u32,
    app_id: Option<&str>,
) -> WlSurface {
    let surface = NEXT_ID + 5 * index;
    fixture.request(3, 0, &[surface], &[]); // wl_compositor.create_surface
    fixture.request(4, 2, &[surface + 1, surface], &[]); // get_xdg_surface
    fixture.request(surface + 1, 1, &[surface + 2], &[]); // get_toplevel
    if let Some(app_id) = app_id {
        fixture.request(surface + 2, 3, &[], &string(app_id)); // xdg_toplevel.set_app_id
    }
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
        .foreign_toplevel_numeric_ids
        .keys()
        .find(|candidate| candidate.id().protocol_id() == surface)
        .cloned()
        .expect("mapped toplevel surface exists")
}

fn add_second_output(fixture: &mut Fixture) -> Output {
    let second = Output::new(
        "second-output".into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "Acme".into(),
            model: "Panel-X".into(),
            serial_number: "SN-99".into(),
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

#[test]
fn runtime_workspace_rename_unset_reload_ext_workspace_and_ocean_refusal() {
    if run_isolated(
        "TIDEWM_WS_ACTIONS_RENAME_CHILD",
        concat!(
            module_path!(),
            "::runtime_workspace_rename_unset_reload_ext_workspace_and_ocean_refusal"
        ),
        RENAME_CONFIG,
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
    let handles = bind_ext_workspace_manager(&mut fixture, NEXT_ID, NEXT_ID + 1);
    assert!(
        handles.iter().any(|(name, _)| name == "web"),
        "config workspace_name should be advertised on ext-workspace: {handles:?}"
    );
    let ws1_handle = handles.iter().find(|(n, _)| n == "1").unwrap().1;
    let ws3_handle = handles.iter().find(|(n, _)| n == "web").unwrap().1;

    // Rename focused workspace 1.
    let reply = ipc_action(&mut fixture, "set-workspace-name work");
    assert_eq!(reply["ok"], true, "{reply}");
    let events = fixture.dispatch();
    assert!(
        events
            .iter()
            .any(|(obj, op, body)| (*obj, *op) == (ws1_handle, 1) && wire_string(body) == "work"),
        "ext-workspace must emit updated name"
    );
    let list = ipc_workspaces(&mut fixture);
    assert_eq!(
        workspace_entry(&list, &output, 1).unwrap()["name"].as_str(),
        Some("work")
    );

    // Rename non-focused workspace 2 via --workspace flag, then rename it again by name.
    assert_eq!(
        ipc_action(&mut fixture, "set-workspace-name --workspace 2 dev")["ok"],
        true
    );
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&output),
        1
    );
    assert_eq!(
        ipc_action(&mut fixture, "set-workspace-name --workspace dev code")["ok"],
        true
    );
    assert_eq!(ipc_action(&mut fixture, "workspace:code")["ok"], true);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&output),
        2
    );

    // Duplicate name on another workspace moves the alias cleanly.
    assert_eq!(
        ipc_action(&mut fixture, "set-workspace-name --workspace 4 code")["ok"],
        true
    );
    let list = ipc_workspaces(&mut fixture);
    assert!(workspace_entry(&list, &output, 2)
        .unwrap()
        .get("name")
        .is_none());
    assert_eq!(
        workspace_entry(&list, &output, 4).unwrap()["name"].as_str(),
        Some("code")
    );

    // Unset config default name on workspace 3: gone for this session.
    assert_eq!(
        ipc_action(&mut fixture, "unset-workspace-name --workspace 3")["ok"],
        true
    );
    let events = fixture.dispatch();
    assert!(
        events
            .iter()
            .any(|(obj, op, body)| (*obj, *op) == (ws3_handle, 1) && wire_string(body) == "3"),
        "ext-workspace must revert unset name to number"
    );
    let err = ipc_action(&mut fixture, "workspace:web");
    assert_eq!(err["ok"], false);
    assert_eq!(err["error"], "unknown workspace name: web");

    // Unset focused workspace (2 -> still ok) and workspace 1.
    assert_eq!(ipc_action(&mut fixture, "workspace:1")["ok"], true);
    assert_eq!(ipc_action(&mut fixture, "unset-workspace-name")["ok"], true);
    assert!(workspace_entry(&ipc_workspaces(&mut fixture), &output, 1)
        .unwrap()
        .get("name")
        .is_none());

    // Reload restores config workspace_name ("3 web") and clears runtime names.
    fixture.state.reload_config();
    let list = ipc_workspaces(&mut fixture);
    assert_eq!(
        workspace_entry(&list, &output, 3).unwrap()["name"].as_str(),
        Some("web")
    );
    assert!(workspace_entry(&list, &output, 4)
        .unwrap()
        .get("name")
        .is_none());
    assert_eq!(ipc_action(&mut fixture, "workspace:web")["ok"], true);
    assert_eq!(ipc_action(&mut fixture, "workspace:code")["ok"], false);

    // Validation & scratchpad/unknown refusals.
    assert_eq!(ipc_action(&mut fixture, "set-workspace-name:")["ok"], false);
    assert_eq!(
        ipc_action(
            &mut fixture,
            &format!("set-workspace-name:{}", "x".repeat(65))
        )["ok"],
        false
    );
    // A control character is reported as a bad name, not an unknown action.
    for bad in [
        "set-workspace-name:bad\nname",
        "set-workspace-name bad\tname",
        "set-workspace-name --workspace 2 bad\rname",
    ] {
        let reply = ipc_action(&mut fixture, bad);
        assert_eq!(reply["ok"], false, "{bad:?}");
        assert_eq!(reply["error"], "invalid workspace name", "{bad:?}");
    }
    let typo = ipc_action(&mut fixture, "set-workspacename:work");
    assert_eq!(typo["error"], "unknown action: set-workspacename:work");
    assert_eq!(
        ipc_action(&mut fixture, "set-workspace-name --workspace 0 scratch")["ok"],
        false
    );
    let unknown = ipc_action(&mut fixture, "unset-workspace-name --workspace nope");
    assert_eq!(unknown["ok"], false);
    assert_eq!(unknown["error"], "unknown workspace name: nope");

    // Ocean refuses every workspace rename/reorder action with "Ocean has no workspaces".
    assert!(fixture.state.migrate_spatial_engine(SpatialEngine::Ocean));
    for cmd in [
        "set-workspace-name work",
        "set-workspace-name --workspace 1 work",
        "unset-workspace-name",
        "unset-workspace-name --workspace 1",
        "move-workspace-up",
        "move-workspace-down",
        "move-workspace-to-index 2",
    ] {
        let reply = ipc_action(&mut fixture, cmd);
        assert_eq!(reply["ok"], false, "{cmd}: {reply}");
        assert_eq!(reply["error"], "Ocean has no workspaces", "{cmd}");
    }
}

#[test]
fn reorder_workspaces_swaps_windows_names_layouts_and_state_in_classic() {
    if run_isolated(
        "TIDEWM_WS_ACTIONS_REORDER_CLASSIC_CHILD",
        concat!(
            module_path!(),
            "::reorder_workspaces_swaps_windows_names_layouts_and_state_in_classic"
        ),
        REORDER_CLASSIC_CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let output_obj = fixture.state.space.outputs().next().cloned().unwrap();
    let output = output_obj.name();

    // Window 1 (tiled) + Window 2 (floating) + Window 3 (parked in Depth Deck) on ws 1.
    let w1 = fixture.state.focused_window_surface().unwrap();
    assert_eq!(ipc_action(&mut fixture, "layout:master")["ok"], true);
    assert_eq!(ipc_action(&mut fixture, "master-grow")["ok"], true);
    let expected_ratio = fixture
        .state
        .spatial
        .workspaces
        .layout
        .master_ratio(&output, 1);

    let w2 = add_window_with_app_id(&mut fixture, 0, None);
    fixture.state.activate_toplevel(&w2);
    assert_eq!(ipc_action(&mut fixture, "toggle-floating")["ok"], true);

    let w3 = add_window_with_app_id(&mut fixture, 1, None);
    fixture.state.activate_toplevel(&w3);
    assert_eq!(ipc_action(&mut fixture, "sink-window")["ok"], true);
    assert!(fixture
        .state
        .spatial
        .workspaces
        .classic_depth
        .entry(&w3)
        .is_some());

    // Switch to ws 2 (default bsp), add Window 4 there, then switch back to ws 1.
    assert_eq!(ipc_action(&mut fixture, "workspace:2")["ok"], true);
    let w4 = add_window_with_app_id(&mut fixture, 2, None);
    assert_eq!(ipc_action(&mut fixture, "workspace:1")["ok"], true);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&output),
        1
    );

    let handles = bind_ext_workspace_manager(&mut fixture, NEXT_ID + 15, NEXT_ID + 16);
    let ws1_handle = handles.iter().find(|(n, _)| n == "alpha").unwrap().1;
    let ws2_handle = handles.iter().find(|(n, _)| n == "beta").unwrap().1;

    let ws_events = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let win_events = std::rc::Rc::new(std::cell::Cell::new(0usize));
    {
        let lua = &fixture.state.config_lua;
        let handlers: mlua::Table = lua.globals().get("_handlers").unwrap();
        let ws_counter = ws_events.clone();
        let ws_list = lua.create_table().unwrap();
        ws_list
            .push(
                lua.create_function(move |_, ()| {
                    ws_counter.set(ws_counter.get() + 1);
                    Ok(())
                })
                .unwrap(),
            )
            .unwrap();
        handlers.set("workspace-changed", ws_list).unwrap();
        let win_counter = win_events.clone();
        let win_list = lua.create_table().unwrap();
        win_list
            .push(
                lua.create_function(move |_, ()| {
                    win_counter.set(win_counter.get() + 1);
                    Ok(())
                })
                .unwrap(),
            )
            .unwrap();
        handlers.set("window-changed", win_list).unwrap();
    }

    // Move workspace 1 down -> swaps ws 1 and ws 2!
    assert_eq!(ipc_action(&mut fixture, "move-workspace-down")["ok"], true);
    assert_eq!(
        ws_events.get(),
        1,
        "move-workspace-down must emit workspace-changed"
    );
    assert!(
        win_events.get() >= 4,
        "move-workspace-down must emit window-changed for swapped windows, got {}",
        win_events.get()
    );
    let events = fixture.dispatch();
    assert!(
        events
            .iter()
            .any(|(obj, op, body)| (*obj, *op) == (ws1_handle, 1) && wire_string(body) == "beta"),
        "ws 1 handle must receive swapped name 'beta'"
    );
    assert!(
        events
            .iter()
            .any(|(obj, op, body)| (*obj, *op) == (ws2_handle, 1) && wire_string(body) == "alpha"),
        "ws 2 handle must receive swapped name 'alpha'"
    );

    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&output),
        2
    );
    assert_eq!(
        fixture.state.spatial.workspaces.layout.workspace_of(&w1),
        Some(2)
    );
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .floating_workspace
            .get(&w2)
            .map(|t| t.workspace),
        Some(2)
    );
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .classic_depth
            .entry(&w3)
            .map(|e| e.workspace),
        Some(2)
    );
    assert_eq!(
        fixture.state.spatial.workspaces.layout.workspace_of(&w4),
        Some(1)
    );
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .algorithm(&output, 2),
        LayoutAlgorithm::Master
    );
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .algorithm(&output, 1),
        LayoutAlgorithm::Bsp
    );
    assert!(
        (fixture
            .state
            .spatial
            .workspaces
            .layout
            .master_ratio(&output, 2)
            - expected_ratio)
            .abs()
            < 1e-5
    );
    assert_eq!(fixture.state.workspace_name(&output, 2), Some("alpha"));
    assert_eq!(fixture.state.workspace_name(&output, 1), Some("beta"));

    // Move active workspace (2) to index 4 (swaps with empty ws 4).
    assert_eq!(
        ipc_action(&mut fixture, "move-workspace-to-index 4")["ok"],
        true
    );
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&output),
        4
    );
    assert_eq!(
        fixture.state.spatial.workspaces.layout.workspace_of(&w1),
        Some(4)
    );
    assert_eq!(fixture.state.workspace_name(&output, 4), Some("alpha"));
    assert_eq!(fixture.state.workspace_name(&output, 2), None);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .algorithm(&output, 4),
        LayoutAlgorithm::Master
    );

    // Move workspace 4 up -> lands on 3.
    assert_eq!(ipc_action(&mut fixture, "move-workspace-up")["ok"], true);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&output),
        3
    );
    assert_eq!(
        fixture.state.spatial.workspaces.layout.workspace_of(&w1),
        Some(3)
    );
    assert_eq!(fixture.state.workspace_name(&output, 3), Some("alpha"));

    // Switch to ws 1 and move-workspace-up -> clamps at 1 (no-op).
    assert_eq!(ipc_action(&mut fixture, "workspace:1")["ok"], true);
    assert_eq!(ipc_action(&mut fixture, "move-workspace-up")["ok"], true);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&output),
        1
    );
    assert_eq!(
        fixture.state.spatial.workspaces.layout.workspace_of(&w4),
        Some(1)
    );
    assert_eq!(fixture.state.workspace_name(&output, 1), Some("beta"));
}

#[test]
fn reorder_workspaces_in_scroll_preserves_scroll_offsets_and_columns() {
    if run_isolated(
        "TIDEWM_WS_ACTIONS_REORDER_SCROLL_CHILD",
        concat!(
            module_path!(),
            "::reorder_workspaces_in_scroll_preserves_scroll_offsets_and_columns"
        ),
        REORDER_SCROLL_CONFIG,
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
    let w1 = fixture.state.focused_window_surface().unwrap();
    let _w1b = add_window_with_app_id(&mut fixture, 0, None);
    let _w1c = add_window_with_app_id(&mut fixture, 1, None);
    fixture
        .state
        .spatial
        .workspaces
        .layout
        .scroll
        .set_offset(&output, 1, 180.0);

    assert_eq!(ipc_action(&mut fixture, "workspace:2")["ok"], true);
    let w2 = add_window_with_app_id(&mut fixture, 2, None);
    fixture
        .state
        .spatial
        .workspaces
        .layout
        .scroll
        .set_offset(&output, 2, 75.0);

    assert_eq!(ipc_action(&mut fixture, "workspace:1")["ok"], true);
    fixture
        .state
        .spatial
        .workspaces
        .layout
        .scroll
        .set_offset(&output, 1, 180.0);
    assert_eq!(ipc_action(&mut fixture, "move-workspace-down")["ok"], true);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&output),
        2
    );
    assert_eq!(
        fixture.state.spatial.workspaces.layout.workspace_of(&w1),
        Some(2)
    );
    assert_eq!(
        fixture.state.spatial.workspaces.layout.workspace_of(&w2),
        Some(1)
    );
    assert_eq!(fixture.state.workspace_name(&output, 2), Some("alpha"));
    assert_eq!(fixture.state.workspace_name(&output, 1), Some("beta"));
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .scroll
            .offset(&output, 1),
        75.0
    );
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .scroll
            .offset(&output, 2),
        180.0,
        "swapped Scroll strip should retain its offset"
    );
}

#[test]
fn workspace_rule_output_binds_by_name_and_description_with_fallback() {
    if run_isolated(
        "TIDEWM_WS_ACTIONS_OUTPUT_RULE_CHILD",
        concat!(
            module_path!(),
            "::workspace_rule_output_binds_by_name_and_description_with_fallback"
        ),
        OUTPUT_RULE_CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let first = fixture.state.space.outputs().next().cloned().unwrap();
    let first_name = first.name();
    let w1 = fixture.state.focused_window_surface().unwrap();
    let second = add_second_output(&mut fixture);
    let second_name = second.name();

    // Match by connector name (`output = "second-output"`): opens ws 2 on second-output.
    assert_eq!(ipc_action(&mut fixture, "workspace:2")["ok"], true);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&second_name),
        2
    );
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&first_name),
        1
    );

    // Match by monitor description (`output = "acme panel-x sn-99"`): opens ws 3 on second-output.
    fixture.state.focus_monitor(&first);
    assert_eq!(ipc_action(&mut fixture, "workspace:3")["ok"], true);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&second_name),
        3
    );

    // Disconnected target (`output = "missing-output"`): falls back to focused output.
    fixture.state.focus_monitor(&first);
    assert_eq!(ipc_action(&mut fixture, "workspace:4")["ok"], true);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&first_name),
        4
    );

    // A new window with `rule { workspace = 2 }` lands on the bound output (second-output).
    fixture.state.focus_monitor(&first);
    let bound_win = add_window_with_app_id(&mut fixture, 0, Some("bound-app"));
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .output_of(&bound_win),
        Some(second_name.as_str())
    );
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .workspace_of(&bound_win),
        Some(2)
    );

    // `move-to-workspace:2` from first moves the window onto second-output workspace 2.
    assert_eq!(ipc_action(&mut fixture, "workspace:1")["ok"], true);
    fixture.state.activate_toplevel(&w1);
    assert_eq!(ipc_action(&mut fixture, "move-to-workspace:2")["ok"], true);
    assert_eq!(
        fixture.state.spatial.workspaces.layout.output_of(&w1),
        Some(second_name.as_str())
    );
    assert_eq!(
        fixture.state.spatial.workspaces.layout.workspace_of(&w1),
        Some(2)
    );

    // Once second-output disconnects, `workspace:2` falls back to the focused output.
    fixture.state.disconnect_output(&second);
    assert_eq!(ipc_action(&mut fixture, "workspace:2")["ok"], true);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace(&first_name),
        2
    );
}

const MIXED_ORIENTATION_CONFIG: &str = "\
engine = scroll
welcome_hint = false
water_effects = false
gaps = 0
workspace_count = 3
scroll {
 workspace_scroll = false
}
workspace_rule {
 workspace = 2
 orientation = vertical
}
animations {
 enabled = false
}
";

/// Origins of `workspace`'s windows on the test output, in strip order.
fn strip_origins(fixture: &Fixture, output: &str, workspace: u32) -> Vec<(i32, i32)> {
    let state = &fixture.state;
    let area = state
        .output_tiling_area(&state.output_by_name(output).unwrap())
        .unwrap();
    state
        .spatial
        .workspaces
        .layout
        .layout(output, workspace, area, 0)
        .into_iter()
        .map(|(_, rect)| (rect.loc.x, rect.loc.y))
        .collect()
}

fn runs_along(origins: &[(i32, i32)], horizontal: bool) -> bool {
    let (along, cross): (fn(&(i32, i32)) -> i32, fn(&(i32, i32)) -> i32) = if horizontal {
        (|o| o.0, |o| o.1)
    } else {
        (|o| o.1, |o| o.0)
    };
    origins.len() > 1
        && origins
            .windows(2)
            .all(|pair| along(&pair[0]) < along(&pair[1]))
        && origins.iter().all(|o| cross(o) == cross(&origins[0]))
}

fn reported_orientations(fixture: &mut Fixture, output: &str) -> (String, Vec<(u32, String)>) {
    let outputs = test_response(&mut fixture.state, r#"{"request":"outputs"}"#);
    let active = outputs["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"].as_str() == Some(output))
        .unwrap()["scroll"]["orientation"]
        .as_str()
        .unwrap()
        .to_string();
    let workspaces = ipc_workspaces(fixture);
    let per_workspace = workspaces["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["output"].as_str() == Some(output))
        .map(|entry| {
            (
                entry["workspace"].as_u64().unwrap() as u32,
                entry["scroll_orientation"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    (active, per_workspace)
}

#[test]
fn scroll_workspace_rule_orientation_lays_out_moves_reports_and_reloads() {
    if run_isolated(
        "TIDEWM_WS_ACTIONS_MIXED_ORIENTATION_CHILD",
        concat!(
            module_path!(),
            "::scroll_workspace_rule_orientation_lays_out_moves_reports_and_reloads"
        ),
        MIXED_ORIENTATION_CONFIG,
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
    let _w1b = add_window_with_app_id(&mut fixture, 0, None);
    let _w1c = add_window_with_app_id(&mut fixture, 1, None);
    assert_eq!(ipc_action(&mut fixture, "workspace:2")["ok"], true);
    let w2 = add_window_with_app_id(&mut fixture, 2, None);
    let _w2b = add_window_with_app_id(&mut fixture, 3, None);
    fixture.state.retile();

    // Workspace 1 follows the global axis, workspace 2 its rule.
    assert!(runs_along(&strip_origins(&fixture, &output, 1), true));
    assert!(runs_along(&strip_origins(&fixture, &output, 2), false));
    let (active, per_workspace) = reported_orientations(&mut fixture, &output);
    assert_eq!(active, "vertical", "active workspace is 2");
    assert!(
        per_workspace.contains(&(1, "horizontal".into())),
        "{per_workspace:?}"
    );
    assert!(
        per_workspace.contains(&(2, "vertical".into())),
        "{per_workspace:?}"
    );

    // A window moved to workspace 1 joins its strip along the other axis.
    assert_eq!(ipc_action(&mut fixture, "move-to-workspace:1")["ok"], true);
    fixture.state.retile();
    let layout = &fixture.state.spatial.workspaces.layout;
    assert_eq!(layout.scroll_columns(&output, 1).len(), 4);
    assert_eq!(layout.scroll_columns(&output, 2).len(), 1);
    assert!(runs_along(&strip_origins(&fixture, &output, 1), true));
    assert_eq!(layout.workspace_of(&w2), Some(2));

    // A reload without the rule turns workspace 2 horizontal again.
    let config = std::path::PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap())
        .join("tidewm/config.wave");
    std::fs::write(
        &config,
        MIXED_ORIENTATION_CONFIG.replace("orientation = vertical", "orientation = horizontal"),
    )
    .unwrap();
    fixture.state.reload_config();
    fixture.state.retile();
    let (active, per_workspace) = reported_orientations(&mut fixture, &output);
    assert_eq!(active, "horizontal");
    assert!(
        per_workspace.iter().all(|(_, o)| o == "horizontal"),
        "{per_workspace:?}"
    );
    // Put the rule back: the next reload relayouts workspace 1's neighbour.
    std::fs::write(&config, MIXED_ORIENTATION_CONFIG).unwrap();
    fixture.state.reload_config();
    fixture.state.retile();
    let (active, _) = reported_orientations(&mut fixture, &output);
    assert_eq!(active, "vertical");
    println!("mixed orientation checked");
}
