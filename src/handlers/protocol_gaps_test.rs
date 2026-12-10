//! Globals added for small client-facing protocol gaps: each one must
//! actually be advertised to a client, and the helpers that cannot be
//! exercised over the wire from the fixture get a unit test here.

use super::pointer_fixture::{run_isolated, Fixture, NEXT_ID};
use crate::ipc::IpcEvent;
use std::time::{Duration, Instant};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";

/// Every interface a fresh `wl_registry` is told about. `NEXT_ID` is the
/// first client object id free after the fixture's own setup, so a second
/// registry can be requested without disturbing it.
fn advertised(fixture: &mut Fixture) -> Vec<String> {
    fixture
        .registry_globals(NEXT_ID)
        .into_iter()
        .map(|(interface, _)| interface)
        .collect()
}

#[test]
fn xdg_system_bell_is_advertised() {
    if run_isolated(
        "TIDEWM_TEST_SYSTEM_BELL",
        concat!(module_path!(), "::xdg_system_bell_is_advertised"),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let globals = advertised(&mut fixture);
    assert!(
        globals
            .iter()
            .any(|interface| interface == "xdg_system_bell_v1"),
        "{globals:?}"
    );
}

#[test]
fn data_control_globals_are_advertised() {
    if run_isolated(
        "TIDEWM_TEST_DATA_CONTROL",
        concat!(module_path!(), "::data_control_globals_are_advertised"),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let globals = advertised(&mut fixture);
    // Both variants share the same state getter and selection handler; a
    // mixup that drops one for the other must fail here.
    for interface in [
        "ext_data_control_manager_v1",
        "zwlr_data_control_manager_v1",
    ] {
        assert!(
            globals.iter().any(|advertised| advertised == interface),
            "{interface} missing from {globals:?}"
        );
    }
}

#[test]
fn virtual_pointer_is_advertised() {
    if run_isolated(
        "TIDEWM_TEST_VIRTUAL_POINTER",
        concat!(module_path!(), "::virtual_pointer_is_advertised"),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let globals = advertised(&mut fixture);
    assert!(
        globals
            .iter()
            .any(|interface| interface == "zwlr_virtual_pointer_manager_v1"),
        "{globals:?}"
    );
}

#[test]
fn wl_fixes_is_advertised() {
    if run_isolated(
        "TIDEWM_TEST_WL_FIXES",
        concat!(module_path!(), "::wl_fixes_is_advertised"),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let globals = advertised(&mut fixture);
    assert!(
        globals.iter().any(|interface| interface == "wl_fixes"),
        "{globals:?}"
    );
}

#[test]
fn system_bell_json_is_null_without_a_surface() {
    if run_isolated(
        "TIDEWM_TEST_SYSTEM_BELL_JSON",
        concat!(
            module_path!(),
            "::system_bell_json_is_null_without_a_surface"
        ),
        CONFIG,
    ) {
        return;
    }
    let (fixture, _) = Fixture::with_window();
    let line = IpcEvent::SystemBell { surface: None }.to_json_line(&fixture.state);
    let wire: serde_json::Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(wire["event"], "system-bell", "{wire}");
    assert!(wire["data"].is_null(), "{wire}");
}

#[test]
fn bell_throttle_accepts_the_first_ring_and_rejects_a_flood() {
    let now = Instant::now();
    assert!(super::xdg_system_bell::bell_allowed(None, now));
    assert!(!super::xdg_system_bell::bell_allowed(
        Some(now),
        now + Duration::from_millis(10)
    ));
    assert!(super::xdg_system_bell::bell_allowed(
        Some(now),
        now + Duration::from_millis(60)
    ));
}

#[test]
fn ringing_the_bell_is_throttled_and_names_the_window() {
    if run_isolated(
        "TIDEWM_TEST_SYSTEM_BELL_RING",
        concat!(
            module_path!(),
            "::ringing_the_bell_is_throttled_and_names_the_window"
        ),
        CONFIG,
    ) {
        return;
    }
    use smithay::wayland::xdg_system_bell::XdgSystemBellHandler;
    let (mut fixture, _) = Fixture::with_window();
    let surface = fixture
        .state
        .space
        .elements()
        .next()
        .and_then(|window| window.toplevel())
        .map(|toplevel| toplevel.wl_surface().clone())
        .expect("the fixture maps one window");

    // The first ring is accepted and recorded; an immediate repeat is
    // dropped and leaves the recorded time untouched.
    assert!(fixture.state.last_bell.is_none());
    fixture.state.ring(Some(surface.clone()));
    let first = fixture.state.last_bell.expect("the first ring is recorded");
    fixture.state.ring(Some(surface.clone()));
    assert_eq!(fixture.state.last_bell, Some(first));

    // The event for a mapped window carries that window's snapshot.
    let line = IpcEvent::SystemBell {
        surface: Some(surface),
    }
    .to_json_line(&fixture.state);
    let wire: serde_json::Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(wire["event"], "system-bell", "{wire}");
    assert!(wire["data"]["window_id"].is_number(), "{wire}");
}

#[test]
fn frame_and_pointer_globals_reach_sandboxed_clients() {
    use smithay::{
        reexports::wayland_server::Resource, wayland::security_context::SecurityContext,
    };
    use std::{os::unix::net::UnixStream, sync::Arc};

    if run_isolated(
        "TIDEWM_TEST_PROTOCOL_SANDBOX",
        concat!(
            module_path!(),
            "::frame_and_pointer_globals_reach_sandboxed_clients"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let trusted = advertised(&mut fixture);
    let creator_client_id = fixture
        .state
        .space
        .elements()
        .next()
        .unwrap()
        .toplevel()
        .unwrap()
        .wl_surface()
        .client()
        .unwrap()
        .id();
    let (server, peer) = UnixStream::pair().unwrap();
    fixture
        .state
        .display_handle
        .clone()
        .insert_client(
            server,
            Arc::new(crate::state::ClientState {
                security_context: Some(SecurityContext {
                    sandbox_engine: None,
                    app_id: None,
                    instance_id: None,
                    creator_client_id,
                }),
                ..Default::default()
            }),
        )
        .unwrap();
    peer.set_nonblocking(true).unwrap();
    let _trusted_peer = std::mem::replace(&mut fixture.peer, peer);
    let sandboxed = fixture.registry_globals(2);
    assert!(sandboxed.iter().any(|(name, _)| name == "wl_compositor"));
    for protocol in [
        "wp_alpha_modifier_v1",
        "wp_commit_timing_manager_v1",
        "wp_fifo_manager_v1",
        "wp_pointer_warp_v1",
    ] {
        // Games run in Flatpak, and these only act on the client's own surface.
        assert!(trusted.iter().any(|name| name == protocol), "{protocol}");
        assert!(
            sandboxed.iter().any(|(name, _)| name == protocol),
            "{protocol}"
        );
    }
}
