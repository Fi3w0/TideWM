//! Monitor mirroring: a mirrored target leaves the desktop like an unplugged
//! monitor and comes back with its workspaces, bad requests are refused,
//! and config-owned mirrors follow the outputs that appear and go.

use smithay::{
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
};

use crate::handlers::{
    pointer_fixture::{run_isolated, Fixture},
    workspace_actions_test::add_window_with_app_id,
};
use crate::{
    capture::CaptureCompletion, ipc::test_response, state::output_heads::mirror::MirrorOrigin,
};

const CONFIG: &str = "\
engine = classic
welcome_hint = false
water_effects = false
gaps = 0
workspace_count = 4
animations {
 enabled = false
}
";

const MIRROR_CONFIG: &str = "\
engine = classic
welcome_hint = false
water_effects = false
gaps = 0
workspace_count = 4
animations {
 enabled = false
}
output mon-b {
 mirror = pointer-output
}
";

const MIRROR_FIRST_CONFIG: &str = "\
engine = classic
welcome_hint = false
water_effects = false
gaps = 0
workspace_count = 4
animations {
 enabled = false
}
output pointer-output {
 mirror = late-source
}
";

fn connect(fixture: &mut Fixture, name: &str, x: i32) -> Output {
    let output = Output::new(
        name.into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "Acme".into(),
            model: "Panel".into(),
            serial_number: format!("SN-{name}"),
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

fn outputs_in_space(fixture: &Fixture) -> Vec<String> {
    fixture.state.space.outputs().map(Output::name).collect()
}

fn tiled(fixture: &Fixture, output: &str, workspace: u32) -> Vec<WlSurface> {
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

fn mirror(fixture: &mut Fixture, target: &str, source: &str) -> Result<(), String> {
    fixture
        .state
        .mirror_output(target, source, MirrorOrigin::Runtime)
}

#[test]
fn mirroring_removes_the_target_from_the_desktop_and_unmirroring_returns_it() {
    if run_isolated(
        "TIDEWM_MIRROR_LAYOUT_CHILD",
        concat!(
            module_path!(),
            "::mirroring_removes_the_target_from_the_desktop_and_unmirroring_returns_it"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let base = fixture.state.space.outputs().next().cloned().unwrap();
    let base_window = fixture.state.focused_window_surface().unwrap();
    let second = connect(&mut fixture, "mon-b", 1000);
    fixture.state.focus_monitor(&second);
    let second_window = add_window_with_app_id(&mut fixture, 0, None);
    assert_eq!(tiled(&fixture, "mon-b", 1), vec![second_window.clone()]);

    mirror(&mut fixture, "mon-b", "pointer-output").unwrap();
    fixture.dispatch();
    assert_eq!(outputs_in_space(&fixture), vec!["pointer-output"]);
    assert!(fixture.state.is_mirror_target(&second));
    assert_eq!(fixture.state.mirror_source_of(&second), Some(base.clone()));
    assert_eq!(fixture.state.mirror_targets_of(&base), vec![second.clone()]);
    // Nothing was lost: the mirrored monitor's workspace moved whole to the
    // fallback, into the lowest free slot, and the fallback's own stayed put.
    assert_eq!(
        tiled(&fixture, "pointer-output", 1),
        vec![base_window.clone()]
    );
    assert_eq!(
        tiled(&fixture, "pointer-output", 2),
        vec![second_window.clone()]
    );

    // The mirrored monitor stays listed, with what it shows.
    let listed = test_response(&mut fixture.state, r#"{"request":"outputs"}"#);
    let entries = listed["data"].as_array().unwrap();
    let find = |name: &str| entries.iter().find(|entry| entry["name"] == name).unwrap();
    assert_eq!(find("mon-b")["mirror_of"], "pointer-output");
    assert!(find("pointer-output")["mirror_of"].is_null());
    assert!(find("mon-b")["active_workspace"].is_null());

    // Mirroring the same pair again changes nothing, and the one frame
    // asked of the source stays one.
    mirror(&mut fixture, "mon-b", "pointer-output").unwrap();
    assert_eq!(fixture.state.mirrored_outputs().count(), 1);
    fixture.state.queue_mirror_frames_for(&base, false);
    let queued = fixture
        .state
        .pending_captures
        .iter()
        .filter(|capture| matches!(capture.completion, CaptureCompletion::Mirror { .. }))
        .count();
    assert_eq!(queued, 1);

    fixture.state.unmirror_output("mon-b").unwrap();
    fixture.dispatch();
    assert_eq!(outputs_in_space(&fixture), vec!["pointer-output", "mon-b"]);
    assert!(!fixture.state.is_mirror_target(&second));
    // The workspace came home with its window.
    assert_eq!(tiled(&fixture, "mon-b", 1), vec![second_window]);
    assert_eq!(tiled(&fixture, "pointer-output", 1), vec![base_window]);
    assert!(fixture.state.unmirror_output("mon-b").is_err());
}

#[test]
fn bad_mirror_requests_are_refused_and_change_nothing() {
    if run_isolated(
        "TIDEWM_MIRROR_REFUSE_CHILD",
        concat!(
            module_path!(),
            "::bad_mirror_requests_are_refused_and_change_nothing"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    connect(&mut fixture, "mon-b", 1000);
    connect(&mut fixture, "mon-c", 2000);
    fixture
        .state
        .create_virtual_output(
            Some("virt".into()),
            (800, 600),
            None,
            crate::state::VirtualOutputOrigin::Runtime,
        )
        .unwrap();
    let before = outputs_in_space(&fixture);

    assert!(mirror(&mut fixture, "mon-b", "mon-b").is_err(), "self");
    assert!(
        mirror(&mut fixture, "nope", "mon-b").is_err(),
        "unknown target"
    );
    assert!(
        mirror(&mut fixture, "mon-b", "nope").is_err(),
        "unknown source"
    );
    assert!(
        mirror(&mut fixture, "virt", "mon-b").is_err(),
        "virtual target"
    );
    assert_eq!(outputs_in_space(&fixture), before);
    assert_eq!(fixture.state.mirrored_outputs().count(), 0);

    // A virtual output can be a source.
    mirror(&mut fixture, "mon-b", "virt").unwrap();
    fixture.state.unmirror_output("mon-b").unwrap();

    mirror(&mut fixture, "mon-b", "pointer-output").unwrap();
    // A mirror cannot be a source, so chains and cycles cannot form.
    assert!(
        mirror(&mut fixture, "mon-c", "mon-b").is_err(),
        "mirror as source"
    );
    assert!(
        mirror(&mut fixture, "pointer-output", "mon-b").is_err(),
        "cycle"
    );
    // A source cannot become a target while it is shown elsewhere.
    assert!(mirror(&mut fixture, "pointer-output", "mon-c").is_err());
    assert_eq!(fixture.state.mirrored_outputs().count(), 1);
    assert_eq!(
        outputs_in_space(&fixture),
        vec!["pointer-output", "mon-c", "virt"]
    );

    // Switching a mirror to another source keeps the layout as it is.
    mirror(&mut fixture, "mon-b", "mon-c").unwrap();
    let (_, source) = fixture.state.mirrored_outputs().next().unwrap();
    assert_eq!(source.name(), "mon-c");
    assert_eq!(
        outputs_in_space(&fixture),
        vec!["pointer-output", "mon-c", "virt"]
    );
}

#[test]
fn a_leaving_source_or_target_cleans_up() {
    if run_isolated(
        "TIDEWM_MIRROR_LEAVE_CHILD",
        concat!(module_path!(), "::a_leaving_source_or_target_cleans_up"),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let target = connect(&mut fixture, "mon-b", 1000);
    let source = connect(&mut fixture, "mon-c", 2000);

    // The source leaves: the target is back on the desktop.
    mirror(&mut fixture, "mon-b", "mon-c").unwrap();
    assert!(!outputs_in_space(&fixture).contains(&"mon-b".to_string()));
    fixture.state.disconnect_output(&source);
    fixture.dispatch();
    assert_eq!(fixture.state.mirrored_outputs().count(), 0);
    assert!(outputs_in_space(&fixture).contains(&"mon-b".to_string()));

    // The target leaves while mirroring: its entry goes and the source stays.
    let source = connect(&mut fixture, "mon-c", 2000);
    mirror(&mut fixture, "mon-b", "mon-c").unwrap();
    fixture.state.disconnect_output(&target);
    fixture.dispatch();
    assert_eq!(fixture.state.mirrored_outputs().count(), 0);
    assert!(fixture.state.mirror_targets_of(&source).is_empty());
    assert_eq!(outputs_in_space(&fixture), vec!["pointer-output", "mon-c"]);
}

#[test]
fn a_config_mirror_follows_the_outputs_and_a_reload_asks_again() {
    if run_isolated(
        "TIDEWM_MIRROR_CONFIG_CHILD",
        concat!(
            module_path!(),
            "::a_config_mirror_follows_the_outputs_and_a_reload_asks_again"
        ),
        MIRROR_CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    // The monitor appears after its source: the block takes effect at once.
    let target = connect(&mut fixture, "mon-b", 1000);
    assert!(fixture.state.is_mirror_target(&target));
    assert_eq!(outputs_in_space(&fixture), vec!["pointer-output"]);

    // Undoing it by hand lasts until the next reload.
    fixture.state.unmirror_output("mon-b").unwrap();
    fixture.state.reconcile_config_mirrors();
    assert!(!fixture.state.is_mirror_target(&target));
    fixture.state.reconcile_config_virtual_outputs();
    assert!(fixture.state.is_mirror_target(&target));

    // The source going away frees the monitor; it mirrors again on return.
    let base = fixture.state.space.outputs().next().cloned().unwrap();
    fixture.state.disconnect_output(&base);
    assert!(!fixture.state.is_mirror_target(&target));
    assert!(outputs_in_space(&fixture).contains(&"mon-b".to_string()));
}

#[test]
fn a_config_mirror_waits_for_a_source_that_is_not_there_yet() {
    if run_isolated(
        "TIDEWM_MIRROR_WAIT_CHILD",
        concat!(
            module_path!(),
            "::a_config_mirror_waits_for_a_source_that_is_not_there_yet"
        ),
        MIRROR_FIRST_CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    fixture.state.reconcile_config_mirrors();
    assert_eq!(fixture.state.mirrored_outputs().count(), 0);
    connect(&mut fixture, "late-source", 1000);
    assert_eq!(fixture.state.mirrored_outputs().count(), 1);
    assert_eq!(outputs_in_space(&fixture), vec!["late-source"]);
}
