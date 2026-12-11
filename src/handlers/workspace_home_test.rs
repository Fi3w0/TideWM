//! Integration tests for workspace home-output recall across monitor hotplug.

use std::{cell::Cell, rc::Rc};

use smithay::{
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
};

use super::{
    pointer_fixture::{run_isolated, Fixture},
    workspace_actions_test::add_window_with_app_id,
};
use crate::{config::LayoutAlgorithm, ipc::test_response};

const CLASSIC_CONFIG: &str = "\
engine = classic
welcome_hint = false
water_effects = false
gaps = 0
workspace_count = 4
animations {
 enabled = false
}
";

const RULE_BOUND_CONFIG: &str = "\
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
 output = \"pointer-output\"
}
";

const SCROLL_CONFIG: &str = "\
engine = scroll
welcome_hint = false
water_effects = false
gaps = 0
workspace_count = 4
scroll {
 workspaces = separate
 workspace_scroll = false
}
animations {
 enabled = false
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

fn connect_named_output(
    fixture: &mut Fixture,
    name: &str,
    make: &str,
    model: &str,
    serial: &str,
    x: i32,
) -> Output {
    let output = Output::new(
        name.into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: make.into(),
            model: model.into(),
            serial_number: serial.into(),
        },
    );
    output.change_current_state(
        Some(Mode {
            size: (1100, 700).into(),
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

fn tiled_surfaces(fixture: &Fixture, output: &str, workspace: u32) -> Vec<WlSurface> {
    fixture
        .state
        .spatial
        .workspaces
        .layout
        .windows_in(output, workspace)
        .into_iter()
        .filter_map(|window| window.toplevel().map(|t| t.wl_surface().clone()))
        .collect()
}

fn total_window_count(fixture: &Fixture) -> usize {
    let ws = &fixture.state.spatial.workspaces;
    let tiled: usize = ws
        .layout
        .populated_workspaces()
        .into_iter()
        .map(|(output, number)| ws.layout.windows_in(&output, number).len())
        .sum();
    tiled + ws.floating_workspace.len()
}

#[test]
fn unplug_replug_three_cycles_preserves_layout_floaters_views_and_focus() {
    if run_isolated(
        "TIDEWM_WS_HOME_THREE_CYCLES_CHILD",
        concat!(
            module_path!(),
            "::unplug_replug_three_cycles_preserves_layout_floaters_views_and_focus"
        ),
        CLASSIC_CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let fallback = fixture.state.space.outputs().next().cloned().unwrap();
    let fallback_name = fallback.name();
    let f1 = fixture.state.focused_window_surface().unwrap();

    let mut home = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-42",
        1000,
    );
    fixture.state.focus_monitor(&home);

    // Home ws 1: Master layout with grown ratio, two tiled windows and one floating window.
    let h1 = add_window_with_app_id(&mut fixture, 0, None);
    let h2 = add_window_with_app_id(&mut fixture, 1, None);
    assert_eq!(ipc_action(&mut fixture, "layout:master")["ok"], true);
    assert_eq!(ipc_action(&mut fixture, "master-grow")["ok"], true);
    let expected_ratio = fixture
        .state
        .spatial
        .workspaces
        .layout
        .master_ratio("home-output", 1);

    let hf = add_window_with_app_id(&mut fixture, 2, None);
    fixture.state.activate_toplevel(&hf);
    assert_eq!(ipc_action(&mut fixture, "toggle-floating")["ok"], true);

    // Home ws 2: one tiled window, left as home's active workspace.
    fixture.state.switch_workspace_immediate(&home, 2);
    let h3 = add_window_with_app_id(&mut fixture, 3, None);

    // Focus the fallback window before unplugging.
    fixture.state.activate_toplevel(&f1);
    assert_eq!(fixture.state.focused_window_surface(), Some(f1.clone()));
    assert_eq!(total_window_count(&fixture), 5);

    for cycle in 0..3 {
        fixture.state.disconnect_output(&home);
        fixture.dispatch();

        // Fallback keeps its active workspace untouched; no window lost or duplicated.
        assert_eq!(
            fixture
                .state
                .spatial
                .workspaces
                .layout
                .active_workspace(&fallback_name),
            1,
            "cycle {cycle}: fallback active workspace changed on unplug"
        );
        assert_eq!(
            tiled_surfaces(&fixture, &fallback_name, 1),
            vec![f1.clone()],
            "cycle {cycle}: fallback ws 1 must not be merged with home's ws 1"
        );
        assert_eq!(total_window_count(&fixture), 5);
        assert_eq!(fixture.state.focused_window_surface(), Some(f1.clone()));

        // Replug a fresh Output with the same identity.
        home = connect_named_output(
            &mut fixture,
            "home-output",
            "Acme",
            "Panel-X",
            "SN-42",
            1000,
        );

        assert_eq!(
            fixture
                .state
                .spatial
                .workspaces
                .layout
                .active_workspace("home-output"),
            2,
            "cycle {cycle}: home output did not restore its pre-unplug view"
        );
        assert_eq!(
            fixture
                .state
                .spatial
                .workspaces
                .layout
                .active_workspace(&fallback_name),
            1,
            "cycle {cycle}: fallback output changed its active workspace on replug"
        );
        assert_eq!(
            tiled_surfaces(&fixture, "home-output", 1),
            vec![h1.clone(), h2.clone()],
            "cycle {cycle}: home ws 1 tile order changed"
        );
        assert_eq!(
            fixture
                .state
                .spatial
                .workspaces
                .layout
                .algorithm("home-output", 1),
            LayoutAlgorithm::Master,
            "cycle {cycle}: home ws 1 algorithm lost"
        );
        assert!(
            (fixture
                .state
                .spatial
                .workspaces
                .layout
                .master_ratio("home-output", 1)
                - expected_ratio)
                .abs()
                < 1e-5,
            "cycle {cycle}: home ws 1 master ratio lost"
        );
        assert_eq!(
            tiled_surfaces(&fixture, "home-output", 2),
            vec![h3.clone()],
            "cycle {cycle}: home ws 2 window missing"
        );
        let float_tag = fixture
            .state
            .spatial
            .workspaces
            .floating_workspace
            .get(&hf)
            .expect("floating window must survive unplug/replug");
        assert_eq!(float_tag.output, "home-output");
        assert_eq!(float_tag.workspace, 1);
        assert!(
            float_tag.rect.loc.x >= 1000 - float_tag.rect.size.w
                && float_tag.rect.size.w > 0
                && float_tag.rect.size.h > 0,
            "cycle {cycle}: floating rect out of sane home bounds: {:?}",
            float_tag.rect
        );
        assert_eq!(
            tiled_surfaces(&fixture, &fallback_name, 1),
            vec![f1.clone()]
        );
        assert_eq!(total_window_count(&fixture), 5);
        assert_eq!(
            fixture.state.focused_window_surface(),
            Some(f1.clone()),
            "cycle {cycle}: focus on fallback must stay unchanged on replug"
        );
    }
}

#[test]
fn fallback_occupied_slot_conflict_separates_and_returns() {
    if run_isolated(
        "TIDEWM_WS_HOME_SLOT_CONFLICT_CHILD",
        concat!(
            module_path!(),
            "::fallback_occupied_slot_conflict_separates_and_returns"
        ),
        CLASSIC_CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let fallback_name = fixture.state.space.outputs().next().unwrap().name();
    let f1 = fixture.state.focused_window_surface().unwrap();

    let home = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-10",
        1000,
    );
    fixture.state.focus_monitor(&home);
    let h1 = add_window_with_app_id(&mut fixture, 0, None);
    assert_eq!(tiled_surfaces(&fixture, "home-output", 1), vec![h1.clone()]);

    fixture.state.disconnect_output(&home);
    fixture.dispatch();

    // Fallback ws 1 stays untouched; migrated ws 1 lands in the lowest free slot (2).
    assert_eq!(
        tiled_surfaces(&fixture, &fallback_name, 1),
        vec![f1.clone()]
    );
    assert_eq!(
        tiled_surfaces(&fixture, &fallback_name, 2),
        vec![h1.clone()]
    );

    let _home = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-10",
        1000,
    );
    assert_eq!(tiled_surfaces(&fixture, "home-output", 1), vec![h1]);
    assert_eq!(tiled_surfaces(&fixture, &fallback_name, 1), vec![f1]);
    assert!(tiled_surfaces(&fixture, &fallback_name, 2).is_empty());
}

#[test]
fn replug_identity_matches_new_connector_and_rejects_different_serial() {
    if run_isolated(
        "TIDEWM_WS_HOME_IDENTITY_CHILD",
        concat!(
            module_path!(),
            "::replug_identity_matches_new_connector_and_rejects_different_serial"
        ),
        CLASSIC_CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let fallback_name = fixture.state.space.outputs().next().unwrap().name();

    let home = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-100",
        1000,
    );
    fixture.state.focus_monitor(&home);
    let h1 = add_window_with_app_id(&mut fixture, 0, None);
    fixture.state.switch_workspace_immediate(&home, 3);
    let h2 = add_window_with_app_id(&mut fixture, 1, None);

    fixture.state.disconnect_output(&home);
    fixture.dispatch();

    // A different serial on the same connector must NOT claim home's workspaces.
    let impostor = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-OTHER",
        1000,
    );
    assert_eq!(
        fixture.state.spatial.workspaces.layout.output_of(&h1),
        Some(fallback_name.as_str())
    );
    assert_eq!(
        fixture.state.spatial.workspaces.layout.output_of(&h2),
        Some(fallback_name.as_str())
    );
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace("home-output"),
        1
    );
    fixture.state.disconnect_output(&impostor);
    fixture.dispatch();

    // The same make/model/serial on a new connector name reclaims everything.
    let _moved = connect_named_output(&mut fixture, "alt-port", "Acme", "Panel-X", "SN-100", 1000);
    assert_eq!(tiled_surfaces(&fixture, "alt-port", 1), vec![h1]);
    assert_eq!(tiled_surfaces(&fixture, "alt-port", 3), vec![h2]);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .active_workspace("alt-port"),
        3
    );
}

