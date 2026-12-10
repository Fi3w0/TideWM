//! Real xdg-shell windows carried through live engine changes on two
//! simulated outputs; no native seat. Pins the transition invariants in
//! `.hermes/worklogs/spatial-invariants.md`.
use super::floating_placement_test::{string, Fixture};
use crate::{config::SpatialEngine, state::ClientState, Tide};
use smithay::{
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::EventLoop,
        wayland_server::{protocol::wl_surface::WlSurface, Display, Resource},
    },
    utils::{Logical, Rectangle, SERIAL_COUNTER},
    wayland::compositor::CompositorClientState,
};
use std::{
    collections::BTreeMap,
    os::unix::{fs::PermissionsExt, net::UnixStream},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Where one window lives, independent of the engine that owns it.
#[derive(Debug, Clone, PartialEq)]
enum Owner {
    Tiled {
        output: String,
        workspace: u32,
    },
    Floating {
        output: String,
        workspace: u32,
        rect: Rectangle<i32, Logical>,
    },
    OceanTiled,
    OceanFloating,
    /// An inactive tab: owned by its group, not by a tree.
    Parked,
}

#[derive(Debug, Clone, PartialEq)]
struct Membership {
    owner: Owner,
    pinned: bool,
    fullscreen_output: Option<String>,
    group: Option<Vec<String>>,
}

fn owners(state: &Tide, surface: &WlSurface) -> Vec<Owner> {
    let mut found = Vec::new();
    if state.spatial.workspaces.layout.contains(surface) {
        found.push(Owner::Tiled {
            output: state
                .spatial
                .workspaces
                .layout
                .output_of(surface)
                .unwrap()
                .to_string(),
            workspace: state
                .spatial
                .workspaces
                .layout
                .workspace_of(surface)
                .unwrap(),
        });
    }
    if let Some(tag) = state.spatial.workspaces.floating_workspace.get(surface) {
        found.push(Owner::Floating {
            output: tag.output.clone(),
            workspace: tag.workspace,
            rect: tag.rect,
        });
    }
    if state.spatial.ocean.is_tiled(surface) {
        found.push(Owner::OceanTiled);
    }
    if state.spatial.ocean.floating_rect(surface).is_some() {
        found.push(Owner::OceanFloating);
    }
    if found.is_empty()
        && state
            .group_of(surface)
            .is_some_and(|g| state.groups[g].members[state.groups[g].active].surface != *surface)
    {
        found.push(Owner::Parked);
    }
    found
}

fn snapshot(state: &Tide, windows: &[(&str, WlSurface)]) -> BTreeMap<String, Membership> {
    windows
        .iter()
        .map(|(name, surface)| {
            let found = owners(state, surface);
            assert_eq!(
                found.len(),
                1,
                "{name} must have exactly one spatial owner under {:?}: {found:?}",
                state.spatial.engine
            );
            let group = state.group_of(surface).map(|g| {
                let mut members: Vec<String> = state.groups[g]
                    .members
                    .iter()
                    .filter_map(|m| {
                        windows
                            .iter()
                            .find(|(_, s)| *s == m.surface)
                            .map(|(n, _)| n.to_string())
                    })
                    .collect();
                members.sort();
                members
            });
            (
                name.to_string(),
                Membership {
                    owner: found[0].clone(),
                    pinned: state.window_is_pinned(surface),
                    fullscreen_output: state.fullscreen.get(surface).map(|e| e.output.clone()),
                    group,
                },
            )
        })
        .collect()
}

/// Re-runs `test` in a child process with private XDG directories holding
/// `config`, so no test touches the real session. Returns true in the
/// parent, after the child passed and printed `marker`.
fn run_isolated(test: &str, config: &str, marker: &str) -> bool {
    run_isolated_in(module_path!(), test, config, marker)
}

/// `run_isolated` for a test in another module; `module` is that module's
/// `module_path!()`.
pub(super) fn run_isolated_in(module: &str, test: &str, config: &str, marker: &str) -> bool {
    const CHILD: &str = "TIDEWM_ENGINE_TRANSITION_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        return false;
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("tidewm-engine-test-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(root.join("config/tidewm")).unwrap();
    std::fs::create_dir(root.join("runtime")).unwrap();
    std::fs::set_permissions(root.join("runtime"), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(root.join("config/tidewm/config.wave"), config).unwrap();
    let log = std::fs::File::create(root.join("child.log")).unwrap();
    let test_name = format!("{module}::{test}");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            test_name.split_once("::").unwrap().1,
            "--nocapture",
        ])
        .env(CHILD, "1")
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .spawn()
        .unwrap();
    // A deadlock in a migration must fail instead of hanging the suite.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            break None;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let output = std::fs::read_to_string(root.join("child.log")).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    assert!(status.is_some(), "engine migration hung: {output}");
    assert!(status.unwrap().success(), "{output}");
    assert!(output.contains("running 1 test"), "{output}");
    assert!(output.contains(marker), "{output}");
    true
}

/// A compositor with outputs A and B (1200x900, side by side) and one bound
/// client.
pub(super) fn two_output_fixture() -> Fixture {
    let mut event_loop = EventLoop::try_new().unwrap();
    let state = Tide::new(&mut event_loop, Display::new().unwrap(), "winit");
    let (server, peer) = UnixStream::pair().unwrap();
    state
        .display_handle
        .clone()
        .insert_client(
            server,
            Arc::new(ClientState {
                compositor_state: CompositorClientState::default(),
                security_context: None,
                disconnect_sender: None,
                peer: None,
            }),
        )
        .unwrap();
    peer.set_nonblocking(true).unwrap();
    let mut f = Fixture {
        event_loop,
        state,
        peer,
        next_id: 7,
    };
    for (i, name) in ["A", "B"].into_iter().enumerate() {
        let o = Output::new(
            name.into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "test".into(),
                model: "test".into(),
                serial_number: "test".into(),
            },
        );
        o.change_current_state(
            Some(Mode {
                size: (1200, 900).into(),
                refresh: 60_000,
            }),
            None,
            Some(Scale::Integer(1)),
            None,
        );
        o.create_global::<Tide>(&f.state.display_handle);
        f.state.space.map_output(&o, (i as i32 * 1200, 0));
    }
    f.state.retile();
    f.request(1, 1, &[2], &[]);
    let globals = f.dispatch();
    for (interface, id) in [
        ("wl_compositor", 3u32),
        ("xdg_wm_base", 4),
        ("wp_single_pixel_buffer_manager_v1", 5),
        ("wp_viewporter", 6),
    ] {
        let name = globals
            .iter()
            .find_map(|(object, op, body)| {
                if (*object, *op) != (2, 0) {
                    return None;
                }
                let len = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
                (std::str::from_utf8(&body[8..8 + len - 1]).unwrap() == interface)
                    .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
            })
            .unwrap();
        let mut tail = string(interface);
        tail.extend_from_slice(
            &(if interface == "wl_compositor" {
                4u32
            } else {
                1u32
            })
            .to_ne_bytes(),
        );
        tail.extend_from_slice(&id.to_ne_bytes());
        f.request(2, 0, &[name], &tail);
    }
    f.dispatch();
    f
}

/// Maps a toplevel and returns its surface. Hidden-workspace windows are
/// not in `Space`; the foreign-toplevel registry holds every mapped one.
fn map(f: &mut Fixture, app: &str) -> WlSurface {
    let id = f.window(app, None, (400, 300));
    f.state
        .foreign_toplevels
        .keys()
        .find(|s| s.id().protocol_id() == id)
        .cloned()
        .unwrap()
}

const ROUND_TRIP_CONFIG: &str = r#"engine = classic
welcome_hint = false
water_effects = false
gaps = 8
animations {
 enabled = false
}
rule {
 app_id = a
 output = A
}
rule {
 app_id = deep
 output = A
 workspace = 2
}
rule {
 app_id = b
 output = B
}
rule {
 app_id = float
 output = A
 float = true
 position = "100x120"
 size = "400x300"
}
rule {
 app_id = pin
 output = A
 pin = true
 position = "700x500"
 size = "300x200"
}
"#;

