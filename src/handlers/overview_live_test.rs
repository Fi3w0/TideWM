//! The live overview over real clients: opening, the selection, picking by
//! keyboard and pointer, closing, locking, and the IPC reports.

use super::{pointer_fixture::Fixture, workspace_actions_test::add_window_with_app_id};
use crate::{ipc::test_response, tide_core::overview::model::OverviewScene};
use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::Point,
};

#[path = "bind_flags_test.rs"]
mod bind_flags_test;
#[cfg(feature = "screencast")]
#[path = "cast_target_test.rs"]
mod cast_target_test;
#[path = "hidden_capture_test.rs"]
mod hidden_capture_test;
#[path = "hold_bind_test.rs"]
mod hold_bind_test;
#[path = "modal_order_test.rs"]
mod modal_order_test;
#[path = "ocean_overview_test.rs"]
mod ocean_overview_test;
#[path = "overview_crop_test.rs"]
mod overview_crop_test;
#[path = "overview_keyboard_test.rs"]
mod overview_keyboard_test;
#[path = "overview_parked_test.rs"]
mod overview_parked_test;
#[path = "overview_scene_test.rs"]
mod overview_scene_test;
#[path = "overview_spread_fade_test.rs"]
mod overview_spread_fade_test;
#[path = "overview_spread_test.rs"]
mod overview_spread_test;
#[path = "pointer_bind_test.rs"]
mod pointer_bind_test;
#[path = "retile_engine_test.rs"]
mod retile_engine_test;

pub(super) const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\n\
gaps = 0\nanimations {\n enabled = false\n}\noverview {\n live = true\n}\n";
pub(super) const OUTPUT: &str = "pointer-output";

pub(super) fn action(f: &mut Fixture, action: &str) -> serde_json::Value {
    test_response(
        &mut f.state,
        &serde_json::json!({ "request": "action", "action": action }).to_string(),
    )
}