#[test]
fn fallback_created_workspace_stays_put_and_explicit_move_updates_home() {
    if run_isolated(
        "TIDEWM_WS_HOME_EXPLICIT_MOVE_CHILD",
        concat!(
            module_path!(),
            "::fallback_created_workspace_stays_put_and_explicit_move_updates_home"
        ),
        CLASSIC_CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let fallback = fixture.state.space.outputs().next().cloned().unwrap();
    let fallback_name = fallback.name();

    let home = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-20",
        1000,
    );
    let _third = connect_named_output(
        &mut fixture,
        "third-output",
        "Beta",
        "Panel-Y",
        "SN-30",
        2100,
    );

    fixture.state.focus_monitor(&home);
    let h1 = add_window_with_app_id(&mut fixture, 0, None);
    fixture.state.switch_workspace_immediate(&home, 2);
    let h2 = add_window_with_app_id(&mut fixture, 1, None);

    fixture.state.disconnect_output(&home);
    fixture.dispatch();

    let h1_fallback = fixture
        .state
        .spatial
        .workspaces
        .layout
        .output_of(&h1)
        .unwrap()
        .to_string();
    let h2_fallback = fixture
        .state
        .spatial
        .workspaces
        .layout
        .output_of(&h2)
        .unwrap()
        .to_string();
    assert_eq!(h1_fallback, fallback_name);
    assert_eq!(h2_fallback, fallback_name);

    // Create a brand new workspace on the fallback while home is away.
    fixture.state.focus_monitor(&fallback);
    fixture.state.switch_workspace_immediate(&fallback, 5);
    let f_new = add_window_with_app_id(&mut fixture, 2, None);

    // Explicitly move h2's displaced workspace onto third-output via the real action.
    fixture.state.activate_toplevel(&h2);
    assert_eq!(
        ipc_action(&mut fixture, "move-workspace-to-monitor:third-output")["ok"],
        true
    );
    assert_eq!(
        fixture.state.spatial.workspaces.layout.output_of(&h2),
        Some("third-output")
    );

    // Replug home: h1 returns, f_new stays on fallback, h2 stays on third-output.
    let _home = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-20",
        1000,
    );
    assert_eq!(tiled_surfaces(&fixture, "home-output", 1), vec![h1]);
    assert_eq!(tiled_surfaces(&fixture, &fallback_name, 5), vec![f_new]);
    assert_eq!(
        fixture.state.spatial.workspaces.layout.output_of(&h2),
        Some("third-output")
    );
}

