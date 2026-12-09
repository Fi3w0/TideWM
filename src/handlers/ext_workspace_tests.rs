//! ext-workspace-v1 activation batching, engine and lock gates.

use super::{queue_activation, MAX_PENDING_ACTIVATIONS};
use crate::handlers::pointer_fixture::{run_isolated, string, Fixture, NEXT_ID};

fn entry(output: &str, workspace: u32) -> (String, u32) {
    (output.to_string(), workspace)
}

#[test]
fn activations_are_applied_in_the_order_they_arrived() {
    let mut pending = Vec::new();
    assert!(queue_activation(&mut pending, entry("DP-1", 2)));
    assert!(queue_activation(&mut pending, entry("HDMI-A-1", 1)));
    assert!(queue_activation(&mut pending, entry("DP-2", 3)));
    assert_eq!(
        pending,
        vec![entry("DP-1", 2), entry("HDMI-A-1", 1), entry("DP-2", 3)]
    );
}

#[test]
fn a_later_activation_for_an_output_replaces_the_earlier_one() {
    let mut pending = Vec::new();
    assert!(queue_activation(&mut pending, entry("DP-1", 2)));
    assert!(queue_activation(&mut pending, entry("HDMI-A-1", 1)));
    assert!(queue_activation(&mut pending, entry("DP-1", 3)));
    assert_eq!(pending, vec![entry("HDMI-A-1", 1), entry("DP-1", 3)]);
}

#[test]
fn a_batch_is_capped_and_the_overflow_is_dropped() {
    let mut pending = Vec::new();
    for output in 0..MAX_PENDING_ACTIVATIONS {
        assert!(queue_activation(
            &mut pending,
            entry(&format!("out-{output}"), 1)
        ));
    }
    assert_eq!(pending.len(), MAX_PENDING_ACTIVATIONS);
    assert!(!queue_activation(&mut pending, entry("one-more", 1)));
    assert_eq!(pending.len(), MAX_PENDING_ACTIVATIONS);
    // An output already in the batch can still change its target.
    assert!(queue_activation(&mut pending, entry("out-0", 2)));
    assert_eq!(pending.len(), MAX_PENDING_ACTIVATIONS);
    assert_eq!(pending.last(), Some(&entry("out-0", 2)));
}

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nworkspace_count = 4\nauto_back_and_forth = true\nanimations {\n enabled = false\n}\n";
const OUTPUT: &str = "pointer-output";

fn wire_string(body: &[u8]) -> String {
    let length = u32::from_ne_bytes(body[..4].try_into().unwrap()) as usize;
    String::from_utf8(body[4..4 + length - 1].to_vec()).unwrap()
}

