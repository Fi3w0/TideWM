//! The spread over real clients: which windows it holds, how they are
//! drawn, keyboard and pointer in the grid, middle click, and the actions.

use super::{
    action, active_workspace, card_center, id, key, populate, query, scene, selected, OUTPUT,
};
use crate::{
    config::SpreadScope,
    handlers::{
        pointer_fixture::{run_isolated, Fixture, NEXT_ID, SURFACE},
        workspace_actions_test::add_window_with_app_id,
    },
};
use smithay::{
    input::keyboard::Keysym,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle},
};

const BASE: &str = "welcome_hint = false\nwater_effects = false\ngaps = 0\n";
const STILL: &str = "animations {\n enabled = false\n}\n";

fn config(extra: &str) -> String {
    format!("engine = classic\n{BASE}{STILL}overview {{\n live = true\n}}\n{extra}")
}

fn isolated(child: &str, name: &str, config: &str) -> bool {
    run_isolated(child, &format!("{}::{name}", module_path!()), config)
}

fn open_spread(f: &mut Fixture) {
    assert_eq!(action(f, "overview-open:spread")["ok"], true);
}

fn overlaps(a: Rectangle<i32, Logical>, b: Rectangle<i32, Logical>) -> bool {
    a.loc.x < b.loc.x + b.size.w
        && b.loc.x < a.loc.x + a.size.w
        && a.loc.y < b.loc.y + b.size.h
        && b.loc.y < a.loc.y + a.size.h
}

fn card_of(f: &Fixture, surface: &WlSurface) -> Rectangle<i32, Logical> {
    scene(f)
        .cards
        .into_iter()
        .find(|card| &card.surface == surface)
        .expect("the window has a card")
        .visible
}

#[test]
fn every_window_of_the_output_is_one_card_and_other_workspaces_fade() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_ALL_CHILD",
        "every_window_of_the_output_is_one_card_and_other_workspaces_fade",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    open_spread(&mut f);

    let report = query(&mut f);
    assert_eq!(report["open"], true);
    assert_eq!(report["mode"], "spread");
    assert_eq!(report["phase"], "open");
    let scene = scene(&f);
    assert!(scene.rows.is_empty(), "the spread has no rows");
    assert_eq!(scene.cards.len(), 4);
    assert_eq!(scene.placements.len(), 4);
    for window in &windows {
        assert_eq!(
            scene.cards.iter().filter(|c| &c.surface == window).count(),
            1
        );
    }
    // Cards never overlap and all sit on the output.
    let output = f.state.space.outputs().next().unwrap().clone();
    let geometry = f.state.space.output_geometry(&output).unwrap();
    for (i, a) in scene.cards.iter().enumerate() {
        assert!(geometry.contains_rect(a.visible), "{:?}", a.visible);
        for b in &scene.cards[i + 1..] {
            assert!(!overlaps(a.visible, b.visible));
        }
    }
    // Windows of the current workspace are plain, the others faded.
    for (card, placement) in scene.cards.iter().zip(&scene.placements) {
        if card.workspace == 1 {
            assert_eq!(placement.dim, 0.0);
        } else {
            assert!((placement.dim - 0.3).abs() < 1e-6, "{}", placement.dim);
        }
        assert!(!placement.animate_lifecycle);
        assert!(!placement.is_fullscreen());
    }
    // Opening moved nothing.
    assert_eq!(active_workspace(&f), 1);
    // Closing returns to the desktop.
    assert_eq!(action(&mut f, "overview-close")["ok"], true);
    assert!(f.state.live_overview.is_none());
}

