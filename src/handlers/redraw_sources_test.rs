//! `tidectl perf` names what asked each output for frames. A real client
//! commit must show up under its app_id (window) or `layer:<namespace>`
//! (layer surface) on the output that shows it, and an internal caller under
//! its own source line.

use crate::handlers::pointer_fixture::{string, Fixture, NEXT_ID, SURFACE};
use std::collections::BTreeMap;

const TOPLEVEL: u32 = SURFACE + 2;
const XDG_TOPLEVEL_SET_APP_ID: u16 = 3;
const WL_SURFACE_ATTACH: u16 = 1;
const WL_SURFACE_DAMAGE: u16 = 2;
/// The fixture window's single-pixel buffer.
const WINDOW_BUFFER: u32 = SURFACE + 4;
const WL_SURFACE_COMMIT: u16 = 6;

fn sources(fixture: &Fixture) -> BTreeMap<String, u64> {
    let output = fixture.state.space.outputs().next().unwrap();
    fixture
        .state
        .render
        .motion
        .redraw_requests
        .sources_for(output)
        .map(|sources| sources.to_map())
        .unwrap_or_default()
}

fn settle(fixture: &mut Fixture) {
    for _ in 0..3 {
        fixture.dispatch();
    }
    fixture.state.take_redraw_requests();
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    fixture
        .state
        .render
        .motion
        .redraw_requests
        .forget_sources(&output);
}

fn commit_with_damage(fixture: &mut Fixture, surface: u32) {
    fixture.request(surface, WL_SURFACE_DAMAGE, &[0, 0, 1, 1], &[]);
    fixture.request(surface, WL_SURFACE_COMMIT, &[], &[]);
    fixture.dispatch();
}

/// New content for the fixture window: its buffer again, damaged. Damage
/// without a buffer changes nothing on screen and asks for no frame.
fn commit_window_content(fixture: &mut Fixture) {
    fixture.request(SURFACE, WL_SURFACE_ATTACH, &[WINDOW_BUFFER, 0, 0], &[]);
    fixture.request(SURFACE, WL_SURFACE_DAMAGE, &[0, 0, 1, 1], &[]);
    fixture.request(SURFACE, WL_SURFACE_COMMIT, &[], &[]);
    fixture.dispatch();
}

#[test]
fn window_commits_are_counted_under_the_app_id() {
    let (mut fixture, _) = Fixture::with_window();
    fixture.request(
        TOPLEVEL,
        XDG_TOPLEVEL_SET_APP_ID,
        &[],
        &string("redraw.test"),
    );
    fixture.dispatch();
    settle(&mut fixture);

    for _ in 0..5 {
        commit_window_content(&mut fixture);
    }
    let counts = sources(&fixture);
    // One count per commit, not per damage pass of that commit.
    assert_eq!(counts.get("redraw.test"), Some(&5), "{counts:?}");
}

#[test]
fn a_window_without_app_id_or_title_is_unknown() {
    let (mut fixture, _) = Fixture::with_window();
    settle(&mut fixture);
    commit_window_content(&mut fixture);
    let counts = sources(&fixture);
    assert_eq!(counts.get("unknown"), Some(&1), "{counts:?}");
}

#[test]
fn internal_callers_are_named_by_source_line() {
    let (mut fixture, _) = Fixture::with_window();
    settle(&mut fixture);
    fixture.state.request_redraw();
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    fixture.state.request_output_redraw(&output);
    let counts = sources(&fixture);
    let callers: Vec<_> = counts
        .iter()
        .filter(|(key, _)| key.starts_with("call:") && key.contains("redraw_sources_test.rs:"))
        .collect();
    assert_eq!(callers.len(), 2, "{counts:?}");
    assert!(callers.iter().all(|(_, count)| **count == 1), "{counts:?}");
}

#[test]
fn layer_commits_are_counted_under_their_namespace() {
    let (mut fixture, _) = Fixture::with_window();
    let (registry, shell, surface, layer, buffer) =
        (NEXT_ID, NEXT_ID + 1, NEXT_ID + 2, NEXT_ID + 3, NEXT_ID + 4);
    fixture.request(1, 1, &[registry], &[]); // get_registry
    let name = fixture
        .dispatch()
        .into_iter()
        .filter(|(object, opcode, _)| *object == registry && *opcode == 0)
        .find_map(|(_, _, body)| {
            let name = u32::from_ne_bytes(body[..4].try_into().unwrap());
            let length = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
            (&body[8..8 + length - 1] == b"zwlr_layer_shell_v1").then_some(name)
        })
        .expect("layer shell global");
    let mut tail = string("zwlr_layer_shell_v1");
    tail.extend_from_slice(&1_u32.to_ne_bytes());
    tail.extend_from_slice(&shell.to_ne_bytes());
    fixture.request(registry, 0, &[name], &tail);
    fixture.request(3, 0, &[surface], &[]); // create_surface
    fixture.request(shell, 0, &[layer, surface, 0, 0], &string("redraw-bar"));
    fixture.request(layer, 1, &[15], &[]); // anchor all edges
    fixture.request(surface, WL_SURFACE_COMMIT, &[], &[]);
    let serial = fixture
        .dispatch()
        .into_iter()
        .find(|(object, opcode, _)| *object == layer && *opcode == 0)
        .map(|(_, _, body)| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        .expect("layer configure");
    fixture.request(layer, 6, &[serial], &[]); // ack_configure
    fixture.request(5, 1, &[buffer, u32::MAX, 0, 0, u32::MAX], &[]);
    fixture.request(surface, 1, &[buffer, 0, 0], &[]); // attach
    fixture.request(surface, WL_SURFACE_COMMIT, &[], &[]);
    fixture.dispatch();
    settle(&mut fixture);

    for _ in 0..4 {
        commit_with_damage(&mut fixture, surface);
    }
    let counts = sources(&fixture);
    assert_eq!(counts.get("layer:redraw-bar"), Some(&4), "{counts:?}");
}
