//! Depth Deck windows in the live overview: they show in their workspace's
//! row as dimmed cards in a trailing slot after the last tile, and picking
//! one recalls it through the deck's own pick.

use super::{action, active_workspace, card_center, id, key, query, scene};
use crate::handlers::{pointer_fixture::Fixture, workspace_actions_test::add_window_with_app_id};
use smithay::{
    input::keyboard::Keysym, reexports::wayland_server::protocol::wl_surface::WlSurface,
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
fn parked_windows_are_dimmed_cards_in_a_trailing_slot_of_their_row() {
    if isolated(
        "TIDEWM_OVERVIEW_PARKED_ROW_CHILD",
        "parked_windows_are_dimmed_cards_in_a_trailing_slot_of_their_row",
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

    // It sits after the last tile, in the row's height, and touches nothing.
    let tile = scene.placements[first_at].rect;
    let card = scene.placements[parked_at].rect;
    assert!(
        card.loc.x > tile.loc.x + tile.size.w,
        "{card:?} vs {tile:?}"
    );
    let row = scene.rows.iter().find(|row| row.workspace == 1).unwrap();
    assert!(card.loc.y >= row.rect.loc.y);
    assert!(card.loc.y + card.size.h <= row.rect.loc.y + row.rect.size.h);
    for placement in &scene.placements {
        if !placement.parked {
            assert!(!placement.rect.overlaps(card), "{:?}", placement.rect);
        }
    }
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
fn a_parked_card_is_dimmed_by_the_overviews_dim_and_has_a_matching_backing() {
    if isolated(
        "TIDEWM_OVERVIEW_PARKED_DIM_CHILD",
        "a_parked_card_is_dimmed_by_the_overviews_dim_and_has_a_matching_backing",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let (first, parked) = with_one_parked(&mut f);
    action(&mut f, "overview-open");
    let dims = |f: &Fixture| -> (f32, f32) {
        let scene = scene(f);
        let dim_of = |surface: &WlSurface| {
            scene
                .placements
                .iter()
                .find(|p| p.surface() == Some(surface))
                .unwrap()
                .dim
        };
        (dim_of(&parked), dim_of(&first))
    };
    // Default `dim` 0.45: a quarter more, 0.5625. A normal card is untouched.
    let (parked_dim, tile_dim) = dims(&f);
    assert!((parked_dim - 0.5625).abs() < 1e-6, "{parked_dim}");
    assert_eq!(tile_dim, 0.0);
    f.state.config.overview.dim = 0.2;
    assert!((dims(&f).0 - 0.25).abs() < 1e-6);
    f.state.config.overview.dim = 0.0;
    assert_eq!(dims(&f).0, 0.0);
    f.state.config.overview.dim = 0.45;

    // The black backing is the border shader filled to the middle, so it has
    // the card's own rounding. Only a dimmed card gets one.
    let Some(mut renderer) = crate::shader_effect::software_renderer() else {
        println!("parked backing checked (software GLES unavailable)");
        return;
    };
    let mut cache = None;
    let program = crate::decoration::border_program(&mut cache, &mut renderer).unwrap();
    let output = f.state.space.outputs().next().unwrap().clone();
    let scene = scene(&f);
    for placement in &scene.placements {
        let surface = placement.surface().unwrap();
        let backing = f
            .state
            .window_dim_backing(&output, placement, surface, program.clone());
        assert_eq!(backing.is_some(), placement.parked);
    }
    println!("parked backing checked");
}

#[test]
fn the_keyboard_walks_the_tiles_and_then_the_parked_cards_in_order() {
    if isolated(
        "TIDEWM_OVERVIEW_PARKED_NAV_CHILD",
        "the_keyboard_walks_the_tiles_and_then_the_parked_cards_in_order",
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let tile = f.state.focused_window_surface().unwrap();
    let older = add_window_with_app_id(&mut f, 0, None);
    f.state.activate_toplevel(&older);
    action(&mut f, "sink-window");
    let newer = add_window_with_app_id(&mut f, 1, None);
    f.state.activate_toplevel(&newer);
    action(&mut f, "sink-window");
    f.state.activate_toplevel(&tile);
    action(&mut f, "overview-open");
    assert_eq!(super::selected(&f), Some(tile.clone()));

    // Newest first, as in the deck: the tile, then `newer`, then `older`.
    for expected in [&newer, &older] {
        key(&mut f, Keysym::Right);
        assert_eq!(super::selected(&f).as_ref(), Some(expected));
    }
    // Nothing past the last parked card; Tab wraps back to the tile.
    key(&mut f, Keysym::Right);
    assert_eq!(super::selected(&f), Some(older.clone()));
    key(&mut f, Keysym::Tab);
    assert_eq!(super::selected(&f), Some(tile.clone()));
    key(&mut f, Keysym::ISO_Left_Tab);
    assert_eq!(super::selected(&f), Some(older));
}

#[test]
fn scroll_keeps_the_slot_on_the_strip_and_crops_it_with_the_row() {
    let config = CONFIG
        .replace("engine = classic", "engine = scroll")
        .replace("gaps = 0", "gaps = 0\nscroll {\n tile_proportion = 0.4\n}");
    if crate::handlers::pointer_fixture::run_isolated(
        "TIDEWM_OVERVIEW_PARKED_SCROLL_CHILD",
        &format!(
            "{}::scroll_keeps_the_slot_on_the_strip_and_crops_it_with_the_row",
            module_path!()
        ),
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let (first, parked) = with_one_parked(&mut f);
    action(&mut f, "overview-open");
    let scene = scene(&f);
    let row = scene.rows.iter().find(|row| row.active).unwrap().rect;
    let tile = scene
        .placements
        .iter()
        .find(|p| p.surface() == Some(&first))
        .unwrap();
    let card = scene
        .placements
        .iter()
        .find(|p| p.surface() == Some(&parked))
        .expect("the strip is short, so the slot is inside the row");
    assert!(card.rect.loc.x > tile.rect.loc.x + tile.rect.size.w);
    // Cropped like every card of a clipped row.
    assert_eq!(card.clip, Some(row));
    assert_eq!(tile.clip, Some(row));
    assert!(card.parked && card.dim > 0.0);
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