#[test]
fn the_workspace_scope_shows_only_the_current_workspace() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_SCOPE_CHILD",
        "the_workspace_scope_shows_only_the_current_workspace",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    f.state.config.overview.spread_scope = SpreadScope::Workspace;
    open_spread(&mut f);
    let cards = scene(&f).cards;
    assert_eq!(cards.len(), 2);
    assert!(cards.iter().all(|card| card.workspace == 1));
    assert!(cards
        .iter()
        .all(|card| windows[..2].contains(&card.surface)));
    // With the fade off, other workspaces' windows are drawn plain.
    action(&mut f, "overview-close");
    f.state.config.overview.spread_scope = SpreadScope::Output;
    f.state.config.overview.spread_fade = 0.0;
    open_spread(&mut f);
    let scene = scene(&f);
    assert_eq!(scene.cards.len(), 4);
    assert!(scene.placements.iter().all(|p| p.dim == 0.0));
}

#[test]
fn scratchpad_windows_are_left_out_and_pinned_ones_show_once() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_PIN_CHILD",
        "scratchpad_windows_are_left_out_and_pinned_ones_show_once",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    // The last window on workspace 1 goes to the scratchpad.
    let hidden = f.state.focused_window_surface().unwrap();
    action(&mut f, "move-to-scratchpad");
    // A window on workspace 2 is pinned and so follows to every workspace.
    action(&mut f, "workspace:2");
    action(&mut f, "toggle-pin");
    let pinned = f.state.focused_window_surface().unwrap();
    action(&mut f, "workspace:1");
    open_spread(&mut f);
    let scene = scene(&f);
    assert!(
        scene.cards.iter().all(|card| card.surface != hidden),
        "a scratchpad window has a card"
    );
    assert_eq!(
        scene.cards.iter().filter(|c| c.surface == pinned).count(),
        1
    );
    assert_eq!(scene.placements.iter().filter(|p| p.pin_mark).count(), 1);
    // The pinned window counts as current: it is not faded.
    let at = scene
        .cards
        .iter()
        .position(|c| c.surface == pinned)
        .unwrap();
    assert_eq!(scene.placements[at].dim, 0.0);
    assert!(windows.contains(&pinned));
}

#[test]
fn the_spread_works_without_the_live_rows_and_the_bare_actions_stay_rows() {
    let config = format!("engine = classic\n{BASE}{STILL}");
    if isolated(
        "TIDEWM_SPREAD_NOLIVE_CHILD",
        "the_spread_works_without_the_live_rows_and_the_bare_actions_stay_rows",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    populate(&mut f);
    // `live = false`: the bare action is the schematic overview.
    action(&mut f, "toggle-overview");
    assert!(f.state.live_overview.is_none() && f.state.overview.is_some());
    action(&mut f, "toggle-overview");
    assert!(f.state.overview.is_none());
    // The spread is asked for by name and does not need the switch.
    action(&mut f, "toggle-overview:spread");
    assert!(f.state.overview.is_none());
    assert_eq!(query(&mut f)["mode"], "spread");
    // A bare toggle closes it rather than stacking the schematic on it.
    action(&mut f, "toggle-overview");
    assert!(f.state.live_overview.is_none());
    assert!(f.state.overview.is_none());
    action(&mut f, "overview-open:spread");
    action(&mut f, "overview-close");
    assert!(f.state.live_overview.is_none());
    // Turning `live` off or on in a reload does not end a spread: it has
    // no `live` setting to lose.
    action(&mut f, "overview-open:spread");
    f.state.has_active_animation();
    assert!(f.state.live_overview.is_some());
}

#[test]
fn the_overview_actions_take_a_mode_and_a_second_mode_replaces_the_first() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_ACTIONS_CHILD",
        "the_overview_actions_take_a_mode_and_a_second_mode_replaces_the_first",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    populate(&mut f);
    // The bare toggle is the rows, as ever.
    action(&mut f, "toggle-overview");
    assert_eq!(query(&mut f)["mode"], "rows");
    action(&mut f, "toggle-overview");
    assert_eq!(query(&mut f)["open"], false);
    assert_eq!(query(&mut f)["mode"], serde_json::Value::Null);

    action(&mut f, "overview-open:spread");
    assert_eq!(query(&mut f)["mode"], "spread");
    // Opening the other mode swaps; opening the same one is a no-op.
    assert_eq!(action(&mut f, "overview-open:rows")["ok"], true);
    assert_eq!(query(&mut f)["mode"], "rows");
    assert!(!f.state.live_overview.as_ref().unwrap().closing);
    assert_eq!(action(&mut f, "overview-open:rows")["ok"], true);
    action(&mut f, "overview-open:spread");
    assert_eq!(query(&mut f)["mode"], "spread");
    // A toggle of either name closes whichever is up.
    action(&mut f, "toggle-overview:rows");
    assert!(f.state.live_overview.is_none());
    action(&mut f, "toggle-overview:spread");
    assert_eq!(query(&mut f)["mode"], "spread");
    action(&mut f, "toggle-overview");
    assert!(f.state.live_overview.is_none());

    // A name that is not a mode is an error, and opens nothing.
    let refused = action(&mut f, "overview-open:grid");
    assert_eq!(refused["ok"], false);
    assert!(f.state.live_overview.is_none() && f.state.overview.is_none());

    // The session lock refuses, as it does the rows.
    f.state.session_lock = crate::state::SessionLock::Locked;
    let refused = action(&mut f, "overview-open:spread");
    assert_eq!(refused["ok"], false);
    assert!(refused["error"].as_str().unwrap().contains("locked"));
    assert!(f.state.live_overview.is_none());
}