#[test]
fn workspace_rule_output_binding_wins_over_home_return() {
    if run_isolated(
        "TIDEWM_WS_HOME_RULE_BOUND_CHILD",
        concat!(
            module_path!(),
            "::workspace_rule_output_binding_wins_over_home_return"
        ),
        RULE_BOUND_CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let fallback_name = fixture.state.space.outputs().next().unwrap().name();

    let home = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-50",
        1000,
    );
    fixture.state.focus_monitor(&home);
    let h1 = add_window_with_app_id(&mut fixture, 0, None);
    fixture.state.switch_workspace_immediate(&home, 2);
    let h2 = add_window_with_app_id(&mut fixture, 1, None);
    assert_eq!(tiled_surfaces(&fixture, "home-output", 2), vec![h2.clone()]);

    fixture.state.disconnect_output(&home);
    fixture.dispatch();
    assert_eq!(
        tiled_surfaces(&fixture, &fallback_name, 2),
        vec![h2.clone()]
    );

    // Replug home: unbound ws 1 returns, while ws 2 (bound to pointer-output) stays put.
    let _home = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-50",
        1000,
    );
    assert_eq!(tiled_surfaces(&fixture, "home-output", 1), vec![h1]);
    assert_eq!(tiled_surfaces(&fixture, &fallback_name, 2), vec![h2]);
    assert!(tiled_surfaces(&fixture, "home-output", 2).is_empty());
}