/// Binds a fresh `ext_workspace_manager_v1` as client object `id` through
/// the registry at `registry`, and returns each workspace's handle as
/// `(name, object id)`.
fn bind_manager(fixture: &mut Fixture, registry: u32, name: u32, id: u32) -> Vec<(String, u32)> {
    let mut tail = string("ext_workspace_manager_v1");
    tail.extend_from_slice(&1u32.to_ne_bytes());
    tail.extend_from_slice(&id.to_ne_bytes());
    fixture.request(registry, 0, &[name], &tail);
    let events = fixture.dispatch();
    // `workspace` (opcode 1) announces each handle; the handle's own
    // `name` (opcode 1) event follows.
    let handles: Vec<u32> = events
        .iter()
        .filter(|(object, opcode, _)| (*object, *opcode) == (id, 1))
        .map(|(_, _, body)| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        .collect();
    handles
        .into_iter()
        .map(|handle| {
            let name = events
                .iter()
                .find(|(object, opcode, _)| (*object, *opcode) == (handle, 1))
                .map(|(_, _, body)| wire_string(body))
                .expect("every workspace handle is named");
            (name, handle)
        })
        .collect()
}

fn handle(handles: &[(String, u32)], name: &str) -> u32 {
    handles
        .iter()
        .find(|(candidate, _)| candidate == name)
        .unwrap_or_else(|| panic!("workspace {name} not advertised: {handles:?}"))
        .1
}

/// A client with a registry at `NEXT_ID` and the manager global's name.
fn registry_with_manager(fixture: &mut Fixture) -> (u32, u32) {
    fixture.state.refresh_ext_workspaces();
    fixture.request(1, 1, &[NEXT_ID], &[]);
    let name = fixture
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            ((object, opcode) == (NEXT_ID, 0)
                && wire_string(&body[4..]) == "ext_workspace_manager_v1")
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("ext_workspace_manager_v1 is advertised");
    (NEXT_ID, name)
}

fn active_workspace(fixture: &Fixture) -> u32 {
    fixture
        .state
        .spatial
        .workspaces
        .layout
        .active_workspace(OUTPUT)
}

#[test]
fn activate_waits_for_commit_and_stop_drops_the_batch() {
    if run_isolated(
        "TIDEWM_TEST_EXT_WORKSPACE_COMMIT",
        concat!(
            module_path!(),
            "::activate_waits_for_commit_and_stop_drops_the_batch"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let (registry, name) = registry_with_manager(&mut fixture);
    let manager = registry + 1;
    let handles = bind_manager(&mut fixture, registry, name, manager);
    assert_eq!(active_workspace(&fixture), 1);

    // Two activations for the same output: the last one
    // wins, and nothing happens before the commit.
    fixture.request(handle(&handles, "2"), 1, &[], &[]);
    fixture.request(handle(&handles, "3"), 1, &[], &[]);
    fixture.dispatch();
    assert_eq!(
        active_workspace(&fixture),
        1,
        "activate alone must not switch workspaces"
    );
    fixture.request(manager, 0, &[], &[]); // commit
    fixture.dispatch();
    assert_eq!(active_workspace(&fixture), 3, "commit applies the batch");

    // A stopped manager's queued batch is dropped, never applied.
    fixture.request(handle(&handles, "4"), 1, &[], &[]);
    fixture.dispatch();
    fixture.request(manager, 1, &[], &[]); // stop
    fixture.dispatch();
    assert_eq!(active_workspace(&fixture), 3);
    assert!(fixture.state.ext_workspace_state.pending.is_empty());
    assert!(fixture.state.ext_workspace_state.managers.is_empty());
}

#[test]
fn a_repeated_activate_does_not_bounce_back_with_auto_back_and_forth() {
    if run_isolated(
        "TIDEWM_TEST_EXT_WORKSPACE_REPEAT",
        concat!(
            module_path!(),
            "::a_repeated_activate_does_not_bounce_back_with_auto_back_and_forth"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let (registry, name) = registry_with_manager(&mut fixture);
    let manager = registry + 1;
    let handles = bind_manager(&mut fixture, registry, name, manager);

    fixture.request(handle(&handles, "2"), 1, &[], &[]);
    fixture.request(handle(&handles, "2"), 1, &[], &[]);
    fixture.request(manager, 0, &[], &[]);
    fixture.dispatch();
    assert_eq!(active_workspace(&fixture), 2);
}

#[test]
fn each_manager_commits_its_own_activations() {
    if run_isolated(
        "TIDEWM_TEST_EXT_WORKSPACE_TWO_MANAGERS",
        concat!(module_path!(), "::each_manager_commits_its_own_activations"),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let (registry, name) = registry_with_manager(&mut fixture);
    let first = registry + 1;
    let second = registry + 2;
    let _first_handles = bind_manager(&mut fixture, registry, name, first);
    let second_handles = bind_manager(&mut fixture, registry, name, second);

    // The same client's second manager owns its handles: activating one
    // and committing that manager switches, even with the first live.
    fixture.request(handle(&second_handles, "2"), 1, &[], &[]);
    fixture.request(second, 0, &[], &[]);
    fixture.dispatch();
    assert_eq!(active_workspace(&fixture), 2);

    // Stopping the first manager leaves the second fully working.
    fixture.request(first, 1, &[], &[]);
    fixture.dispatch();
    fixture.request(handle(&second_handles, "3"), 1, &[], &[]);
    fixture.request(second, 0, &[], &[]);
    fixture.dispatch();
    assert_eq!(active_workspace(&fixture), 3);
}

const OCEAN_CONFIG: &str = "engine = ocean\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nworkspace_count = 3\nanimations {\n enabled = false\n}\nocean {\n camera_animation_ms = 0\n}\nworkspace_rule {\n workspace = 2\n on_created_empty = \"true\"\n}\n";

#[test]
fn ocean_advertises_app_slots_and_activate_jumps_to_the_slot() {
    if run_isolated(
        "TIDEWM_TEST_EXT_WORKSPACE_OCEAN_SLOTS",
        concat!(
            module_path!(),
            "::ocean_advertises_app_slots_and_activate_jumps_to_the_slot"
        ),
        OCEAN_CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    assert_eq!(
        fixture.state.spatial.engine.ownership(),
        crate::config::SpatialOwnership::Ocean
    );
    let (registry, name) = registry_with_manager(&mut fixture);
    let manager = registry + 1;
    // One open app is one slot, not the configured Classic `1..=3`.
    let handles = bind_manager(&mut fixture, registry, name, manager);
    assert_eq!(handles.len(), 1, "{handles:?}");
    let slot = handle(&handles, "1");

    // Activating the slot goes through the engine-aware switch: the camera
    // centres on the app, and no Classic workspace switch happens.
    fixture.state.spatial.ocean.set_camera_origin(
        OUTPUT,
        crate::ocean::OceanPoint {
            x: 50_000.0,
            y: 50_000.0,
        },
    );
    let before = fixture.state.spatial.ocean.camera(OUTPUT).origin;
    fixture.request(slot, 1, &[], &[]);
    fixture.request(manager, 0, &[], &[]);
    fixture.dispatch();
    assert_ne!(fixture.state.spatial.ocean.camera(OUTPUT).origin, before);
    assert_eq!(active_workspace(&fixture), 1);
    assert!(
        fixture
            .state
            .spatial
            .workspaces
            .workspace_created_empty_fired
            .is_empty(),
        "activate under Ocean must not run a Classic on_created_empty command"
    );

    // A stale Classic handle number past the last slot switches nothing.
    let before = fixture.state.spatial.ocean.camera(OUTPUT).origin;
    fixture
        .state
        .run_action(crate::config::Action::SwitchWorkspaceOn(
            OUTPUT.to_owned(),
            crate::config::WorkspaceRef::Number(2),
        ));
    assert_eq!(fixture.state.spatial.ocean.camera(OUTPUT).origin, before);
    assert!(fixture
        .state
        .spatial
        .workspaces
        .workspace_created_empty_fired
        .is_empty());
}

#[test]
fn the_engine_switch_re_advertises_ocean_slots_and_classic_workspaces() {
    if run_isolated(
        "TIDEWM_TEST_EXT_WORKSPACE_ENGINE_SWITCH",
        concat!(
            module_path!(),
            "::the_engine_switch_re_advertises_ocean_slots_and_classic_workspaces"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let (registry, name) = registry_with_manager(&mut fixture);
    let manager = registry + 1;
    let handles = bind_manager(&mut fixture, registry, name, manager);
    assert_eq!(handles.len(), 4);

    assert!(fixture
        .state
        .migrate_spatial_engine(crate::config::SpatialEngine::Ocean));
    fixture.dispatch();
    // The Classic list is gone. A live migration does not rebuild the app
    // order (windows opened before the switch have no slot, for the slot
    // keys too), so no slot is advertised until the next window opens.
    assert!(fixture
        .state
        .ext_workspace_state
        .groups
        .iter()
        .all(|group| group.workspaces.is_empty()));

    // A handle the client has not yet dropped switches no Classic workspace.
    let before = active_workspace(&fixture);
    fixture.request(handle(&handles, "3"), 1, &[], &[]);
    fixture.request(manager, 0, &[], &[]);
    fixture.dispatch();
    assert_eq!(active_workspace(&fixture), before);

    // Back in Classic the workspaces return.
    assert!(fixture
        .state
        .migrate_spatial_engine(crate::config::SpatialEngine::Classic));
    assert!(fixture
        .state
        .ext_workspace_state
        .groups
        .iter()
        .all(|group| group.workspaces.len() == 4));
}

#[test]
fn activation_is_ignored_while_locked() {
    if run_isolated(
        "TIDEWM_TEST_EXT_WORKSPACE_LOCKED",
        concat!(module_path!(), "::activation_is_ignored_while_locked"),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let (registry, name) = registry_with_manager(&mut fixture);
    let manager = registry + 1;
    let handles = bind_manager(&mut fixture, registry, name, manager);

    fixture.state.session_lock = crate::state::SessionLock::Locked;
    fixture.request(handle(&handles, "2"), 1, &[], &[]);
    fixture.request(manager, 0, &[], &[]);
    fixture.dispatch();
    assert_eq!(active_workspace(&fixture), 1, "locked session switched");

    fixture.state.session_lock = crate::state::SessionLock::Unlocked;
    fixture.request(handle(&handles, "2"), 1, &[], &[]);
    fixture.request(manager, 0, &[], &[]);
    fixture.dispatch();
    assert_eq!(active_workspace(&fixture), 2);
}
