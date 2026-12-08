//! The live overview and the keyboard, with a real layer-shell client: the
//! overview takes the keyboard from a layer surface that held it, and hands
//! it back when it closes. The client holds a `wl_keyboard`, so each handoff
//! is checked as the enter and leave events it receives, not only as
//! compositor state.

use super::{action, key, query, selected};
use crate::handlers::{
    pointer_fixture::{run_isolated, string, Fixture, NEXT_ID},
    workspace_actions_test::add_window_with_app_id,
};
use crate::tide_core::overview::model::CardRef;
use smithay::{
    desktop::layer_map_for_output,
    input::keyboard::Keysym,
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
    utils::SERIAL_COUNTER,
};

const KEYBOARD: u32 = NEXT_ID + 10;
const REGISTRY: u32 = NEXT_ID + 11;
const SHELL: u32 = NEXT_ID + 12;
/// First id of the first layer surface; each one uses four.
const FIRST_LAYER: u32 = NEXT_ID + 13;
const WL_KEYBOARD_ENTER: u16 = 1;
const WL_KEYBOARD_LEAVE: u16 = 2;
const TOP: u32 = 2;
const OVERLAY: u32 = 3;
const EXCLUSIVE: u32 = 1;
const ON_DEMAND: u32 = 2;

fn isolated(child: &str, name: &str) -> bool {
    run_isolated(child, &format!("{}::{name}", module_path!()), super::CONFIG)
}

/// The fixture's window plus two more, a `wl_keyboard` on the client's seat
/// and the layer shell bound. Returns the two new windows.
fn setup() -> (Fixture, WlSurface, WlSurface) {
    let (mut f, _) = Fixture::with_window();
    let a = add_window_with_app_id(&mut f, 0, None);
    let b = add_window_with_app_id(&mut f, 1, None);
    f.state.activate_toplevel(&b);
    f.request(7, 1, &[KEYBOARD], &[]); // wl_seat.get_keyboard
    f.dispatch();
    let globals = f.registry_globals(REGISTRY);
    f.bind_global(REGISTRY, &globals, "zwlr_layer_shell_v1", SHELL, 4);
    f.dispatch();
    (f, a, b)
}