#[test]
fn arrows_hjkl_and_tab_walk_the_grid() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_KEYS_CHILD",
        "arrows_hjkl_and_tab_walk_the_grid",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    populate(&mut f);
    open_spread(&mut f);
    // The focused window starts out selected.
    let start = selected(&f).expect("a selection");
    assert_eq!(Some(start.clone()), f.state.focused_window_surface());

    // Tab visits every card once in reading order, and wraps.
    let cards = scene(&f).cards;
    let mut order: Vec<_> = cards.iter().collect();
    order.sort_by_key(|card| (card.row, card.visible.loc.x));
    let first = order[0].surface.clone();
    // Walk back to the start of the order, then forward through everything.
    while selected(&f) != Some(first.clone()) {
        assert!(key(&mut f, Keysym::ISO_Left_Tab));
    }
    let mut seen = vec![first.clone()];
    for _ in 1..cards.len() {
        key(&mut f, Keysym::Tab);
        seen.push(selected(&f).unwrap());
    }
    let expected: Vec<_> = order.iter().map(|card| card.surface.clone()).collect();
    assert_eq!(seen, expected);
    key(&mut f, Keysym::Tab);
    assert_eq!(selected(&f), Some(first.clone()), "Tab wraps");

    // Right and l move along the row, Down and j to the row below.
    let rect_of = |f: &Fixture, s: &WlSurface| card_of(f, s);
    let row_of = |f: &Fixture, s: &WlSurface| {
        scene(f)
            .cards
            .iter()
            .find(|card| &card.surface == s)
            .unwrap()
            .row
    };
    let rows = order.iter().map(|card| card.row).max().unwrap();
    assert!(rows >= 1, "four windows make more than one grid row");
    key(&mut f, Keysym::Down);
    let below = selected(&f).unwrap();
    assert_eq!(row_of(&f, &below), 1);
    key(&mut f, Keysym::k);
    assert_eq!(selected(&f), Some(first.clone()));
    let before = rect_of(&f, &first);
    key(&mut f, Keysym::Right);
    let right = selected(&f).unwrap();
    assert_ne!(right, first);
    assert!(rect_of(&f, &right).loc.x > before.loc.x);
    key(&mut f, Keysym::h);
    assert_eq!(selected(&f), Some(first.clone()));
    key(&mut f, Keysym::Left);
    assert_eq!(
        selected(&f),
        Some(first),
        "nothing to the left of the first"
    );
    key(&mut f, Keysym::j);
    assert_eq!(row_of(&f, &selected(&f).unwrap()), 1);
}