pub(super) fn query(f: &mut Fixture) -> serde_json::Value {
    test_response(&mut f.state, r#"{"request":"overview"}"#)["data"].clone()
}

/// Four windows: the fixture's and one more on workspace 1, one on workspace
/// 2 and one on workspace 3. Ends on workspace 1.
pub(super) fn populate(f: &mut Fixture) -> Vec<WlSurface> {
    let first = f.state.focused_window_surface().expect("fixture window");
    let a = add_window_with_app_id(f, 0, None);
    action(f, "workspace:2");
    let b = add_window_with_app_id(f, 1, None);
    action(f, "workspace:3");
    let c = add_window_with_app_id(f, 2, None);
    action(f, "workspace:1");
    vec![first, a, b, c]
}

pub(super) fn scene(f: &Fixture) -> OverviewScene {
    let output = f.state.space.outputs().next().unwrap().clone();
    f.state.overview_scene_now(&output).expect("overview scene")
}

pub(super) fn id(f: &Fixture, surface: &WlSurface) -> u64 {
    f.state.foreign_toplevel_numeric_ids[surface]
}

fn key(f: &mut Fixture, keysym: Keysym) -> bool {
    f.state
        .handle_overview_key(keysym, ModifiersState::default())
}

fn active_workspace(f: &Fixture) -> u32 {
    f.state.spatial.workspaces.layout.active_workspace(OUTPUT)
}

fn selected(f: &Fixture) -> Option<WlSurface> {
    f.state
        .live_overview
        .as_ref()
        .and_then(|overview| overview.selected.as_ref().map(|card| card.surface.clone()))
}

fn card_center(f: &Fixture, surface: &WlSurface) -> Point<f64, smithay::utils::Logical> {
    let card = scene(f)
        .cards
        .into_iter()
        .find(|card| &card.surface == surface)
        .expect("card is in the scene");
    Point::from((
        f64::from(card.visible.loc.x + card.visible.size.w / 2),
        f64::from(card.visible.loc.y + card.visible.size.h / 2),
    ))
}

fn isolated(child: &str, name: &str) -> bool {
    super::pointer_fixture::run_isolated(child, &format!("{}::{name}", module_path!()), CONFIG)
}

#[test]
fn opening_shows_a_row_per_workspace_with_the_focused_window_selected() {
    if isolated(
        "TIDEWM_OVERVIEW_OPEN_CHILD",
        "opening_shows_a_row_per_workspace_with_the_focused_window_selected",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    assert_eq!(query(&mut f)["open"], false);

    assert_eq!(action(&mut f, "overview-open")["ok"], true);
    let report = query(&mut f);
    assert_eq!(report["open"], true);
    assert_eq!(report["phase"], "open");
    assert_eq!(report["output"], OUTPUT);
    let rows = report["rows"].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| row["workspace"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
    // The focused window of the current workspace starts out selected.
    let focused = f.state.focused_window_surface().unwrap();
    assert_eq!(selected(&f), Some(focused.clone()));
    assert_eq!(report["selected"], id(&f, &focused));

    // Every window drawn by the overview is a card with a border state, and
    // exactly one of them is the selected one.
    let scene = scene(&f);
    assert!(!scene.placements.is_empty());
    let marked = scene
        .placements
        .iter()
        .filter(|placement| placement.emphasis == Some(crate::placement::CardEmphasis::Selected))
        .count();
    assert_eq!(marked, 1);
    assert!(scene
        .placements
        .iter()
        .all(|p| p.emphasis.is_some() && !p.animate_lifecycle));
    // Hidden workspaces' windows are drawn too.
    let drawn: Vec<_> = scene
        .placements
        .iter()
        .filter_map(|p| p.surface().cloned())
        .collect();
    for window in &windows[..2] {
        assert!(drawn.contains(window));
    }
    // The real desktop stays where it was.
    assert_eq!(active_workspace(&f), 1);
}

#[test]
fn the_keyboard_moves_the_selection_and_enter_picks_it() {
    if isolated(
        "TIDEWM_OVERVIEW_KEYS_CHILD",
        "the_keyboard_moves_the_selection_and_enter_picks_it",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    action(&mut f, "overview-open");

    // Down goes to the next row: the window on workspace 2.
    assert!(key(&mut f, Keysym::Down));
    assert_eq!(selected(&f), Some(windows[2].clone()));
    assert_eq!(query(&mut f)["workspace"], 2);
    assert!(key(&mut f, Keysym::Down));
    assert_eq!(selected(&f), Some(windows[3].clone()));
    assert!(key(&mut f, Keysym::Up));
    assert_eq!(selected(&f), Some(windows[2].clone()));

    // Plain keys are taken, chords are left to the keybind table.
    assert!(key(&mut f, Keysym::x));
    assert!(!f.state.handle_overview_key(
        Keysym::x,
        ModifiersState {
            logo: true,
            ..Default::default()
        }
    ));
    assert_eq!(selected(&f), Some(windows[2].clone()));

    // Enter switches to that workspace, focuses the window and closes. No
    // wave transition is queued: the rows were the transition.
    assert!(key(&mut f, Keysym::Return));
    assert_eq!(active_workspace(&f), 2);
    assert_eq!(f.state.focused_window_surface(), Some(windows[2].clone()));
    assert!(f.state.live_overview.is_none());
    assert!(f
        .state
        .render
        .motion
        .pending_workspace_transitions
        .is_empty());
    assert!(f.state.render.motion.workspace_transitions.is_empty());
    assert_eq!(query(&mut f)["open"], false);
}

#[test]
fn escape_closes_and_stays_on_the_current_workspace() {
    if isolated(
        "TIDEWM_OVERVIEW_ESC_CHILD",
        "escape_closes_and_stays_on_the_current_workspace",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    let focused = f.state.focused_window_surface();
    action(&mut f, "overview-open");
    key(&mut f, Keysym::Down);
    assert!(key(&mut f, Keysym::Escape));
    assert!(f.state.live_overview.is_none());
    assert_eq!(active_workspace(&f), 1);
    assert_eq!(f.state.focused_window_surface(), focused);
    assert_eq!(windows.len(), 4);
}

#[test]
fn clicking_a_card_picks_it_a_row_switches_and_outside_closes() {
    if isolated(
        "TIDEWM_OVERVIEW_CLICK_CHILD",
        "clicking_a_card_picks_it_a_row_switches_and_outside_closes",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    action(&mut f, "overview-open");
    // Three rows do not fit the screen: the stack scrolls with the selection.
    key(&mut f, Keysym::Down);
    key(&mut f, Keysym::Down);
    let target = card_center(&f, &windows[3]);
    f.state.overview_click(target);
    assert!(f.state.live_overview.is_none());
    assert_eq!(active_workspace(&f), 3);
    assert_eq!(f.state.focused_window_surface(), Some(windows[3].clone()));

    // A workspace with no window still has a row, and a click on it switches.
    action(&mut f, "workspace:4");
    action(&mut f, "overview-open");
    let rows = scene(&f).rows;
    let empty = rows.iter().find(|row| row.workspace == 4).expect("row 4");
    let at = Point::from((
        f64::from(empty.rect.loc.x + empty.rect.size.w / 2),
        f64::from(empty.rect.loc.y + empty.rect.size.h / 2),
    ));
    f.state.overview_click(at);
    assert_eq!(active_workspace(&f), 4);
    assert!(f.state.live_overview.is_none());

    // Outside every row: close, stay.
    action(&mut f, "overview-open");
    f.state.overview_click(Point::from((2.0, 300.0)));
    assert!(f.state.live_overview.is_none());
    assert_eq!(active_workspace(&f), 4);
}

#[test]
fn hovering_marks_a_card_and_the_wheel_steps_rows() {
    if isolated(
        "TIDEWM_OVERVIEW_HOVER_CHILD",
        "hovering_marks_a_card_and_the_wheel_steps_rows",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    action(&mut f, "overview-open");
    let at = card_center(&f, &windows[0]);
    f.state
        .overview_pointer_motion(at, smithay::backend::input::InputTime::from_millis(1));
    let hovered = scene(&f)
        .placements
        .iter()
        .filter(|p| p.emphasis == Some(crate::placement::CardEmphasis::Hovered))
        .count();
    assert_eq!(hovered, 1);
    f.state.overview_wheel(1.0);
    assert_eq!(selected(&f), Some(windows[2].clone()));
    f.state.overview_wheel(-1.0);
    assert!(selected(&f) == Some(windows[0].clone()) || selected(&f) == Some(windows[1].clone()));
}

#[test]
fn toggle_overview_follows_the_live_setting() {
    if isolated(
        "TIDEWM_OVERVIEW_TOGGLE_CHILD",
        "toggle_overview_follows_the_live_setting",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    populate(&mut f);
    action(&mut f, "toggle-overview");
    assert!(f.state.live_overview.is_some());
    assert!(f.state.overview.is_none());
    action(&mut f, "toggle-overview");
    assert!(f.state.live_overview.is_none());
    // With the setting off the old schematic overview comes up, untouched.
    f.state.config.overview.live = false;
    action(&mut f, "toggle-overview");
    assert!(f.state.live_overview.is_none());
    assert!(f.state.overview.is_some());
    assert_eq!(query(&mut f)["schematic_open"], true);
}

#[test]
fn a_session_lock_refuses_and_hides_the_overview() {
    if isolated(
        "TIDEWM_OVERVIEW_LOCK_CHILD",
        "a_session_lock_refuses_and_hides_the_overview",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    populate(&mut f);
    let output = f.state.space.outputs().next().unwrap().clone();
    f.state.session_lock = crate::state::SessionLock::Locked;
    let refused = action(&mut f, "overview-open");
    assert_eq!(refused["ok"], false);
    assert!(refused["error"].as_str().unwrap().contains("locked"));
    assert!(f.state.live_overview.is_none());

    f.state.session_lock = crate::state::SessionLock::Unlocked;
    action(&mut f, "overview-open");
    assert!(f.state.live_overview_owns(&output));
    f.state.session_lock = crate::state::SessionLock::Locked;
    // The scene is the real desktop again, and the next tick drops it.
    assert!(!f.state.live_overview_owns(&output));
    f.state.has_active_animation();
    assert!(f.state.live_overview.is_none());
}

#[test]
fn subscribers_hear_the_overview_open_move_and_close_in_order() {
    if isolated(
        "TIDEWM_OVERVIEW_EVENTS_CHILD",
        "subscribers_hear_the_overview_open_move_and_close_in_order",
    ) {
        return;
    }
    use std::io::{Read, Write};
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    let _ipc = crate::ipc::init(&mut f.event_loop).unwrap();
    let mut subscriber =
        std::os::unix::net::UnixStream::connect(crate::session_env::get("TIDEWM_SOCKET").unwrap())
            .unwrap();
    subscriber
        .write_all(b"{\"request\":\"subscribe\",\"events\":[\"overview\"]}\n")
        .unwrap();
    subscriber.set_nonblocking(true).unwrap();
    for _ in 0..8 {
        f.dispatch();
        if !f.state.ipc.subscribers.is_empty() {
            break;
        }
    }
    let drain = |subscriber: &mut std::os::unix::net::UnixStream| {
        let mut bytes = Vec::new();
        match subscriber.read_to_end(&mut bytes) {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            other => panic!("unexpected subscriber read: {other:?}"),
        }
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .filter(|line| line.get("event").is_some())
            .collect::<Vec<_>>()
    };
    drain(&mut subscriber);

    action(&mut f, "overview-open");
    key(&mut f, Keysym::Down);
    key(&mut f, Keysym::Return);
    let events = drain(&mut subscriber);
    let story: Vec<(String, bool, String)> = events
        .iter()
        .map(|event| {
            assert_eq!(event["event"], "overview-changed");
            (
                event["data"]["phase"].as_str().unwrap().to_string(),
                event["data"]["open"].as_bool().unwrap(),
                event["data"]["selected"].to_string(),
            )
        })
        .collect();
    let phases: Vec<&str> = story.iter().map(|(phase, _, _)| phase.as_str()).collect();
    assert_eq!(phases, ["open", "open", "closing", "closed"], "{story:?}");
    assert_eq!(story[0].2, id(&f, &windows[1]).to_string());
    assert_eq!(story[1].2, id(&f, &windows[2]).to_string());
    assert!(story[2].1 && !story[3].1);
    drop(subscriber);
}