#[test]
fn engine_round_trip_keeps_membership_focus_and_floating_geometry() {
    if run_isolated(
        "engine_round_trip_keeps_membership_focus_and_floating_geometry",
        ROUND_TRIP_CONFIG,
        "engine transitions checked: 6",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let mut windows = Vec::new();
    for name in ["a", "a", "deep", "b", "float", "pin"] {
        windows.push((name, map(&mut f, name)));
    }
    let windows: Vec<(&str, WlSurface)> = windows
        .into_iter()
        .enumerate()
        .map(|(i, (name, surface))| {
            (
                match (name, i) {
                    ("a", 0) => "a1",
                    ("a", _) => "a2",
                    (other, _) => other,
                },
                surface,
            )
        })
        .collect();
    let surface = |name: &str| windows.iter().find(|(n, _)| *n == name).unwrap().1.clone();

    // a1 + a2 share one tab group; b is fullscreen on B.
    f.state
        .focus_window(Some(surface("a2")), SERIAL_COUNTER.next_serial());
    f.state.run_action(crate::config::Action::GroupDirection(
        crate::config::Direction::Left,
    ));
    f.dispatch();
    assert!(f.state.group_of(&surface("a1")).is_some());
    f.state
        .focus_window(Some(surface("b")), SERIAL_COUNTER.next_serial());
    f.state.run_action(crate::config::Action::ToggleFullscreen);
    f.dispatch();
    assert!(f.state.fullscreen.contains_key(&surface("b")));
    f.state
        .focus_window(Some(surface("float")), SERIAL_COUNTER.next_serial());
    f.dispatch();

    let initial = snapshot(&f.state, &windows);
    assert_eq!(
        initial["float"].owner,
        Owner::Floating {
            output: "A".into(),
            workspace: 1,
            rect: Rectangle::new((100, 120).into(), (400, 300).into()),
        }
    );
    assert!(initial["pin"].pinned);
    assert_eq!(initial["b"].fullscreen_output.as_deref(), Some("B"));
    assert_eq!(
        initial["deep"].owner,
        Owner::Tiled {
            output: "A".into(),
            workspace: 2
        }
    );

    let mut current = SpatialEngine::Classic;
    let mut checked = 0;
    for target in [
        SpatialEngine::Ocean,
        SpatialEngine::Scroll,
        SpatialEngine::Classic,
        SpatialEngine::Scroll,
        SpatialEngine::Ocean,
        SpatialEngine::Classic,
    ] {
        assert!(
            f.state.migrate_spatial_engine(target),
            "{current:?} -> {target:?}"
        );
        f.dispatch();
        assert_eq!(f.state.spatial.engine, target);
        let now = snapshot(&f.state, &windows);
        let step = format!("{current:?} -> {target:?}");
        assert_eq!(
            f.state.focused_window_surface(),
            Some(surface("float")),
            "focus after {step}"
        );
        for (name, before) in &initial {
            let after = &now[name];
            assert_eq!(after.pinned, before.pinned, "{name} pin after {step}");
            assert_eq!(
                after.fullscreen_output, before.fullscreen_output,
                "{name} fullscreen after {step}"
            );
            assert_eq!(after.group, before.group, "{name} group after {step}");
            let floating =
                |owner: &Owner| matches!(owner, Owner::Floating { .. } | Owner::OceanFloating);
            assert_eq!(
                floating(&after.owner),
                floating(&before.owner),
                "{name} floating after {step}: {:?}",
                after.owner
            );
            if target == SpatialEngine::Ocean {
                assert!(
                    !matches!(after.owner, Owner::Tiled { .. } | Owner::Floating { .. }),
                    "{name} kept workspace ownership under Ocean: {:?}",
                    after.owner
                );
            } else if current != SpatialEngine::Ocean {
                // Classic <-> Scroll share durable workspace membership.
                assert_eq!(after, before, "{name} after {step}");
            }
        }
        if target != SpatialEngine::Ocean {
            // Workspace membership after any round trip, including through
            // Ocean, comes back exactly as it started.
            assert_eq!(now, initial, "membership after {step}");
        }
        current = target;
        checked += 1;
    }
    println!("engine transitions checked: {checked}");
}

const SCRATCHPAD_CONFIG: &str = r#"engine = classic
welcome_hint = false
water_effects = false
gaps = 8
animations {
 enabled = false
}
rule {
 app_id = f
 output = A
 float = true
 position = "100x100"
 size = "500x400"
}
"#;

/// A swallowed parent is hidden outside every engine. Entering Ocean, which
/// has no swallowing, must bring it back beside its child instead of leaving
/// it in a Classic tree Ocean never draws, and the way back must keep it.
#[test]
fn swallowed_parent_survives_the_ocean_round_trip() {
    if run_isolated(
        "swallowed_parent_survives_the_ocean_round_trip",
        ROUND_TRIP_CONFIG,
        "swallow transitions checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let parent = map(&mut f, "a");
    let child = map(&mut f, "a");
    // Hide the parent exactly as a `swallow = true` rule does.
    let hidden = f.state.detach_mapped_toplevel(&parent).unwrap();
    f.state.swallowed.insert(
        child.clone(),
        crate::state::SwallowedWindow {
            surface: parent.clone(),
            window: hidden,
            output: "A".into(),
            workspace: 1,
        },
    );
    f.state.retile();
    f.dispatch();
    let windows = vec![("parent", parent.clone()), ("child", child.clone())];

    assert!(f.state.migrate_spatial_engine(SpatialEngine::Ocean));
    f.dispatch();
    assert!(f.state.swallowed.is_empty(), "Ocean keeps no swallow");
    let ocean = snapshot(&f.state, &windows);
    assert_eq!(ocean["parent"].owner, Owner::OceanTiled);
    assert_eq!(ocean["child"].owner, Owner::OceanTiled);

    assert!(f.state.migrate_spatial_engine(SpatialEngine::Classic));
    f.dispatch();
    let classic = snapshot(&f.state, &windows);
    assert!(
        matches!(classic["parent"].owner, Owner::Tiled { .. }),
        "{:?}",
        classic["parent"].owner
    );
    println!("swallow transitions checked");
}

#[test]
fn ocean_reefs_never_overwrite_an_occupied_classic_workspace() {
    if run_isolated(
        "ocean_reefs_never_overwrite_an_occupied_classic_workspace",
        ROUND_TRIP_CONFIG,
        "occupied workspace kept",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let first = map(&mut f, "a");
    let second = map(&mut f, "a");
    assert!(f.state.migrate_spatial_engine(SpatialEngine::Ocean));
    f.dispatch();

    // Something put a window in Classic's A/1 while Ocean was active (the
    // old swallow restore did exactly this). Ocean's first reef on A is
    // also numbered 1 on the way back.
    let stray = map(&mut f, "a");
    let window = f.state.detach_mapped_toplevel(&stray).unwrap();
    f.state
        .spatial
        .workspaces
        .layout
        .insert("A", 1, window, None);
    let windows = vec![
        ("first", first.clone()),
        ("second", second.clone()),
        ("stray", stray.clone()),
    ];

    assert!(f.state.migrate_spatial_engine(SpatialEngine::Classic));
    f.dispatch();
    let classic = snapshot(&f.state, &windows);
    assert_eq!(
        classic["stray"].owner,
        Owner::Tiled {
            output: "A".into(),
            workspace: 1
        }
    );
    for name in ["first", "second"] {
        assert!(
            matches!(&classic[name].owner, Owner::Tiled { output, workspace }
                if output == "A" && *workspace > 1),
            "{name}: {:?}",
            classic[name].owner
        );
    }
    println!("occupied workspace kept");
}

#[test]
fn scratchpads_and_floating_stacking_survive_engine_changes() {
    if run_isolated(
        "scratchpads_and_floating_stacking_survive_engine_changes",
        SCRATCHPAD_CONFIG,
        "scratchpad transitions checked: 4",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let tile = map(&mut f, "tile");
    let scratch = map(&mut f, "scratch");
    f.state
        .focus_window(Some(scratch.clone()), SERIAL_COUNTER.next_serial());
    f.state
        .run_action(crate::config::Action::MoveToScratchpad(None));
    let notes = map(&mut f, "notes");
    f.state
        .focus_window(Some(notes.clone()), SERIAL_COUNTER.next_serial());
    f.state
        .run_action(crate::config::Action::MoveToScratchpad(Some(
            "notes".into(),
        )));
    // Six overlapping floaters; each new one maps on top.
    let floaters: Vec<WlSurface> = (0..6).map(|_| map(&mut f, "f")).collect();
    f.dispatch();
    let a = f.state.output_by_name("A").unwrap();
    let b = f.state.output_by_name("B").unwrap();
    let stack = |f: &mut Fixture| -> Vec<usize> {
        f.state.refresh_space();
        f.state
            .render_placements(&a)
            .unwrap()
            .iter()
            .filter_map(|p| floaters.iter().position(|s| Some(s) == p.surface()))
            .collect()
    };
    let classic_stack = stack(&mut f);
    assert_eq!(classic_stack, vec![5, 4, 3, 2, 1, 0]);
    let initial: Vec<Vec<Owner>> = [&tile, &scratch, &notes]
        .iter()
        .map(|s| owners(&f.state, s))
        .collect();
    let notes_ws = match initial[2][0] {
        Owner::Tiled { workspace, .. } => workspace,
        ref other => panic!("named scratchpad window not tiled: {other:?}"),
    };
    assert_eq!(
        initial,
        vec![
            vec![Owner::Tiled {
                output: "A".into(),
                workspace: 1
            }],
            vec![Owner::Tiled {
                output: "A".into(),
                workspace: 0
            }],
            vec![Owner::Tiled {
                output: "A".into(),
                workspace: notes_ws
            }],
        ]
    );

    let mut checked = 0;
    for target in [
        SpatialEngine::Ocean,
        SpatialEngine::Classic,
        SpatialEngine::Scroll,
        SpatialEngine::Classic,
    ] {
        assert!(f.state.migrate_spatial_engine(target));
        f.dispatch();
        assert_eq!(
            stack(&mut f),
            classic_stack,
            "floating stack after {target:?}"
        );
        let now: Vec<Vec<Owner>> = [&tile, &scratch, &notes]
            .iter()
            .map(|s| owners(&f.state, s))
            .collect();
        if target == SpatialEngine::Ocean {
            // Scratchpads stay parked in workspace storage, out of the world.
            assert_eq!(now[0], vec![Owner::OceanTiled]);
            assert_eq!(now[1..], initial[1..]);
            for output in [&a, &b] {
                let shown = f.state.render_placements(output).unwrap();
                assert!(!shown
                    .iter()
                    .any(|p| p.surface() == Some(&scratch) || p.surface() == Some(&notes)));
            }
            let reefs = f.state.spatial.ocean.reef_rects_on_output("A");
            assert_eq!(reefs.len(), 1, "only the real workspace becomes a reef");
        } else {
            assert_eq!(now, initial, "membership after {target:?}");
        }
        checked += 1;
    }
    println!("scratchpad transitions checked: {checked}");
}

#[test]
fn refused_engine_switch_keeps_the_request_and_retries_on_reload() {
    if run_isolated(
        "refused_engine_switch_keeps_the_request_and_retries_on_reload",
        "engine = classic\nwelcome_hint = false\nwater_effects = false\n",
        "refused switch retried",
    ) {
        return;
    }
    let mut event_loop: EventLoop<'static, Tide> = EventLoop::try_new().unwrap();
    let mut state = Tide::new(&mut event_loop, Display::new().unwrap(), "winit");
    let config = std::path::PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap())
        .join("tidewm/config.wave");
    std::fs::write(
        &config,
        "engine = ocean\nwelcome_hint = false\nwater_effects = false\n",
    )
    .unwrap();
    // No output is mapped, so the migration is refused.
    state.reload_config();
    assert_eq!(state.spatial.engine, SpatialEngine::Classic);
    assert_eq!(state.config.spatial_engine, SpatialEngine::Ocean);
    let output = Output::new(
        "A".into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "test".into(),
            model: "test".into(),
            serial_number: "test".into(),
        },
    );
    output.change_current_state(
        Some(Mode {
            size: (1200, 900).into(),
            refresh: 60_000,
        }),
        None,
        Some(Scale::Integer(1)),
        None,
    );
    state.space.map_output(&output, (0, 0));
    // Same file: the request still differs from what runs, so it retries.
    state.reload_config();
    assert_eq!(state.spatial.engine, SpatialEngine::Ocean);
    assert_eq!(state.config.spatial_engine, SpatialEngine::Ocean);
    println!("refused switch retried");
}

#[test]
fn ebb_reports_dead_handles_but_accepts_hidden_live_windows() {
    if run_isolated(
        "ebb_reports_dead_handles_but_accepts_hidden_live_windows",
        ROUND_TRIP_CONFIG,
        "ebb ownership audit checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let live = map(&mut f, "a");
    let hidden = map(&mut f, "deep");
    assert!(!f
        .state
        .space
        .elements()
        .any(|w| w.toplevel().is_some_and(|t| t.wl_surface() == &hidden)));
    f.state.ebb_tick(false);
    assert!(f.state.ebb.recent.back().unwrap().leftovers.is_empty());
    let retained = f
        .state
        .space
        .elements()
        .find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == &live))
        .unwrap()
        .clone();
    let id = live.id().protocol_id();
    f.request(id + 3, 0, &[], &[]); // viewport
    f.request(id + 2, 0, &[], &[]); // toplevel
    f.request(id + 1, 0, &[], &[]); // xdg_surface
    f.request(id, 0, &[], &[]); // wl_surface
    f.dispatch();
    assert!(!live.is_alive());
    // Simulate the exact retained-Window class of bug; Ebb must report it,
    // without deleting the owner's data or misclassifying the live hidden window.
    f.state.unmapped_toplevels.insert(live.clone(), retained);
    f.state.ebb.last_sample_secs = None;
    f.state.ebb_tick(false);
    let latest = f.state.ebb.recent.back().unwrap();
    assert!(latest
        .leftovers
        .iter()
        .any(|entry| entry.owner == "unmapped_toplevels" && entry.count == 1));
    let warning = crate::ebb::Ebb::default()
        .record(latest.clone(), 3600)
        .into_iter()
        .find(|warning| warning.code == "leftovers")
        .unwrap();
    let event = crate::ipc::IpcEvent::EbbWarning { warning };
    let wire: serde_json::Value = serde_json::from_slice(&event.to_json_line(&f.state)).unwrap();
    assert_eq!(wire["event"], "ebb-warning");
    assert_eq!(wire["data"]["code"], "leftovers");
    assert!(crate::ipc::event_matches(
        &std::collections::HashSet::from([crate::ipc::EventKind::Ebb]),
        &event
    ));
    assert!(!crate::ipc::event_matches(
        &std::collections::HashSet::from([crate::ipc::EventKind::Window]),
        &event
    ));
    assert!(f.state.unmapped_toplevels.contains_key(&live));
    assert!(f.state.spatial.workspaces.layout.contains(&hidden));
    println!("ebb ownership audit checked");
}

#[test]
fn ebb_worker_reads_finish_the_sample_on_the_event_loop() {
    if run_isolated(
        "ebb_worker_reads_finish_the_sample_on_the_event_loop",
        ROUND_TRIP_CONFIG,
        "ebb worker sample checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    map(&mut f, "a");
    f.state.ebb_tick(false);
    let inline = f.state.ebb.recent.back().unwrap().clone();
    assert_eq!(f.state.ebb.recent.len(), 1);

    f.state.ebb_start_probe();
    assert!(f.state.ebb.probe.is_some());
    f.state.ebb.last_sample_secs = None;
    f.state.ebb_tick(false);
    // The main-loop half is done; the sample waits for its kernel reading
    // and a second tick does not start another one.
    assert!(f.state.ebb.pending.is_some());
    assert_eq!(f.state.ebb.recent.len(), 1);
    f.state.ebb.last_sample_secs = None;
    f.state.ebb_tick(false);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while f.state.ebb.pending.is_some() && std::time::Instant::now() < deadline {
        f.event_loop
            .dispatch(Some(Duration::from_millis(50)), &mut f.state)
            .unwrap();
    }
    assert!(f.state.ebb.pending.is_none());
    assert_eq!(f.state.ebb.recent.len(), 2);
    let worker = f.state.ebb.recent.back().unwrap();
    // Same fields, filled from the same /proc files as the inline sample.
    assert!(worker.pss_bytes.is_some() && inline.pss_bytes.is_some());
    assert!(worker.fd_count.is_some() && inline.fd_count.is_some());
    assert_eq!(worker.windows, inline.windows);
    assert_eq!(worker.texture_bytes, inline.texture_bytes);
    assert_eq!(
        f.state.ebb.stats(&f.state.config.ebb)["kernel_reads"]["thread"],
        "worker"
    );
    println!("ebb worker sample checked");
}

#[test]
fn pick_window_answers_the_next_click_and_never_outlives_its_client() {
    if run_isolated(
        "pick_window_answers_the_next_click_and_never_outlives_its_client",
        ROUND_TRIP_CONFIG,
        "pick-window checked",
    ) {
        return;
    }
    use std::io::Read;
    use std::os::unix::net::UnixStream as Socket;
    let mut f = two_output_fixture();
    let window = map(&mut f, "a");
    f.dispatch();
    let reply = |mut client: Socket| -> serde_json::Value {
        client
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        let mut text = String::new();
        client.read_to_string(&mut text).unwrap();
        serde_json::from_str(text.lines().next().unwrap()).unwrap()
    };
    let begin = |f: &mut Fixture| -> Socket {
        let (server, client) = Socket::pair().unwrap();
        f.state.begin_pick(
            crate::ipc::PickKind::Window,
            server,
            crate::ipc::ConnectionLease::detached(),
            None,
        );
        client
    };
    let inside = {
        let element = f
            .state
            .space
            .elements()
            .find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == &window))
            .unwrap()
            .clone();
        let geometry = f.state.space.element_geometry(&element).unwrap();
        (geometry.loc + smithay::utils::Point::from((geometry.size.w / 2, geometry.size.h / 2)))
            .to_f64()
    };

    // Left click on a window: its `windows` entry.
    let client = begin(&mut f);
    assert!(f.state.pick_waiting());
    f.state.answer_pick(0x110, inside);
    assert!(f.state.ipc.pick.is_none());
    let picked = reply(client);
    assert_eq!(picked["ok"], true);
    assert_eq!(picked["data"]["app_id"], "a");

    // Empty space answers null; another button cancels.
    let client = begin(&mut f);
    f.state
        .answer_pick(0x110, smithay::utils::Point::from((-5000.0, -5000.0)));
    let empty = reply(client);
    assert_eq!(empty["ok"], true);
    assert!(empty["data"].is_null());
    let client = begin(&mut f);
    f.state.answer_pick(0x111, inside);
    assert_eq!(reply(client)["error"], "cancelled");

    // A newer request replaces the waiting one, which is told so.
    let first = begin(&mut f);
    let second = begin(&mut f);
    assert_eq!(reply(first)["ok"], false);
    assert!(f.state.pick_waiting());

    // A client that went away must not keep the next click.
    drop(second);
    assert!(!f.state.pick_waiting());
    assert!(f.state.ipc.pick.is_none());

    // Locking the session cancels any waiting pick with an error reply and
    // leaves clicks normal once unlocked.
    let locked_client = begin(&mut f);
    assert!(f.state.pick_waiting());
    let registry = f.next_id;
    let lock_manager = f.next_id + 1;
    let session_lock = f.next_id + 2;
    f.next_id += 3;
    f.request(1, 1, &[registry], &[]);
    let manager_name = f
        .dispatch()
        .into_iter()
        .find_map(|(object, op, body)| {
            if (object, op) != (registry, 0) {
                return None;
            }
            let len = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
            (std::str::from_utf8(&body[8..8 + len - 1]).unwrap() == "ext_session_lock_manager_v1")
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .unwrap();
    let mut tail = string("ext_session_lock_manager_v1");
    tail.extend_from_slice(&1u32.to_ne_bytes());
    tail.extend_from_slice(&lock_manager.to_ne_bytes());
    f.request(registry, 0, &[manager_name], &tail);
    f.request(lock_manager, 1, &[session_lock], &[]); // lock
    f.dispatch();
    assert!(f.state.ipc.pick.is_none());
    let locked_reply = reply(locked_client);
    assert_eq!(locked_reply["ok"], false);
    assert!(
        locked_reply["error"]
            .as_str()
            .is_some_and(|e| e.contains("lock")),
        "expected lock error reply, got {locked_reply}"
    );
    // The lock only confirms after a rendered frame, which this fixture never
    // draws, so unlock through the compositor entry point.
    f.state.unlock_session();
    f.dispatch();
    assert!(!f.state.pick_waiting());
    assert!(matches!(
        f.state.session_lock,
        crate::state::SessionLock::Unlocked
    ));
    let client = begin(&mut f);
    f.state.answer_pick(0x110, inside);
    assert_eq!(reply(client)["data"]["app_id"], "a");
    println!("pick-window checked");
}

#[test]
fn lock_session_cancels_active_scroll_gesture() {
    if run_isolated(
        "lock_session_cancels_active_scroll_gesture",
        &format!(
            "{SCROLL_OPEN_CONFIG}input {{\n touchpad {{\n  workspace_swipe_fingers = 3\n }}\n}}\n"
        ),
        "scroll gesture lock checked",
    ) {
        return;
    }
    use crate::handlers::pointer_fixture::{TestMouse, TestSwipeBegin, TestSwipeUpdate};
    use smithay::backend::input::InputEvent;

    let mut f = two_output_fixture();
    let w1 = map(&mut f, "a");
    // Four half-width columns overflow the output, so the camera can pan.
    for _ in 0..3 {
        map(&mut f, "a");
    }
    f.state.focus_window(Some(w1), SERIAL_COUNTER.next_serial());
    f.dispatch();

    let initial_offset = f.state.spatial.workspaces.layout.scroll.offset("A", 1);
    f.state
        .process_input_event(InputEvent::<TestMouse>::GestureSwipeBegin {
            event: TestSwipeBegin(3),
        });
    assert!(matches!(
        f.state.input.compositor_gesture,
        Some(crate::state::CompositorGesture::Scroll { .. })
    ));
    f.state
        .process_input_event(InputEvent::<TestMouse>::GestureSwipeUpdate {
            event: TestSwipeUpdate(120.0, 0.0),
        });
    let moved_offset = f.state.spatial.workspaces.layout.scroll.offset("A", 1);
    assert_ne!(moved_offset, initial_offset);

    // Lock the session mid-gesture via ext_session_lock_manager_v1.lock.
    let registry = f.next_id;
    let lock_manager = f.next_id + 1;
    let session_lock = f.next_id + 2;
    f.next_id += 3;
    f.request(1, 1, &[registry], &[]);
    let manager_name = f
        .dispatch()
        .into_iter()
        .find_map(|(object, op, body)| {
            if (object, op) != (registry, 0) {
                return None;
            }
            let len = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
            (std::str::from_utf8(&body[8..8 + len - 1]).unwrap() == "ext_session_lock_manager_v1")
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .unwrap();
    let mut tail = string("ext_session_lock_manager_v1");
    tail.extend_from_slice(&1u32.to_ne_bytes());
    tail.extend_from_slice(&lock_manager.to_ne_bytes());
    f.request(registry, 0, &[manager_name], &tail);
    f.request(lock_manager, 1, &[session_lock], &[]);
    f.dispatch();

    assert!(f.state.input.compositor_gesture.is_none());
    assert_eq!(
        f.state.spatial.workspaces.layout.scroll.offset("A", 1),
        initial_offset,
        "locking mid-gesture must settle the scroll camera back to its starting offset"
    );
    println!("scroll gesture lock checked");
}

const SCROLL_OPEN_CONFIG: &str = r#"engine = scroll
welcome_hint = false
water_effects = false
gaps = 8
animations {
 enabled = false
}
scroll {
 tile_proportion = 0.5
}
rule {
 app_id = a
 output = A
}
"#;

#[test]
fn scroll_pointer_tracks_the_rendered_size_of_a_resizing_window() {
    if run_isolated(
        "scroll_pointer_tracks_the_rendered_size_of_a_resizing_window",
        SCROLL_OPEN_CONFIG,
        "scroll resize pointer checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let output = f.state.output_by_name("A").unwrap();
    output.change_current_state(None, None, Some(Scale::Fractional(1.25)), None);
    let registry = f.next_id;
    let seat = registry + 1;
    let pointer_id = seat + 1;
    f.next_id = pointer_id + 1;
    f.request(1, 1, &[registry], &[]);
    let seat_global = f
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            let interface_len = "wl_seat".len();
            (object == registry
                && opcode == 0
                && body.get(8..8 + interface_len) == Some(b"wl_seat"))
            .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .unwrap();
    let mut tail = string("wl_seat");
    tail.extend_from_slice(&5_u32.to_ne_bytes());
    tail.extend_from_slice(&seat.to_ne_bytes());
    f.request(registry, 0, &[seat_global], &tail);
    f.request(seat, 0, &[pointer_id], &[]);
    f.dispatch();

    let surface = map(&mut f, "a");
    let id = surface.id().protocol_id();
    f.request(id + 3, 2, &[400, 300], &[]); // commit a smaller viewport
    f.request(id + 1, 3, &[0, 0, 400, 300], &[]);
    f.request(id, 6, &[], &[]);
    f.dispatch();
    let window = f.state.mapped_toplevel_window(&surface).unwrap();
    let origin = f.state.space.element_location(&window).unwrap();
    assert_eq!(window.geometry().size, (400, 300).into());
    let mut movement = f.state.config.animations.movement.clone();
    movement.animate_size = true;
    let animated_size = (800.0, 150.0).into();
    f.state.render.motion.window_move_animations.insert(
        surface.clone(),
        crate::window_animation::WindowVisualAnimation::movement(
            &movement,
            1.0,
            (0.0, 0.0).into(),
            animated_size,
            animated_size,
        ),
    );
    // The pointer is past the committed right edge but inside the frame
    // rendered at twice the width and half the height.
    let pos = origin.to_f64() + smithay::utils::Point::from((500.0, 75.0));
    let pointer = f.state.seat.get_pointer().unwrap();
    pointer.motion(
        &mut f.state,
        None,
        &smithay::input::pointer::MotionEvent {
            location: pos,
            serial: SERIAL_COUNTER.next_serial(),
            time: smithay::backend::input::InputTime::from_millis(1),
        },
    );
    f.state.refresh_pointer_focus();
    let events = f.dispatch();
    let (_, _, enter) = events
        .iter()
        .find(|(object, opcode, _)| (*object, *opcode) == (pointer_id, 0))
        .expect("pointer should enter the visible resized client");
    let coordinate = |offset| i32::from_ne_bytes(enter[offset..offset + 4].try_into().unwrap());
    assert_eq!((coordinate(8), coordinate(12)), (250 * 256, 150 * 256));
    assert_eq!(pointer.current_location(), pos);
    println!("scroll resize pointer checked");
}

#[test]
fn scroll_group_left_reaches_the_tile_behind_a_floater() {
    let config = r#"engine = scroll
welcome_hint = false
water_effects = false
animations {
 enabled = false
}
scroll {
 tile_proportion = 0.94
 center_focused = always
 pages = true
}
rule {
 app_id = tile
 output = A
}
rule {
 app_id = floater
 output = A
 float = true
 position = "80x300"
 size = "400x300"
}
"#;
    if run_isolated(
        "scroll_group_left_reaches_the_tile_behind_a_floater",
        config,
        "scroll group left checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let left = map(&mut f, "tile");
    let right = map(&mut f, "tile");
    let floater = map(&mut f, "floater");
    assert_eq!(f.state.group_of(&floater), None);
    assert!(matches!(
        owners(&f.state, &floater).as_slice(),
        [Owner::Floating { .. }]
    ));
    f.state
        .focus_window(Some(right.clone()), SERIAL_COUNTER.next_serial());
    f.dispatch();

    f.state.run_action(crate::config::Action::GroupDirection(
        crate::config::Direction::Left,
    ));
    f.dispatch();

    let group = f.state.group_of(&right).expect("right tile should group");
    assert_eq!(f.state.group_of(&left), Some(group));
    assert_eq!(f.state.group_of(&floater), None);
    assert_eq!(f.state.focused_window_surface(), Some(right));
    println!("scroll group left checked");
}

fn assert_float_or_pin_ungroups_cleanly(action: crate::config::Action) {
    let mut f = two_output_fixture();
    let a1 = map(&mut f, "a");
    let a2 = map(&mut f, "a");
    f.state
        .focus_window(Some(a2.clone()), SERIAL_COUNTER.next_serial());
    f.dispatch();

    f.state.run_action(crate::config::Action::GroupDirection(
        crate::config::Direction::Left,
    ));
    f.dispatch();
    let group = f.state.group_of(&a2).expect("a2 should be grouped with a1");
    assert_eq!(f.state.group_of(&a1), Some(group));

    f.state.run_action(action);
    f.dispatch();

    assert_eq!(f.state.group_of(&a1), None, "2-tab group should dissolve");
    assert_eq!(f.state.group_of(&a2), None, "2-tab group should dissolve");
    let a2_owners = owners(&f.state, &a2);
    let a1_owners = owners(&f.state, &a1);
    assert!(
        matches!(a2_owners.as_slice(), [Owner::Floating { .. }]),
        "floated/pinned member should be Floating, got {a2_owners:?}"
    );
    assert!(
        matches!(a1_owners.as_slice(), [Owner::Tiled { .. }]),
        "surviving tab should be promoted to Tiled, got {a1_owners:?}"
    );

    // Close the floated/pinned window and verify the survivor stays tiled.
    let id = a2.id().protocol_id();
    f.request(id + 3, 0, &[], &[]);
    f.request(id + 2, 0, &[], &[]);
    f.request(id + 1, 0, &[], &[]);
    f.request(id, 0, &[], &[]);
    f.dispatch();

    let survivor_owners = owners(&f.state, &a1);
    assert!(
        matches!(survivor_owners.as_slice(), [Owner::Tiled { .. }]),
        "surviving tab must stay Tiled after floated tab closes, got {survivor_owners:?}"
    );
}

#[test]
fn floating_or_pinning_grouped_tile_promotes_parked_tab_classic() {
    let config = r#"engine = classic
welcome_hint = false
water_effects = false
animations {
 enabled = false
}
rule {
 app_id = a
 output = A
}
"#;
    if run_isolated(
        "floating_or_pinning_grouped_tile_promotes_parked_tab_classic",
        config,
        "classic group float/pin checked",
    ) {
        return;
    }
    assert_float_or_pin_ungroups_cleanly(crate::config::Action::ToggleFloating);
    assert_float_or_pin_ungroups_cleanly(crate::config::Action::TogglePin);
    println!("classic group float/pin checked");
}

#[test]
fn floating_or_pinning_grouped_tile_promotes_parked_tab_scroll() {
    let config = r#"engine = scroll
welcome_hint = false
water_effects = false
animations {
 enabled = false
}
rule {
 app_id = a
 output = A
}
"#;
    if run_isolated(
        "floating_or_pinning_grouped_tile_promotes_parked_tab_scroll",
        config,
        "scroll group float/pin checked",
    ) {
        return;
    }
    assert_float_or_pin_ungroups_cleanly(crate::config::Action::ToggleFloating);
    assert_float_or_pin_ungroups_cleanly(crate::config::Action::TogglePin);
    println!("scroll group float/pin checked");
}

#[test]
fn scroll_leaving_a_new_window_restores_the_view_it_replaced() {
    if run_isolated(
        "scroll_leaving_a_new_window_restores_the_view_it_replaced",
        SCROLL_OPEN_CONFIG,
        "scroll open view checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let columns: Vec<_> = (0..4).map(|_| map(&mut f, "a")).collect();
    let view = |f: &Fixture| f.state.spatial.workspaces.layout.scroll.offset("A", 1);
    let close = |f: &mut Fixture, surface: &WlSurface| {
        let id = surface.id().protocol_id();
        f.request(id + 3, 0, &[], &[]); // viewport
        f.request(id + 2, 0, &[], &[]); // toplevel
        f.request(id + 1, 0, &[], &[]); // xdg_surface
        f.request(id, 0, &[], &[]); // wl_surface
        f.dispatch();
    };
    let focus = |f: &mut Fixture, surface: &WlSurface| {
        f.state
            .focus_window(Some(surface.clone()), SERIAL_COUNTER.next_serial());
        f.dispatch();
    };
    // Two half-width columns fit; with the first two in view a new window
    // opening after the second has to slide the strip.
    focus(&mut f, &columns[0]);
    focus(&mut f, &columns[1]);
    let before = view(&f);
    let opened = map(&mut f, "a");
    assert_eq!(f.state.focused_window_surface(), Some(opened.clone()));
    assert_ne!(view(&f), before, "the new column must have moved the view");
    close(&mut f, &opened);
    assert_eq!(f.state.focused_window_surface(), Some(columns[1].clone()));
    assert_eq!(view(&f), before);

    // A view the user moved after the open is theirs: closing keeps it away
    // from the remembered one.
    let opened = map(&mut f, "a");
    let after = view(&f);
    f.state
        .spatial
        .workspaces
        .layout
        .scroll
        .set_offset("A", 1, after + 40.0);
    close(&mut f, &opened);
    assert_eq!(f.state.focused_window_surface(), Some(columns[1].clone()));
    assert_ne!(view(&f), before);

    // Focusing another window ends the episode too.
    focus(&mut f, &columns[0]);
    focus(&mut f, &columns[1]);
    let before = view(&f);
    let opened = map(&mut f, "a");
    let after = view(&f);
    assert_ne!(after, before);
    focus(&mut f, &columns[3]);
    focus(&mut f, &opened);
    let returned = view(&f);
    close(&mut f, &opened);
    assert_eq!(view(&f), returned);
    println!("scroll open view checked");
}

#[test]
fn ebb_names_apps_and_tells_listeners_about_pressure_once_per_episode() {
    if run_isolated(
        "ebb_names_apps_and_tells_listeners_about_pressure_once_per_episode",
        ROUND_TRIP_CONFIG,
        "ebb reach-out checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    map(&mut f, "a");
    map(&mut f, "a");
    map(&mut f, "deep");
    // Hidden windows are still the app's windows; one row per (client, app).
    let apps = f.state.ebb_apps();
    let entries = apps["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{apps}");
    let row = |name: &str| entries.iter().find(|e| e["app_id"] == name).unwrap();
    assert_eq!(row("a")["windows"], 2);
    assert_eq!(row("deep")["windows"], 1);
    assert_eq!(row("a")["layers"], 0);
    assert!(row("a")["pid"].as_i64().is_some_and(|pid| pid > 0));
    // No glass, shader or depth cache exists for these plain windows.
    assert_eq!(row("a")["held_entries"], 0);
    assert_eq!(row("a")["held_texture_estimate_bytes"], 0);
    assert_eq!(apps["omitted"], 0);
    assert!(serde_json::to_vec(&apps).unwrap().len() < 64 * 1024);

    // No signal, no event. One signal is one event; a repeat inside the
    // cooldown is dropped rather than queued for later.
    f.state.ebb_tick(false);
    assert_eq!(f.state.ebb.watch.pressure_events, 0);
    f.state.ebb.watch.pressure_signalled = true;
    f.state.ebb_tick(false);
    assert_eq!(f.state.ebb.watch.pressure_events, 1);
    f.state.ebb.watch.pressure_signalled = true;
    f.state.ebb_tick(false);
    assert_eq!(f.state.ebb.watch.pressure_events, 1);
    assert!(!f.state.ebb.watch.pressure_signalled);
    // Telling is not trimming: the default mode queues no pass for it.
    assert!(!f.state.ebb.trim.pressure_pending);
    let stats = f.state.ebb.stats(&f.state.config.ebb);
    assert_eq!(stats["phase"], 3);
    assert_eq!(stats["pressure"]["events"], 1);
    // The first sample closes an activity period for the watchdog.
    assert!(stats["latest"]["activity"]["period_secs"].is_u64());

    let event = crate::ipc::IpcEvent::EbbPressure {
        source: "/proc/pressure/memory".into(),
        system_available_bytes: Some(1024),
        pressure_some_avg10: None,
    };
    let wire: serde_json::Value = serde_json::from_slice(&event.to_json_line(&f.state)).unwrap();
    assert_eq!(wire["event"], "ebb-pressure");
    assert_eq!(wire["data"]["source"], "/proc/pressure/memory");
    assert_eq!(wire["data"]["system_available_bytes"], 1024);
    assert!(wire["data"]["pressure_some_avg10"].is_null());
    assert!(crate::ipc::event_matches(
        &std::collections::HashSet::from([crate::ipc::EventKind::Ebb]),
        &event
    ));
    println!("ebb reach-out checked");
}

#[test]
fn ebb_trims_only_hidden_caches_and_obeys_caps_rules_off_and_budget() {
    let config=format!("{ROUND_TRIP_CONFIG}\nebb_advanced {{\n pass_budget = 10ms\n toast = false\n}}\nrule {{\n app_id = exempt\n workspace = 2\n output = A\n ebb = off\n}}\n");
    if run_isolated(
        "ebb_trims_only_hidden_caches_and_obeys_caps_rules_off_and_budget",
        &config,
        "ebb cache safety checked",
    ) {
        return;
    }
    let Some(mut renderer) = crate::shader_effect::software_renderer() else {
        println!("ebb cache safety checked (software GLES unavailable)");
        return;
    };
    let mut f = two_output_fixture();
    let visible = map(&mut f, "a");
    let neighbor = map(&mut f, "b");
    let hidden = map(&mut f, "deep");
    let exempt = map(&mut f, "exempt");
    for surface in [&visible, &neighbor, &hidden, &exempt] {
        let capture =
            crate::backdrop::BackdropCapture::new(&mut renderer, (64, 48).into(), 1, 1.0).unwrap();
        f.state
            .render
            .gpu
            .backdrop_textures
            .insert(surface.clone(), capture);
    }
    f.state.queue_ebb_pass(true).unwrap();
    f.state.ebb_maintain(false);
    assert!(!f.state.render.gpu.backdrop_textures.contains_key(&hidden));
    for surface in [&visible, &neighbor, &exempt] {
        assert!(
            f.state.render.gpu.backdrop_textures.contains_key(surface),
            "protected surface {} was trimmed",
            surface.id().protocol_id()
        );
    }
    assert_eq!(
        f.state.ebb.trim.last_pass.as_ref().unwrap().entries_evicted,
        1
    );
    assert!(
        f.state
            .ebb
            .trim
            .last_pass
            .as_ref()
            .unwrap()
            .released_texture_estimate_bytes
            > 0
    );
    // A cap below which no trimming is requested preserves the same hidden cache.
    f.state.render.gpu.backdrop_textures.insert(
        hidden.clone(),
        crate::backdrop::BackdropCapture::new(&mut renderer, (64, 48).into(), 1, 1.0).unwrap(),
    );
    f.state.config.ebb.ram_cap = Some(u64::MAX);
    f.state.ebb.trim.last_light = None;
    f.state.queue_ebb_pass(true).unwrap();
    f.state.ebb_maintain(false);
    assert!(f.state.render.gpu.backdrop_textures.contains_key(&hidden));
    f.state.config.ebb.ram_cap = None;
    f.state.config.ebb.pass_budget_ms = 0;
    f.state.ebb.trim.last_light = None;
    f.state.queue_ebb_pass(true).unwrap();
    f.state.ebb_maintain(false);
    assert!(f.state.render.gpu.backdrop_textures.contains_key(&hidden));
    assert!(
        f.state
            .ebb
            .trim
            .last_pass
            .as_ref()
            .unwrap()
            .budget_exhausted
    );
    f.state.config.ebb.mode = crate::config::EbbMode::Off;
    assert!(f.state.queue_ebb_pass(true).is_err());
    f.state.ebb_maintain(false);
    assert!(f.state.render.gpu.backdrop_textures.contains_key(&hidden));
    // Manual requests only queue: they never trim inline in the IPC callback.
    f.state.config.ebb.mode = crate::config::EbbMode::Low;
    f.state.config.ebb.pass_budget_ms = 10;
    f.state.ebb.trim.last_light = None;
    let before = f.state.render.gpu.backdrop_textures.len();
    f.state.queue_ebb_pass(true).unwrap();
    assert_eq!(f.state.render.gpu.backdrop_textures.len(), before); // queued, never inline
    println!("ebb cache safety checked");
}

const OCEAN_MAP_REVEAL_CONFIG: &str = r#"engine = ocean
welcome_hint = false
water_effects = false
gaps = 8
animations {
 enabled = false
}
ocean {
 camera_animation_ms = 0
 placement = reef
}
rule {
 app_id = a
 output = A
}
"#;

#[test]
fn map_focus_reveals_a_new_ocean_window_after_camera_travel() {
    if run_isolated(
        "map_focus_reveals_a_new_ocean_window_after_camera_travel",
        OCEAN_MAP_REVEAL_CONFIG,
        "ocean map reveal checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let first = map(&mut f, "a");
    let output = f.state.output_by_name("A").unwrap();
    let viewport = f.state.space.output_geometry(&output).unwrap().size;

    // Travel the camera away from the reef. Being an output member is not
    // the same as being on screen.
    f.state.spatial.ocean.pan("A", 4000.0, 0.0);
    let first_rect = f
        .state
        .spatial
        .ocean
        .world_rect(&first, f.state.config.gaps, f.state.config.bsp_split_bias)
        .unwrap();
    assert!(!f
        .state
        .spatial
        .ocean
        .rect_fully_visible_on_output("A", viewport, first_rect));

    // The second window is inserted beside the off-camera first one, takes
    // focus, and must bring the camera to itself.
    let second = map(&mut f, "a");
    assert_eq!(f.state.focused_window_surface(), Some(second.clone()));
    let second_rect = f
        .state
        .spatial
        .ocean
        .world_rect(&second, f.state.config.gaps, f.state.config.bsp_split_bias)
        .unwrap();
    assert!(
        f.state
            .spatial
            .ocean
            .rect_fully_visible_on_output("A", viewport, second_rect),
        "focused Ocean window is still outside its camera view: {:?}",
        f.state.spatial.ocean.camera("A")
    );

    // Once the reef is in view, further maps must not move the camera.
    let settled = f.state.spatial.ocean.camera("A");
    let third = map(&mut f, "a");
    assert_eq!(f.state.focused_window_surface(), Some(third));
    assert_eq!(
        f.state.spatial.ocean.camera("A"),
        settled,
        "a visible new window moved the camera anyway"
    );
    println!("ocean map reveal checked");
}

const FRAME_SCENE_CONFIG: &str = r#"engine = classic
welcome_hint = false
water_effects = false
gaps = 8
animations {
 enabled = false
}
ocean {
 camera_animation_ms = 0
}
rule {
 app_id = a
 output = A
}
"#;

/// The backends build an output's scene once per frame and hand that list
/// to presentation feedback, frame callbacks and the animation check. Pins
/// that those consumers do not rebuild it, in every engine, and that the
/// shared scene still reaches every visible window's frame callback.
#[test]
fn one_frame_scene_serves_feedback_and_frame_callbacks_in_every_engine() {
    if run_isolated(
        "one_frame_scene_serves_feedback_and_frame_callbacks_in_every_engine",
        FRAME_SCENE_CONFIG,
        "frame scene checked",
    ) {
        return;
    }
    use crate::state::RENDER_PLACEMENTS_CALLS;
    let calls = || RENDER_PLACEMENTS_CALLS.with(|calls| calls.get());

    let mut f = two_output_fixture();
    let windows = [map(&mut f, "a"), map(&mut f, "a")];
    let a = f.state.output_by_name("A").unwrap();
    for engine in [
        SpatialEngine::Classic,
        SpatialEngine::Scroll,
        SpatialEngine::Ocean,
    ] {
        if f.state.spatial.engine != engine {
            assert!(f.state.migrate_spatial_engine(engine));
        }
        f.dispatch();
        f.state.refresh_space();

        // Each window asks for a frame callback, as a client does after
        // drawing.
        let mut callbacks = Vec::new();
        for surface in &windows {
            let callback = f.next_id;
            f.next_id += 1;
            let id = surface.id().protocol_id();
            f.request(id, 3, &[callback], &[]); // wl_surface.frame
            f.request(id, 6, &[], &[]); // wl_surface.commit
            callbacks.push(callback);
        }
        f.dispatch();

        let before = calls();
        let scene = f.state.render_placements(&a).unwrap();
        for surface in &windows {
            assert!(
                scene.iter().any(|p| p.surface() == Some(surface)),
                "{engine:?} scene is missing a visible window"
            );
        }
        let states = smithay::backend::renderer::element::RenderElementStates::default();
        drop(f.state.take_presentation_feedback(&a, &states, &scene));
        f.state
            .send_window_frames(&a, f.state.start_time.elapsed(), &scene);
        f.state.output_has_active_animation(&a, &scene);
        assert_eq!(
            calls() - before,
            1,
            "{engine:?} frame consumers rebuilt the scene"
        );
        assert!(f.state.render.presentation_visited.is_empty());

        let events = f.dispatch();
        for callback in callbacks {
            assert!(
                events
                    .iter()
                    .any(|(object, op, _)| (*object, *op) == (callback, 0)),
                "{engine:?} frame callback {callback} was not sent"
            );
        }
    }
    println!("frame scene checked");
}

/// The nested backend applies a queued workspace switch after drawing the
/// outgoing frame. An animation on a window of the incoming workspace must
/// keep the output dirty on that tick, so the check follows the switched
/// scene rather than the one just drawn.
#[test]
fn nested_frame_checks_animations_on_the_switched_workspace() {
    if run_isolated(
        "nested_frame_checks_animations_on_the_switched_workspace",
        FRAME_SCENE_CONFIG,
        "nested switch animation checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let window = map(&mut f, "a");
    f.dispatch();
    let a = f.state.output_by_name("A").unwrap();
    assert_eq!(f.state.spatial.workspaces.layout.active_workspace("A"), 1);

    // Workspace 2 is on screen and empty; the window on 1 is animating.
    f.state.switch_workspace_immediate(&a, 2);
    let drawn = f.state.render_placements(&a).unwrap();
    assert!(drawn.iter().all(|p| p.surface() != Some(&window)));
    let open = f.state.config.animations.open.clone();
    let slowdown = f.state.config.animations.slowdown;
    f.state.render.motion.window_open_animations.insert(
        window.clone(),
        crate::window_animation::WindowVisualAnimation::open(&open, slowdown, (0.0, 0.0).into()),
    );
    assert!(!f.state.output_has_active_animation(&a, &drawn));

    // The queued switch back to 1 lands after the frame was drawn.
    f.state.switch_workspace_immediate(&a, 1);
    let states = smithay::backend::renderer::element::RenderElementStates::default();
    assert!(
        crate::backend::winit::finish_nested_frame(&mut f.state, &a, false, true, &drawn, &states),
        "the incoming window's animation did not keep the output dirty"
    );
    // Without a switch the drawn scene stays authoritative.
    let shown = f.state.render_placements(&a).unwrap();
    assert!(crate::backend::winit::finish_nested_frame(
        &mut f.state,
        &a,
        false,
        false,
        &shown,
        &states
    ));
    println!("nested switch animation checked");
}

#[test]
fn move_to_workspace_retags_group_workspace_cache() {
    let config = r#"engine = classic
welcome_hint = false
water_effects = false
animations {
 enabled = false
}
rule {
 app_id = a
 output = A
}
"#;
    if run_isolated(
        "move_to_workspace_retags_group_workspace_cache",
        config,
        "move_to_workspace group cache checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let _a1 = map(&mut f, "a");
    let a2 = map(&mut f, "a");
    f.state
        .focus_window(Some(a2.clone()), SERIAL_COUNTER.next_serial());
    f.dispatch();
    f.state.run_action(crate::config::Action::GroupDirection(
        crate::config::Direction::Left,
    ));
    f.dispatch();
    let group_idx = f.state.group_of(&a2).expect("a2 should be grouped");
    let active = f.state.groups[group_idx].members[f.state.groups[group_idx].active]
        .surface
        .clone();
    let parked = f.state.groups[group_idx]
        .members
        .iter()
        .find(|m| m.surface != active)
        .unwrap()
        .surface
        .clone();

    f.state
        .focus_window(Some(active.clone()), SERIAL_COUNTER.next_serial());
    f.dispatch();
    f.state.run_action(crate::config::Action::MoveToWorkspace(
        crate::config::WorkspaceRef::Number(3),
    ));
    f.dispatch();

    let group_idx = f.state.group_of(&active).expect("group should remain");
    assert_eq!(f.state.groups[group_idx].workspace, 3);

    // Activating the parked tab must switch to workspace 3, not stale workspace 1.
    f.state.activate_toplevel(&parked);
    f.dispatch();
    assert_eq!(f.state.spatial.workspaces.layout.active_workspace("A"), 3);

    // Ungrouping must place the freed tab on workspace 3 as well.
    f.state.ungroup(&parked);
    f.dispatch();
    assert_eq!(
        f.state.spatial.workspaces.layout.workspace_of(&parked),
        Some(3)
    );
    assert_eq!(
        f.state.spatial.workspaces.layout.workspace_of(&active),
        Some(3)
    );
    println!("move_to_workspace group cache checked");
}

#[test]
fn swap_workspaces_moves_classic_depth_deck_and_output_pins() {
    let config = r#"engine = classic
welcome_hint = false
water_effects = false
animations {
 enabled = false
}
depth_deck {
 enabled = true
}
rule {
 app_id = a
 output = A
}
rule {
 app_id = pinned_a
 output = A
 pin_output = A
}
rule {
 app_id = b
 output = B
}
"#;
    if run_isolated(
        "swap_workspaces_moves_classic_depth_deck_and_output_pins",
        config,
        "swap_workspaces deck and pins checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let parked_a = map(&mut f, "a");
    let pinned_a = map(&mut f, "pinned_a");
    let _b = map(&mut f, "b");
    assert_eq!(
        f.state
            .spatial
            .workspaces
            .output_pins
            .get(&pinned_a)
            .map(String::as_str),
        Some("A")
    );

    // Park `parked_a` into A's Depth Deck on workspace 1.
    f.state
        .focus_window(Some(parked_a.clone()), SERIAL_COUNTER.next_serial());
    f.dispatch();
    f.state.sink_window();
    f.dispatch();
    assert_eq!(
        f.state
            .spatial
            .workspaces
            .classic_depth
            .entry(&parked_a)
            .map(|e| (e.output.as_str(), e.workspace)),
        Some(("A", 1))
    );

    // Focus A and swap workspaces with B.
    f.state
        .focus_window(Some(pinned_a.clone()), SERIAL_COUNTER.next_serial());
    f.dispatch();
    f.state
        .run_action(crate::config::Action::SwapWorkspacesWithOutput("B".into()));
    f.dispatch();

    assert_eq!(
        f.state
            .spatial
            .workspaces
            .classic_depth
            .entry(&parked_a)
            .map(|e| (e.output.as_str(), e.workspace)),
        Some(("B", 1)),
        "parked Depth Deck entry should move from A to B"
    );
    assert_eq!(
        f.state
            .spatial
            .workspaces
            .output_pins
            .get(&pinned_a)
            .map(String::as_str),
        Some("B"),
        "output_pin should follow swapped workspace content"
    );

    // Diving on B should open the deck view on B and list `parked_a`.
    let b_output = f.state.output_by_name("B").unwrap();
    let b_geo = f.state.space.output_geometry(&b_output).unwrap();
    f.pointer_on(b_geo.loc.x as f64 + 10.0, b_geo.loc.y as f64 + 10.0);
    f.state
        .focus_window(Some(pinned_a.clone()), SERIAL_COUNTER.next_serial());
    f.dispatch();
    f.state.dive();
    f.dispatch();
    let view = f
        .state
        .spatial
        .workspaces
        .classic_depth
        .view()
        .expect("dive on B should open the moved Depth Deck");
    assert_eq!(view.output, "B");
    assert_eq!(view.workspace, 1);
    assert!(f
        .state
        .spatial
        .workspaces
        .classic_depth
        .entries_for("B", 1)
        .any(|e| e.surface == parked_a));
    println!("swap_workspaces deck and pins checked");
}

#[test]
fn ocean_to_classic_keeps_fullscreen_window_on_its_output() {
    let config = r#"engine = ocean
welcome_hint = false
water_effects = false
animations {
 enabled = false
}
ocean {
 shared_canvas = true
 camera_animation_ms = 0
 placement = reef
}
rule {
 app_id = a
 output = A
}
rule {
 app_id = b
 output = B
}
"#;
    if run_isolated(
        "ocean_to_classic_keeps_fullscreen_window_on_its_output",
        config,
        "ocean to classic fullscreen output checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let _a = map(&mut f, "a");
    let b = map(&mut f, "b");

    // A shared canvas draws `b` on whichever camera sees it, so aim camera B
    // at `b` and park camera A far away before going fullscreen.
    let b_rect = f
        .state
        .spatial
        .ocean
        .world_rect(&b, f.state.config.gaps, f.state.config.bsp_split_bias)
        .unwrap();
    let aim = |f: &mut Fixture, a_x: f64, b_x: f64| {
        for (name, x) in [("A", a_x), ("B", b_x)] {
            f.state.spatial.ocean.set_camera_origin(
                name,
                crate::ocean::OceanPoint {
                    x,
                    y: b_rect.loc.y as f64,
                },
            );
        }
        f.state.retile();
        f.dispatch();
    };
    aim(&mut f, b_rect.loc.x as f64 + 50_000.0, b_rect.loc.x as f64);
    f.state
        .focus_window(Some(b.clone()), SERIAL_COUNTER.next_serial());
    f.dispatch();
    f.state.run_action(crate::config::Action::ToggleFullscreen);
    f.dispatch();
    assert_eq!(
        f.state
            .fullscreen
            .get(&b)
            .map(|entry| entry.output.as_str()),
        Some("B")
    );

    // Now swap the cameras so the nearest camera to b's reef is A's.
    aim(&mut f, b_rect.loc.x as f64, b_rect.loc.x as f64 + 50_000.0);

    assert!(f.state.migrate_spatial_engine(SpatialEngine::Classic));
    f.dispatch();

    let fs_output = f
        .state
        .fullscreen
        .get(&b)
        .expect("b should stay fullscreen")
        .output
        .clone();
    assert_eq!(fs_output, "B");
    assert_eq!(
        f.state.spatial.workspaces.layout.output_of(&b),
        Some(fs_output.as_str())
    );
    println!("ocean to classic fullscreen output checked");
}

#[test]
fn classic_to_ocean_rehomes_dormant_trees_after_zero_output_virtual_output() {
    let config = r#"engine = classic
welcome_hint = false
water_effects = false
animations {
 enabled = false
}
rule {
 app_id = a
 output = A
}
"#;
    if run_isolated(
        "classic_to_ocean_rehomes_dormant_trees_after_zero_output_virtual_output",
        config,
        "dormant trees rehomed checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let w1 = map(&mut f, "a");
    let w2 = map(&mut f, "a");

    // Disconnect every physical output so the trees stay dormant under the dead output name.
    let outputs: Vec<_> = f.state.space.outputs().cloned().collect();
    for output in outputs {
        f.state.disconnect_output(&output);
    }
    assert_eq!(f.state.space.outputs().count(), 0);

    // Add a virtual output (which does not adopt orphaned trees) and switch Classic -> Ocean.
    f.state
        .create_virtual_output(
            None,
            (1200, 900),
            None,
            crate::state::VirtualOutputOrigin::Runtime,
        )
        .expect("virtual output should be created");
    assert!(f.state.migrate_spatial_engine(SpatialEngine::Ocean));
    f.dispatch();

    for (label, surface) in [("w1", &w1), ("w2", &w2)] {
        let found = owners(&f.state, surface);
        assert_eq!(
            found.len(),
            1,
            "{label} must keep an owner after Classic -> Ocean re-homing, got {found:?}"
        );
    }
    println!("dormant trees rehomed checked");
}

#[test]
fn engine_switch_clears_workspace_scroll_cameras() {
    let config = r#"engine = scroll
welcome_hint = false
water_effects = false
animations {
 enabled = false
}
scroll {
 workspaces = separate
 workspace_scroll = true
 workspace_scroll_duration = 300ms
}
rule {
 app_id = a
 output = A
}
"#;
    if run_isolated(
        "engine_switch_clears_workspace_scroll_cameras",
        config,
        "scroll camera cleared checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let a = map(&mut f, "a");
    f.state.focus_window(Some(a), SERIAL_COUNTER.next_serial());
    f.dispatch();

    f.state.run_action(crate::config::Action::WorkspaceStep(1));
    f.dispatch();
    assert!(
        !f.state.render.motion.workspace_scroll_cameras.is_empty(),
        "WorkspaceStep in Scroll should start a workspace scroll camera"
    );

    assert!(f.state.migrate_spatial_engine(SpatialEngine::Classic));
    f.dispatch();
    assert!(
        f.state.render.motion.workspace_scroll_cameras.is_empty(),
        "engine switch must clear workspace_scroll_cameras"
    );
    println!("scroll camera cleared checked");
}

#[test]
fn toggle_unknown_named_scratchpad_does_not_allocate() {
    let config = r#"engine = classic
welcome_hint = false
water_effects = false
animations {
 enabled = false
}
"#;
    if run_isolated(
        "toggle_unknown_named_scratchpad_does_not_allocate",
        config,
        "unknown scratchpad toggle checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    f.state
        .run_action(crate::config::Action::ToggleScratchpad(Some(
            "never-created".into(),
        )));
    f.dispatch();
    assert!(
        f.state.spatial.workspaces.scratchpad_named.is_empty(),
        "toggling an unknown scratchpad name must not allocate a slot"
    );
    println!("unknown scratchpad toggle checked");
}

/// Every fullscreen entry names a live output that also owns its window,
/// and no output has two.
fn assert_fullscreen_matches_owners(state: &Tide, step: &str) {
    let live: Vec<String> = state.space.outputs().map(|output| output.name()).collect();
    let mut claimed = std::collections::HashSet::new();
    for (surface, entry) in &state.fullscreen {
        assert!(
            live.contains(&entry.output),
            "{step}: fullscreen kept on disconnected output {}",
            entry.output
        );
        assert!(
            claimed.insert(entry.output.clone()),
            "{step}: two fullscreen windows on {}",
            entry.output
        );
        assert_eq!(
            state.preferred_output_for_toplevel(surface).as_deref(),
            Some(entry.output.as_str()),
            "{step}: fullscreen output differs from the window's owner"
        );
    }
}

#[test]
fn dormant_fullscreen_tile_follows_its_new_owner_through_engine_changes() {
    let config = r#"engine = classic
welcome_hint = false
water_effects = false
animations {
 enabled = false
}
rule {
 app_id = a
 output = A
}
"#;
    if run_isolated(
        "dormant_fullscreen_tile_follows_its_new_owner_through_engine_changes",
        config,
        "dormant fullscreen owner checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let w = map(&mut f, "a");
    let _other = map(&mut f, "a");
    f.state
        .focus_window(Some(w.clone()), SERIAL_COUNTER.next_serial());
    f.state.run_action(crate::config::Action::ToggleFullscreen);
    f.dispatch();
    assert_eq!(
        f.state
            .fullscreen
            .get(&w)
            .map(|entry| entry.output.as_str()),
        Some("A")
    );

    // The tree goes dormant under the dead output name.
    let outputs: Vec<_> = f.state.space.outputs().cloned().collect();
    for output in outputs {
        f.state.disconnect_output(&output);
    }
    f.state
        .create_virtual_output(
            None,
            (1200, 900),
            None,
            crate::state::VirtualOutputOrigin::Runtime,
        )
        .expect("virtual output should be created");

    assert!(f.state.migrate_spatial_engine(SpatialEngine::Ocean));
    f.dispatch();
    assert_fullscreen_matches_owners(&f.state, "classic to ocean");
    assert!(f.state.migrate_spatial_engine(SpatialEngine::Classic));
    f.dispatch();
    assert_fullscreen_matches_owners(&f.state, "ocean to classic");
    assert_eq!(owners(&f.state, &w).len(), 1);
    println!("dormant fullscreen owner checked");
}

#[test]
fn shared_reef_with_two_fullscreen_tiles_keeps_one_owner_per_output() {
    let config = r#"engine = ocean
welcome_hint = false
water_effects = false
animations {
 enabled = false
}
ocean {
 shared_canvas = true
 camera_animation_ms = 0
}
"#;
    if run_isolated(
        "shared_reef_with_two_fullscreen_tiles_keeps_one_owner_per_output",
        config,
        "shared reef fullscreen checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let a = map(&mut f, "a");
    let b = map(&mut f, "b");
    let rect = |f: &Fixture, surface: &WlSurface| {
        f.state
            .spatial
            .ocean
            .world_rect(surface, f.state.config.gaps, f.state.config.bsp_split_bias)
            .unwrap()
    };
    let (a_rect, b_rect) = (rect(&f, &a), rect(&f, &b));
    assert_ne!(a_rect.loc.x, b_rect.loc.x, "a and b share one reef");

    // Camera A sees only a, camera B only b; each goes fullscreen there.
    let left = a_rect.loc.x.min(b_rect.loc.x);
    let right = a_rect.loc.x.max(b_rect.loc.x);
    let (a_x, b_x) = if a_rect.loc.x < b_rect.loc.x {
        (left as f64 - 1150.0, right as f64)
    } else {
        (right as f64, left as f64 - 1150.0)
    };
    for (name, x) in [("A", a_x), ("B", b_x)] {
        f.state.spatial.ocean.set_camera_origin(
            name,
            crate::ocean::OceanPoint {
                x,
                y: a_rect.loc.y as f64,
            },
        );
    }
    f.state.retile();
    f.dispatch();
    for surface in [&a, &b] {
        f.state
            .focus_window(Some(surface.clone()), SERIAL_COUNTER.next_serial());
        f.dispatch();
        f.state.run_action(crate::config::Action::ToggleFullscreen);
        f.dispatch();
    }
    let mut outputs: Vec<_> = f
        .state
        .fullscreen
        .values()
        .map(|entry| entry.output.clone())
        .collect();
    outputs.sort();
    assert_eq!(outputs, ["A", "B"], "setup: one fullscreen tile per output");

    assert!(f.state.migrate_spatial_engine(SpatialEngine::Classic));
    f.dispatch();
    assert_fullscreen_matches_owners(&f.state, "ocean to classic");
    println!("shared reef fullscreen checked");
}

#[path = "classic_crowded_test.rs"]
mod classic_crowded_test;
#[path = "classic_ignore_min_test.rs"]
mod classic_ignore_min_test;
#[path = "engine_switch_scale_test.rs"]
mod engine_switch_scale_test;