#[test]
fn picking_a_faded_card_switches_to_its_workspace_and_focuses_it() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_PICK_CHILD",
        "picking_a_faded_card_switches_to_its_workspace_and_focuses_it",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    open_spread(&mut f);
    let target = card_center(&f, &windows[3]);
    f.state.overview_click(target);
    assert!(f.state.live_overview.is_none());
    assert_eq!(active_workspace(&f), 3);
    assert_eq!(f.state.focused_window_surface(), Some(windows[3].clone()));
    // The zoom was the transition: no wave is queued.
    assert!(f
        .state
        .render
        .motion
        .pending_workspace_transitions
        .is_empty());

    // Enter on a selected faded card does the same, and Space.
    open_spread(&mut f);
    while selected(&f) != Some(windows[2].clone()) {
        key(&mut f, Keysym::Tab);
    }
    assert!(key(&mut f, Keysym::space));
    assert_eq!(active_workspace(&f), 2);
    assert_eq!(f.state.focused_window_surface(), Some(windows[2].clone()));
    open_spread(&mut f);
    while selected(&f) != Some(windows[0].clone()) {
        key(&mut f, Keysym::Tab);
    }
    assert!(key(&mut f, Keysym::Return));
    assert_eq!(active_workspace(&f), 1);
    assert_eq!(f.state.focused_window_surface(), Some(windows[0].clone()));
}

#[test]
fn escape_and_a_click_on_the_background_close_and_stay() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_CLOSE_CHILD",
        "escape_and_a_click_on_the_background_close_and_stay",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    populate(&mut f);
    open_spread(&mut f);
    assert!(key(&mut f, Keysym::Escape));
    assert!(f.state.live_overview.is_none());
    assert_eq!(active_workspace(&f), 1);

    open_spread(&mut f);
    // The grid keeps `spread_padding` free around its cards.
    f.state
        .overview_button(0x110, smithay::utils::Point::from((2.0, 2.0)));
    assert!(f.state.live_overview.is_none());
    assert_eq!(active_workspace(&f), 1);
    // Right click closes too.
    open_spread(&mut f);
    f.state
        .overview_button(0x111, smithay::utils::Point::from((300.0, 300.0)));
    assert!(f.state.live_overview.is_none());
}

#[test]
fn a_middle_click_closes_that_cards_window_and_leaves_the_overview_up() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_MIDDLE_CHILD",
        "a_middle_click_closes_that_cards_window_and_leaves_the_overview_up",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    f.dispatch();
    open_spread(&mut f);
    // The window on workspace 2 is index 1 of `add_window_with_app_id`: its
    // xdg_toplevel is the third object of its group.
    let toplevel = NEXT_ID + 5 + 2;
    let close = |events: &[(u32, u16, Vec<u8>)]| {
        events
            .iter()
            .filter(|(object, opcode, _)| (*object, *opcode) == (toplevel, 1))
            .count()
    };
    // A left click would pick: a middle click closes instead.
    let at = card_center(&f, &windows[2]);
    f.state.overview_button(0x112, at);
    let events = f.dispatch();
    assert_eq!(close(&events), 1, "the client was not asked to close");
    assert!(f.state.live_overview.is_some());
    assert_eq!(active_workspace(&f), 1);
    // The other clients heard nothing.
    for other in [NEXT_ID + 2, NEXT_ID + 10 + 2] {
        assert!(!events
            .iter()
            .any(|(object, opcode, _)| (*object, *opcode) == (other, 1)));
    }
    // A middle click on the background closes the overview, as any button.
    f.state
        .overview_button(0x112, smithay::utils::Point::from((2.0, 2.0)));
    assert!(f.state.live_overview.is_none());
}

