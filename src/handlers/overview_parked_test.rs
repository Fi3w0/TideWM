//! Depth Deck windows in the live overview: they show in their workspace's
//! row as dimmed cards, and picking one recalls it through the deck's own
//! pick.

use super::{action, active_workspace, card_center, id, key, query, scene};
use crate::handlers::{pointer_fixture::Fixture, workspace_actions_test::add_window_with_app_id};
use smithay::{
    backend::renderer::element::Element, input::keyboard::Keysym,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\n\
gaps = 0\nanimations {\n enabled = false\n}\noverview {\n live = true\n}\n\
depth_deck {\n enabled = true\n}\n";

fn isolated(child: &str, name: &str) -> bool {
    crate::handlers::pointer_fixture::run_isolated(
        child,
        &format!("{}::{name}", module_path!()),
        CONFIG,
    )
}

/// The fixture's window and `second`, which is then parked. Returns both.
fn with_one_parked(f: &mut Fixture) -> (WlSurface, WlSurface) {
    let first = f.state.focused_window_surface().expect("fixture window");
    let second = add_window_with_app_id(f, 0, None);
    f.state.activate_toplevel(&second);
    assert_eq!(action(f, "sink-window")["ok"], true);
    assert!(f
        .state
        .spatial
        .workspaces
        .classic_depth
        .entry(&second)
        .is_some());
    (first, second)
}

#[test]
fn parked_windows_are_dimmed_cards_in_their_workspace_row() {
    if isolated(
        "TIDEWM_OVERVIEW_PARKED_ROW_CHILD",
        "parked_windows_are_dimmed_cards_in_their_workspace_row",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let (first, parked) = with_one_parked(&mut f);
    action(&mut f, "overview-open");

    let scene = scene(&f);
    let by_surface = |surface: &WlSurface| {
        scene
            .placements
            .iter()
            .position(|placement| placement.surface() == Some(surface))
    };
    let first_at = by_surface(&first).expect("the tiled window has a card");
    let parked_at = by_surface(&parked).expect("the parked window has a card");
    assert!(!scene.placements[first_at].parked);
    assert!(scene.placements[parked_at].parked);
    // In front of the tiles, and inside the row it belongs to.
    assert!(parked_at < first_at);
    let row = scene.rows.iter().find(|row| row.workspace == 1).unwrap();
    assert!(row.rect.contains_rect(scene.cards[parked_at].visible));
    assert_eq!(scene.cards[parked_at].workspace, 1);
    // Exactly one parked card, and the report names it.
    assert_eq!(scene.placements.iter().filter(|p| p.parked).count(), 1);
    let report = query(&mut f);
    assert_eq!(
        report["rows"][0]["parked"],
        serde_json::json!([id(&f, &parked)])
    );
    assert!(report["rows"][0]["windows"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!(id(&f, &parked))));

    // The dim: one flat fill over the parked card only, and none without one.
    let output = f.state.space.outputs().next().unwrap().clone();
    let dims = f.state.overview_parked_dims(&output, &scene.placements);
    assert_eq!(dims.len(), 1);
    assert!(dims[0].alpha() > 0.0 && dims[0].alpha() < 1.0);
    let tiled: Vec<_> = scene
        .placements
        .iter()
        .filter(|placement| !placement.parked)
        .cloned()
        .collect();
    assert!(f.state.overview_parked_dims(&output, &tiled).is_empty());
    // Opening the overview left the window parked.
    assert!(f
        .state
        .spatial
        .workspaces
        .classic_depth
        .entry(&parked)
        .is_some());
}

#[test]
fn opening_closes_only_the_decks_own_picker() {
    if isolated(
        "TIDEWM_OVERVIEW_PARKED_PICKER_CHILD",
        "opening_closes_only_the_decks_own_picker",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let (_, parked) = with_one_parked(&mut f);
    action(&mut f, "dive");
    assert!(f.state.spatial.workspaces.classic_depth.view().is_some());
    action(&mut f, "overview-open");
    assert!(f.state.spatial.workspaces.classic_depth.view().is_none());
    assert!(f
        .state
        .spatial
        .workspaces
        .classic_depth
        .entry(&parked)
        .is_some());
    assert!(f.state.overview_shows(&parked));
}

#[test]
fn clicking_a_parked_card_recalls_and_focuses_it() {
    if isolated(
        "TIDEWM_OVERVIEW_PARKED_CLICK_CHILD",
        "clicking_a_parked_card_recalls_and_focuses_it",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let (_, parked) = with_one_parked(&mut f);
    action(&mut f, "overview-open");
    let at = card_center(&f, &parked);
    f.state.overview_click(at);

    assert!(f
        .state
        .spatial
        .workspaces
        .classic_depth
        .entry(&parked)
        .is_none());
    assert!(f.state.spatial.workspaces.layout.contains(&parked));
    assert_eq!(f.state.focused_window_surface(), Some(parked));
    // Without animation the close lands at once.
    assert!(f
        .state
        .live_overview
        .as_ref()
        .is_none_or(|overview| overview.closing));
    assert_eq!(active_workspace(&f), 1);
}

#[test]
fn the_keyboard_recalls_a_parked_window_from_another_workspace() {
    if isolated(
        "TIDEWM_OVERVIEW_PARKED_KEY_CHILD",
        "the_keyboard_recalls_a_parked_window_from_another_workspace",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    action(&mut f, "workspace:2");
    let parked = add_window_with_app_id(&mut f, 0, None);
    f.state.activate_toplevel(&parked);
    assert_eq!(action(&mut f, "sink-window")["ok"], true);
    action(&mut f, "workspace:1");
    action(&mut f, "overview-open");

    // Workspace 2 has nothing but a parked window, and still has its row.
    let report = query(&mut f);
    let rows = report["rows"].as_array().unwrap();
    assert!(rows
        .iter()
        .any(|row| row["workspace"] == 2 && row["parked"] == serde_json::json!([id(&f, &parked)])));
    // Walk to the card and pick it.
    for _ in 0..8 {
        if super::selected(&f) == Some(parked.clone()) {
            break;
        }
        key(&mut f, Keysym::Tab);
    }
    assert_eq!(super::selected(&f), Some(parked.clone()));
    key(&mut f, Keysym::Return);

    assert_eq!(active_workspace(&f), 2);
    assert!(f
        .state
        .spatial
        .workspaces
        .classic_depth
        .entry(&parked)
        .is_none());
    assert_eq!(f.state.focused_window_surface(), Some(parked));
}

#[test]
fn without_the_live_overview_nothing_changes_for_parked_windows() {
    if isolated(
        "TIDEWM_OVERVIEW_PARKED_OFF_CHILD",
        "without_the_live_overview_nothing_changes_for_parked_windows",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let (_, parked) = with_one_parked(&mut f);
    f.state.config.overview.live = false;
    action(&mut f, "overview-open");
    assert!(f.state.live_overview.is_none());
    assert!(f.state.overview.is_some());
    assert!(f
        .state
        .spatial
        .workspaces
        .classic_depth
        .entry(&parked)
        .is_some());
}