/// Maps layer `slot` (0, 1, ...) on `layer` with `interactivity`, drawn as one
/// pixel stretched over 200x80. Returns its `wl_surface`.
fn map_layer(f: &mut Fixture, slot: u32, layer: u32, interactivity: u32) -> WlSurface {
    let surface = FIRST_LAYER + slot * 4;
    let (layer_surface, viewport, buffer) = (surface + 1, surface + 2, surface + 3);
    f.request(3, 0, &[surface], &[]); // wl_compositor.create_surface
    f.request(
        SHELL,
        0,
        &[layer_surface, surface, 0, layer],
        &string("overview-test"),
    ); // get_layer_surface
    f.request(layer_surface, 1, &[1 | 4], &[]); // anchor top, left
    f.request(layer_surface, 0, &[200, 80], &[]); // set_size
    f.request(layer_surface, 4, &[interactivity], &[]); // set_keyboard_interactivity
    f.request(surface, 6, &[], &[]); // initial commit
    let serial = f
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            (object == layer_surface && opcode == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("the layer surface is configured");
    f.request(layer_surface, 6, &[serial], &[]); // ack_configure
    f.request(6, 1, &[viewport, surface], &[]); // wp_viewporter.get_viewport
    f.request(viewport, 2, &[200, 80], &[]); // set_destination
    f.request(5, 1, &[buffer, 0, u32::MAX, 0, u32::MAX], &[]); // one-pixel buffer
    f.request(surface, 1, &[buffer, 0, 0], &[]); // attach
    f.request(surface, 6, &[], &[]); // commit
    f.dispatch();
    f.state
        .space
        .outputs()
        .find_map(|output| {
            layer_map_for_output(output)
                .layers()
                .map(|layer| layer.wl_surface().clone())
                .find(|candidate| candidate.id().protocol_id() == surface)
        })
        .expect("the layer surface is mapped")
}

fn unmap_layer(f: &mut Fixture, slot: u32) {
    let surface = FIRST_LAYER + slot * 4;
    f.request(surface, 1, &[0, 0, 0], &[]); // attach null
    f.request(surface, 6, &[], &[]); // commit
    f.dispatch();
}

fn seat_focus(f: &Fixture) -> Option<WlSurface> {
    f.state.seat.get_keyboard().unwrap().current_focus()
}

/// The surface ids the client was sent `opcode` for, on its keyboard.
fn keyboard_events(events: &[(u32, u16, Vec<u8>)], opcode: u16) -> Vec<u32> {
    events
        .iter()
        .filter(|(object, op, _)| (*object, *op) == (KEYBOARD, opcode))
        .map(|(_, _, body)| u32::from_ne_bytes(body[4..8].try_into().unwrap()))
        .collect()
}

#[test]
fn an_exclusive_layer_gives_up_the_keyboard_to_the_overview_and_gets_it_back() {
    if isolated(
        "TIDEWM_OVERVIEW_KB_EXCLUSIVE_CHILD",
        "an_exclusive_layer_gives_up_the_keyboard_to_the_overview_and_gets_it_back",
    ) {
        return;
    }
    let (mut f, _a, _b) = setup();
    let layer = map_layer(&mut f, 0, OVERLAY, EXCLUSIVE);
    assert_eq!(seat_focus(&f), Some(layer.clone()));
    f.dispatch();

    // Opening used to be refused while a layer held the keyboard.
    assert_eq!(action(&mut f, "overview-open")["ok"], true);
    assert_eq!(query(&mut f)["open"], true);
    assert_eq!(seat_focus(&f), None, "the overview owns the keyboard");
    let events = f.dispatch();
    assert_eq!(
        keyboard_events(&events, WL_KEYBOARD_LEAVE),
        [layer.id().protocol_id()]
    );
    // The layer still wants it; nothing about it was forgotten.
    assert!(f.state.exclusive_layer().is_some());

    // The overview's own keys still work with nothing focused.
    assert!(key(&mut f, Keysym::Left));
    assert_eq!(seat_focus(&f), None);

    key(&mut f, Keysym::Escape);
    assert_eq!(seat_focus(&f), Some(layer.clone()));
    let events = f.dispatch();
    assert_eq!(
        keyboard_events(&events, WL_KEYBOARD_ENTER),
        [layer.id().protocol_id()]
    );
    f.state.has_active_animation();
    assert!(f.state.live_overview.is_none());
    assert_eq!(seat_focus(&f), Some(layer));
}

#[test]
fn an_on_demand_layer_gets_the_keyboard_back_on_escape_but_a_pick_wins() {
    if isolated(
        "TIDEWM_OVERVIEW_KB_ON_DEMAND_CHILD",
        "an_on_demand_layer_gets_the_keyboard_back_on_escape_but_a_pick_wins",
    ) {
        return;
    }
    let (mut f, a, _b) = setup();
    let layer = map_layer(&mut f, 0, TOP, ON_DEMAND);
    assert_eq!(seat_focus(&f), Some(layer.clone()));
    f.dispatch();

    // Escape: back to the launcher.
    action(&mut f, "overview-open");
    assert_eq!(seat_focus(&f), None);
    assert_eq!(
        keyboard_events(&f.dispatch(), WL_KEYBOARD_LEAVE),
        [layer.id().protocol_id()]
    );
    key(&mut f, Keysym::Escape);
    assert_eq!(seat_focus(&f), Some(layer.clone()));
    f.state.has_active_animation();
    assert!(f.state.live_overview.is_none());
    f.dispatch();

    // Picking a window: the window, not the launcher, takes the keyboard.
    action(&mut f, "overview-open");
    assert_eq!(seat_focus(&f), None);
    let output = f.state.space.outputs().next().unwrap().clone();
    let overview = f.state.live_overview.as_mut().unwrap();
    overview.selected = Some(CardRef {
        output: output.name(),
        surface: a.clone(),
    });
    assert_eq!(selected(&f), Some(a.clone()));
    key(&mut f, Keysym::Return);
    assert_eq!(f.state.focused_window_surface(), Some(a.clone()));
    assert_eq!(seat_focus(&f), Some(a));
    f.state.has_active_animation();
    assert!(f.state.live_overview.is_none());
}

#[test]
fn a_pick_focuses_the_window_even_over_an_exclusive_layer() {
    if isolated(
        "TIDEWM_OVERVIEW_KB_EXCLUSIVE_PICK_CHILD",
        "a_pick_focuses_the_window_even_over_an_exclusive_layer",
    ) {
        return;
    }
    let (mut f, a, _b) = setup();
    let layer = map_layer(&mut f, 0, OVERLAY, EXCLUSIVE);
    assert_eq!(seat_focus(&f), Some(layer.clone()));
    f.dispatch();
    action(&mut f, "overview-open");
    assert_eq!(seat_focus(&f), None);
    f.dispatch();

    let output = f.state.space.outputs().next().unwrap().clone();
    f.state.live_overview.as_mut().unwrap().selected = Some(CardRef {
        output: output.name(),
        surface: a.clone(),
    });
    key(&mut f, Keysym::Return);
    // The bar or launcher still exists and still asks, but the pick wins.
    assert!(f.state.exclusive_layer().is_some());
    assert_eq!(f.state.focused_window_surface(), Some(a.clone()));
    assert_eq!(seat_focus(&f), Some(a.clone()));
    f.state.has_active_animation();
    assert!(f.state.live_overview.is_none());
    assert_eq!(seat_focus(&f), Some(a.clone()));
    // The layer never gets the keyboard on the way; the close hands it to
    // the window that had it before the pick, then the pick moves it to `a`.
    let enters = keyboard_events(&f.dispatch(), WL_KEYBOARD_ENTER);
    assert_eq!(enters.last(), Some(&a.id().protocol_id()));
    assert!(!enters.contains(&layer.id().protocol_id()), "{enters:?}");

    // A second overview closed with Escape hands the keyboard to the window
    // that had it, not back to the layer that yielded.
    action(&mut f, "overview-open");
    key(&mut f, Keysym::Escape);
    f.state.has_active_animation();
    assert_eq!(seat_focus(&f), Some(a));

    // Once that layer goes and comes back, it holds the keyboard again.
    unmap_layer(&mut f, 0);
    let again = map_layer(&mut f, 1, OVERLAY, EXCLUSIVE);
    assert_eq!(seat_focus(&f), Some(again));
}

#[test]
fn closing_without_the_layer_returns_the_keyboard_to_the_previous_window() {
    if isolated(
        "TIDEWM_OVERVIEW_KB_GONE_CHILD",
        "closing_without_the_layer_returns_the_keyboard_to_the_previous_window",
    ) {
        return;
    }
    let (mut f, _a, b) = setup();
    let layer = map_layer(&mut f, 0, TOP, ON_DEMAND);
    assert_eq!(seat_focus(&f), Some(layer));
    action(&mut f, "overview-open");
    assert_eq!(seat_focus(&f), None);

    // The launcher goes away while the overview is up.
    unmap_layer(&mut f, 0);
    assert!(f.state.live_overview.is_some());
    key(&mut f, Keysym::Escape);
    f.state.has_active_animation();
    assert!(f.state.live_overview.is_none());
    assert_eq!(f.state.focused_window_surface(), Some(b.clone()));
    assert_eq!(seat_focus(&f), Some(b));
}

#[test]
fn a_locked_session_neither_opens_the_overview_nor_gives_it_the_keyboard() {
    if isolated(
        "TIDEWM_OVERVIEW_KB_LOCK_CHILD",
        "a_locked_session_neither_opens_the_overview_nor_gives_it_the_keyboard",
    ) {
        return;
    }
    let (mut f, _a, _b) = setup();
    let layer = map_layer(&mut f, 0, TOP, ON_DEMAND);
    assert_eq!(seat_focus(&f), Some(layer));

    // Locked: the open is refused and the keyboard stays where the lock put it.
    f.state.session_lock = crate::state::SessionLock::Locked;
    f.state
        .reconcile_keyboard_focus(SERIAL_COUNTER.next_serial());
    let before = seat_focus(&f);
    let refused = action(&mut f, "overview-open");
    assert_eq!(refused["ok"], false);
    assert!(f.state.live_overview.is_none());
    assert_eq!(seat_focus(&f), before);

    // Locking with the overview up drops it, and the overview keeps no hold
    // on the keyboard that the lock should have.
    f.state.session_lock = crate::state::SessionLock::Unlocked;
    f.state
        .reconcile_keyboard_focus(SERIAL_COUNTER.next_serial());
    action(&mut f, "overview-open");
    assert_eq!(seat_focus(&f), None);
    f.state.session_lock = crate::state::SessionLock::Locked;
    f.state.has_active_animation();
    assert!(f.state.live_overview.is_none());
    let output = f.state.space.outputs().next().unwrap().clone();
    assert!(!f.state.live_overview_owns(&output));
    assert_eq!(
        seat_focus(&f),
        None,
        "no lock surface is registered, so nothing holds the keyboard"
    );
}