#[test]
fn ipc_reports_home_output_while_displaced_and_emits_workspace_changed_on_return() {
    if run_isolated(
        "TIDEWM_WS_HOME_IPC_CHILD",
        concat!(
            module_path!(),
            "::ipc_reports_home_output_while_displaced_and_emits_workspace_changed_on_return"
        ),
        CLASSIC_CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let fallback_name = fixture.state.space.outputs().next().unwrap().name();
    let f1 = fixture.state.focused_window_surface().unwrap();

    let home = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-60",
        1000,
    );
    fixture.state.focus_monitor(&home);
    let h1 = add_window_with_app_id(&mut fixture, 0, None);
    fixture.state.switch_workspace_immediate(&home, 2);
    let _h2 = add_window_with_app_id(&mut fixture, 1, None);
    fixture.state.activate_toplevel(&f1);

    // Before disconnect, no workspace carries `home_output`.
    let before = ipc_workspaces(&mut fixture);
    assert!(workspace_entry(&before, "home-output", 1)
        .unwrap()
        .get("home_output")
        .is_none());

    fixture.state.disconnect_output(&home);
    fixture.dispatch();

    let displaced_slot = fixture
        .state
        .spatial
        .workspaces
        .layout
        .workspace_of(&h1)
        .unwrap();
    let during = ipc_workspaces(&mut fixture);
    assert!(workspace_entry(&during, &fallback_name, 1)
        .unwrap()
        .get("home_output")
        .is_none());
    assert_eq!(
        workspace_entry(&during, &fallback_name, displaced_slot).unwrap()["home_output"].as_str(),
        Some("home-output")
    );
    assert_eq!(
        workspace_entry(&during, &fallback_name, 2).unwrap()["home_output"].as_str(),
        Some("home-output")
    );

    let ws_events = Rc::new(Cell::new(0usize));
    {
        let lua = &fixture.state.config_lua;
        let handlers: mlua::Table = lua.globals().get("_handlers").unwrap();
        let counter = ws_events.clone();
        let list = lua.create_table().unwrap();
        list.push(
            lua.create_function(move |_, ()| {
                counter.set(counter.get() + 1);
                Ok(())
            })
            .unwrap(),
        )
        .unwrap();
        handlers.set("workspace-changed", list).unwrap();
    }

    let _home = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-60",
        1000,
    );
    assert_eq!(
        ws_events.get(),
        1,
        "reconnecting home output must emit workspace-changed when restoring its view"
    );

    let after = ipc_workspaces(&mut fixture);
    for (out, ws) in [
        (fallback_name.as_str(), 1),
        ("home-output", 1),
        ("home-output", 2),
    ] {
        assert!(
            workspace_entry(&after, out, ws)
                .unwrap()
                .get("home_output")
                .is_none(),
            "returned workspace ({out}, {ws}) must not report home_output"
        );
    }
}