#[test]
fn a_middle_click_does_nothing_special_in_the_rows() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_MIDDLE_ROWS_CHILD",
        "a_middle_click_does_nothing_special_in_the_rows",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    f.dispatch();
    action(&mut f, "overview-open");
    let at = card_center(&f, &windows[0]);
    f.state.overview_button(0x112, at);
    // As before the spread existed: the overview closes, no window does.
    assert!(f.state.live_overview.is_none());
    let events = f.dispatch();
    let toplevels = [SURFACE + 2, NEXT_ID + 2, NEXT_ID + 7, NEXT_ID + 12];
    assert!(!events
        .iter()
        .any(|(object, opcode, _)| *opcode == 1 && toplevels.contains(object)));
}

#[test]
fn an_empty_spread_closes_on_any_key_or_click() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_EMPTY_CHILD",
        "an_empty_spread_closes_on_any_key_or_click",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    populate(&mut f);
    f.state.config.overview.spread_scope = SpreadScope::Workspace;
    action(&mut f, "workspace:4");
    open_spread(&mut f);
    assert!(scene(&f).cards.is_empty());
    assert!(selected(&f).is_none());
    assert_eq!(query(&mut f)["open"], true);
    // A key a chord would use is left to the keybinds, anything else closes.
    assert!(key(&mut f, Keysym::x));
    assert!(f.state.live_overview.is_none());

    open_spread(&mut f);
    f.state
        .overview_click(smithay::utils::Point::from((500.0, 400.0)));
    assert!(f.state.live_overview.is_none());
    assert_eq!(active_workspace(&f), 4);
}

#[test]
fn closing_the_other_windows_leaves_one_card_at_its_real_size_or_less() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_ONE_CHILD",
        "closing_the_other_windows_leaves_one_card_at_its_real_size_or_less",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    f.state.config.overview.spread_scope = SpreadScope::Workspace;
    action(&mut f, "workspace:2");
    open_spread(&mut f);
    let scene = scene(&f);
    assert_eq!(scene.cards.len(), 1);
    assert_eq!(scene.cards[0].surface, windows[2]);
    // Its tile is the whole area: the card is that or smaller, never bigger.
    let output = f.state.space.outputs().next().unwrap().clone();
    let tile = f.state.output_tiling_area(&output).unwrap().size;
    let card = scene.cards[0].visible.size;
    assert!(card.w <= tile.w && card.h <= tile.h, "{card:?} in {tile:?}");
    // Picking the only card closes and focuses it.
    assert!(key(&mut f, Keysym::Return));
    assert_eq!(f.state.focused_window_surface(), Some(windows[2].clone()));
}

