//! Foreign-toplevel state replay and the session-lock gate.

use super::{replay_state, state_bytes};
use crate::handlers::pointer_fixture::{run_isolated, string, Fixture, NEXT_ID, SURFACE};

const HANDLE_SET_MAXIMIZED: u16 = 0;
const HANDLE_CLOSE: u16 = 5;
const HANDLE_SET_FULLSCREEN: u16 = 8;
const XDG_TOPLEVEL_CLOSE: u16 = 1;

fn wire_string(body: &[u8]) -> String {
    let length = u32::from_ne_bytes(body[..4].try_into().unwrap()) as usize;
    String::from_utf8(body[4..4 + length - 1].to_vec()).unwrap()
}

/// Binds the manager through a fresh registry and returns the handle the
/// compositor announced for the fixture's one window.
fn bind_handle(fixture: &mut Fixture) -> u32 {
    let registry = NEXT_ID;
    let manager = NEXT_ID + 1;
    fixture.request(1, 1, &[registry], &[]);
    let name = fixture
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            ((object, opcode) == (registry, 0)
                && wire_string(&body[4..]) == "zwlr_foreign_toplevel_manager_v1")
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("zwlr_foreign_toplevel_manager_v1 is advertised");
    let mut tail = string("zwlr_foreign_toplevel_manager_v1");
    tail.extend_from_slice(&3u32.to_ne_bytes());
    tail.extend_from_slice(&manager.to_ne_bytes());
    fixture.request(registry, 0, &[name], &tail);
    fixture
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            ((object, opcode) == (manager, 0))
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("the mapped window is announced")
}

#[test]
fn close_maximize_and_fullscreen_are_refused_while_locked() {
    if run_isolated(
        "TIDEWM_TEST_FOREIGN_TOPLEVEL_LOCKED",
        concat!(
            module_path!(),
            "::close_maximize_and_fullscreen_are_refused_while_locked"
        ),
        "engine = classic\nwelcome_hint = false\nanimations {\n enabled = false\n}\n",
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let handle = bind_handle(&mut fixture);
    let surface = fixture
        .state
        .space
        .elements()
        .next()
        .and_then(|window| window.toplevel().map(|t| t.wl_surface().clone()))
        .unwrap();
    let toplevel = SURFACE + 2;

    fixture.state.session_lock = crate::state::SessionLock::Locked;
    fixture.request(handle, HANDLE_SET_FULLSCREEN, &[0], &[]);
    fixture.request(handle, HANDLE_SET_MAXIMIZED, &[], &[]);
    fixture.request(handle, HANDLE_CLOSE, &[], &[]);
    let events = fixture.dispatch();
    assert!(!fixture.state.fullscreen.contains_key(&surface));
    assert!(!fixture.state.maximized.contains_key(&surface));
    assert!(
        !events
            .iter()
            .any(|(object, opcode, _)| (*object, *opcode) == (toplevel, XDG_TOPLEVEL_CLOSE)),
        "close reached the window behind the lock"
    );

    fixture.state.session_lock = crate::state::SessionLock::Unlocked;
    fixture.request(handle, HANDLE_CLOSE, &[], &[]);
    let events = fixture.dispatch();
    assert!(events
        .iter()
        .any(|(object, opcode, _)| (*object, *opcode) == (toplevel, XDG_TOPLEVEL_CLOSE)));
}

#[test]
fn replay_state_returns_last_broadcast_or_empty() {
    assert!(replay_state(&None).is_empty());
    let expected = state_bytes(true, false, true);
    assert_eq!(replay_state(&Some(expected.clone())), expected);
}