#[test]
fn scroll_engine_preserves_column_order_and_widths_across_unplug_replug() {
    if run_isolated(
        "TIDEWM_WS_HOME_SCROLL_CHILD",
        concat!(
            module_path!(),
            "::scroll_engine_preserves_column_order_and_widths_across_unplug_replug"
        ),
        SCROLL_CONFIG,
    ) {
        return;
    }

    let (mut fixture, _) = Fixture::with_window();
    let fallback_name = fixture.state.space.outputs().next().unwrap().name();
    let f1 = fixture.state.focused_window_surface().unwrap();

    let home = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-70",
        1000,
    );
    fixture.state.focus_monitor(&home);
    let h1 = add_window_with_app_id(&mut fixture, 0, None);
    let h2 = add_window_with_app_id(&mut fixture, 1, None);
    let h3 = add_window_with_app_id(&mut fixture, 2, None);

    fixture
        .state
        .spatial
        .workspaces
        .layout
        .scroll
        .resize(h2.clone(), 0.72);
    fixture.state.retile();

    let expected_columns = fixture
        .state
        .spatial
        .workspaces
        .layout
        .scroll_columns("home-output", 1);
    assert_eq!(expected_columns.len(), 3);
    assert_eq!(expected_columns[0].windows, vec![h1.clone()]);
    assert_eq!(expected_columns[1].windows, vec![h2.clone()]);
    assert_eq!(expected_columns[2].windows, vec![h3.clone()]);
    assert!((expected_columns[1].width - 0.72).abs() < 1e-6);

    fixture.state.disconnect_output(&home);
    fixture.dispatch();
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .scroll_columns(&fallback_name, 1)
            .len(),
        1,
        "fallback ws 1 must not merge Scroll columns from home"
    );

    let _home = connect_named_output(
        &mut fixture,
        "home-output",
        "Acme",
        "Panel-X",
        "SN-70",
        1000,
    );
    let restored = fixture
        .state
        .spatial
        .workspaces
        .layout
        .scroll_columns("home-output", 1);
    assert_eq!(restored.len(), 3);
    assert_eq!(restored[0].windows, vec![h1]);
    assert_eq!(restored[1].windows, vec![h2]);
    assert_eq!(restored[2].windows, vec![h3]);
    assert!((restored[1].width - 0.72).abs() < 1e-6);
    assert_eq!(
        fixture
            .state
            .spatial
            .workspaces
            .layout
            .scroll_columns(&fallback_name, 1)[0]
            .windows,
        vec![f1]
    );
}

#[path = "mirror_test.rs"]
mod mirror_test;