#[test]
fn the_zoom_runs_from_the_real_rectangles_to_the_grid_and_snaps_without_animation() {
    let config = format!(
        "engine = classic\n{BASE}animations {{\n enabled = true\n}}\noverview {{\n live = true\n}}\n"
    );
    if isolated(
        "TIDEWM_SPREAD_ZOOM_CHILD",
        "the_zoom_runs_from_the_real_rectangles_to_the_grid_and_snaps_without_animation",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    let output = f.state.space.outputs().next().unwrap().clone();
    open_spread(&mut f);
    assert!(f.state.live_overview_needs_frame(), "the zoom is running");
    let at = |progress: f64| f.state.overview_scene(&output, progress, 0.0).unwrap();
    // Closed, a current window is exactly where the desktop has it.
    let closed = at(0.0);
    let area = f.state.output_tiling_area(&output).unwrap();
    let real = f
        .state
        .spatial
        .workspaces
        .layout
        .layout(OUTPUT, 1, area, 0)
        .into_iter()
        .find(|(window, _)| window.toplevel().map(|t| t.wl_surface()) == Some(&windows[0]))
        .map(|(_, rect)| rect)
        .expect("the layout places the window");
    let card = closed
        .cards
        .iter()
        .find(|c| c.surface == windows[0])
        .unwrap();
    assert_eq!(card.visible, real);
    // Open, cards sit in the grid; half way they sit between the two.
    let open = at(1.0);
    let half = at(0.5);
    let width = |scene: &crate::tide_core::overview::model::OverviewScene| {
        scene
            .cards
            .iter()
            .find(|c| c.surface == windows[0])
            .unwrap()
            .visible
            .size
            .w
    };
    assert!(width(&open) < width(&closed));
    assert!(width(&half) < width(&closed) && width(&half) > width(&open));
    // A faded window starts without its fade and arrives with it.
    let faded = |scene: &crate::tide_core::overview::model::OverviewScene| {
        let at = scene
            .cards
            .iter()
            .position(|c| c.surface == windows[3])
            .unwrap();
        scene.placements[at].dim
    };
    assert_eq!(faded(&closed), 0.0);
    assert!((faded(&open) - 0.3).abs() < 1e-6);

    // With animations off the grid is there at once.
    action(&mut f, "overview-close");
    f.state.config.animations.enabled = false;
    f.state.live_overview = None;
    open_spread(&mut f);
    assert!(!f.state.live_overview_needs_frame());
    let overview = f.state.live_overview.as_ref().unwrap();
    assert_eq!(overview.progress(std::time::Instant::now()), 1.0);
    // And closing is immediate too.
    action(&mut f, "overview-close");
    f.state.has_active_animation();
    assert!(f.state.live_overview.is_none());
}

#[test]
fn scroll_columns_are_all_laid_out_and_the_spread_has_no_strip() {
    let config = "engine = scroll\nwelcome_hint = false\nwater_effects = false\ngaps = 0\n\
animations {\n enabled = false\n}\noverview {\n live = true\n}\n"
        .to_string();
    if isolated(
        "TIDEWM_SPREAD_SCROLL_CHILD",
        "scroll_columns_are_all_laid_out_and_the_spread_has_no_strip",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let first = f.state.focused_window_surface().unwrap();
    let a = add_window_with_app_id(&mut f, 0, None);
    let b = add_window_with_app_id(&mut f, 1, None);
    let c = add_window_with_app_id(&mut f, 2, None);
    open_spread(&mut f);
    let scene = scene(&f);
    assert_eq!(scene.cards.len(), 4);
    assert!(scene.rows.is_empty());
    for window in [&first, &a, &b, &c] {
        assert!(scene.cards.iter().any(|card| &card.surface == window));
    }
    let output = f.state.space.outputs().next().unwrap().clone();
    let geometry = f.state.space.output_geometry(&output).unwrap();
    for (i, x) in scene.cards.iter().enumerate() {
        assert!(geometry.contains_rect(x.visible), "{:?}", x.visible);
        for y in &scene.cards[i + 1..] {
            assert!(!overlaps(x.visible, y.visible));
        }
    }
}

#[test]
fn ocean_keeps_the_schematic_overview_for_the_spread() {
    let config = "engine = ocean\nwelcome_hint = false\nwater_effects = false\n\
animations {\n enabled = false\n}\noverview {\n live = true\n}\n"
        .to_string();
    if isolated(
        "TIDEWM_SPREAD_OCEAN_CHILD",
        "ocean_keeps_the_schematic_overview_for_the_spread",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    assert_eq!(action(&mut f, "overview-open:spread")["ok"], true);
    assert!(f.state.live_overview.is_none());
    assert!(f.state.overview.is_some());
    // The same as `toggle-overview` does under Ocean.
    action(&mut f, "toggle-overview");
    assert!(f.state.overview.is_none());
    action(&mut f, "toggle-overview:spread");
    assert!(f.state.overview.is_some());
    action(&mut f, "toggle-overview:spread");
    assert!(f.state.overview.is_none());
    let _ = id;
}

#[test]
fn the_title_lines_are_rasterised_once_per_title_and_width() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_TITLES_CHILD",
        "the_title_lines_are_rasterised_once_per_title_and_width",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    open_spread(&mut f);
    let surface = &windows[0];
    let titles = &mut f.state.live_overview.as_mut().unwrap().titles;
    assert!(titles
        .line(surface, "Terminal", 160, 1.0, [255; 3])
        .is_some());
    assert!(titles
        .line(surface, "Terminal", 160, 1.0, [255; 3])
        .is_some());
    assert_eq!(titles.rasters, 1, "an unchanged title is drawn again");
    titles.line(surface, "Terminal - vim", 160, 1.0, [255; 3]);
    assert_eq!(titles.rasters, 2);
    titles.line(surface, "Terminal - vim", 176, 1.0, [255; 3]);
    assert_eq!(titles.rasters, 3);
    titles.line(surface, "Terminal - vim", 176, 1.5, [255; 3]);
    assert_eq!(titles.rasters, 4);
    titles.retain(|kept| kept != surface);
    titles.line(surface, "Terminal - vim", 176, 1.5, [255; 3]);
    assert_eq!(titles.rasters, 5);
    // A title wider than the line is cut, not refused.
    let long = "x".repeat(5000);
    assert!(titles.line(surface, &long, 160, 1.0, [255; 3]).is_some());
}

#[test]
fn titles_are_drawn_under_each_card_unless_switched_off() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_TITLE_ELEMENTS_CHILD",
        "titles_are_drawn_under_each_card_unless_switched_off",
        &config,
    ) {
        return;
    }
    let Some(mut renderer) = crate::shader_effect::software_renderer() else {
        return;
    };
    let (mut f, _) = Fixture::with_window();
    populate(&mut f);
    open_spread(&mut f);
    let output = f.state.space.outputs().next().unwrap().clone();
    let placements = f.state.render_placements(&output).unwrap();
    let elements = f
        .state
        .overview_title_elements(&mut renderer, &output, &placements);
    assert_eq!(elements.len(), placements.len());
    let rasters = f.state.live_overview.as_ref().unwrap().titles.rasters;
    assert_eq!(rasters, placements.len());
    // A second frame draws the same lines without rasterising any of them.
    f.state
        .overview_title_elements(&mut renderer, &output, &placements);
    assert_eq!(
        f.state.live_overview.as_ref().unwrap().titles.rasters,
        rasters
    );
    // The rows have no titles, and neither has a spread with them off.
    f.state.config.overview.spread_titles = false;
    assert!(f
        .state
        .overview_title_elements(&mut renderer, &output, &placements)
        .is_empty());
    action(&mut f, "overview-close");
    f.state.config.overview.spread_titles = true;
    action(&mut f, "overview-open");
    let placements = f.state.render_placements(&output).unwrap();
    assert!(f
        .state
        .overview_title_elements(&mut renderer, &output, &placements)
        .is_empty());
}

#[test]
fn a_tab_group_shows_only_its_visible_tab() {
    let config = config("");
    if isolated(
        "TIDEWM_SPREAD_GROUP_CHILD",
        "a_tab_group_shows_only_its_visible_tab",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    // Workspace 1 holds two windows; grouping them makes one tile.
    f.state.activate_toplevel(&windows[1]);
    assert_eq!(action(&mut f, "group-left")["ok"], true);
    assert!(
        f.state.group_of(&windows[0]).is_some(),
        "the windows grouped"
    );
    open_spread(&mut f);
    let scene = scene(&f);
    let on_first: Vec<_> = scene.cards.iter().filter(|c| c.workspace == 1).collect();
    assert_eq!(on_first.len(), 1, "a group is one card");
    let visible = {
        let index = f.state.group_of(&windows[0]).unwrap();
        let group = &f.state.groups[index];
        group.members[group.active].surface.clone()
    };
    assert_eq!(on_first[0].surface, visible);
    assert_eq!(scene.cards.len(), 3);
}
