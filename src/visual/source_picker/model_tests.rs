use std::time::{Duration, Instant};

use super::super::geometry::{ItemKind, Layout, Rect};
use super::*;

fn measure(text: &str, size: f32) -> i32 {
    (text.chars().count() as f32 * size * 0.6) as i32
}

fn setup(output: (i32, i32), tabs: &[Vec<ItemKind>], checkbox: bool) -> (Layout, Model) {
    let layout = Layout::new(output, tabs, checkbox, &measure);
    let model = Model::new(tabs.len(), checkbox, false);
    (layout, model)
}

fn center(rect: Rect) -> (f64, f64) {
    (
        rect.x as f64 + rect.w as f64 / 2.0,
        rect.y as f64 + rect.h as f64 / 2.0,
    )
}

#[test]
fn share_waits_for_a_selection() {
    let (layout, mut model) = setup((1920, 1080), &[vec![ItemKind::Card; 4]], false);
    assert_eq!(model.key(&layout, Key::Enter), Outcome::Unchanged);
    let now = Instant::now();
    assert_eq!(
        model.press(&layout, Some(center(layout.share)), now),
        Outcome::Unchanged,
        "a disabled Share does nothing"
    );
    assert_eq!(model.key(&layout, Key::Down), Outcome::Redraw);
    assert_eq!(model.selection(), Some(0));
    assert_eq!(model.key(&layout, Key::Enter), Outcome::Share);
    assert_eq!(
        model.press(&layout, Some(center(layout.share)), now),
        Outcome::Share
    );
}

#[test]
fn arrows_walk_the_grid_by_row_and_column() {
    let (layout, mut model) = setup((1920, 1080), &[vec![ItemKind::Card; 5]], false);
    model.key(&layout, Key::Down);
    assert_eq!(model.key(&layout, Key::Right), Outcome::Redraw);
    assert_eq!(model.selection(), Some(1));
    // Down lands in the same column of the next row.
    model.key(&layout, Key::Down);
    assert_eq!(model.selection(), Some(4));
    assert_eq!(model.key(&layout, Key::Down), Outcome::Unchanged);
    model.key(&layout, Key::Up);
    assert_eq!(model.selection(), Some(1));
    model.key(&layout, Key::Left);
    model.key(&layout, Key::Left);
    assert_eq!(model.selection(), Some(0), "stops at the first item");
}

#[test]
fn tab_and_bare_arrows_switch_segments() {
    let tabs = [
        vec![ItemKind::Card, ItemKind::Option],
        vec![ItemKind::Card; 3],
    ];
    let (layout, mut model) = setup((1920, 1080), &tabs, false);
    assert_eq!(model.key(&layout, Key::Right), Outcome::Redraw);
    assert_eq!(model.active, 1);
    assert_eq!(model.key(&layout, Key::Left), Outcome::Redraw);
    assert_eq!(model.active, 0);
    assert_eq!(model.key(&layout, Key::Tab), Outcome::Redraw);
    assert_eq!(model.active, 1);
    // Once something is selected the arrows stay in the grid; Tab still
    // switches, and each tab keeps its own selection.
    model.key(&layout, Key::Down);
    model.key(&layout, Key::Right);
    assert_eq!((model.active, model.selection()), (1, Some(1)));
    model.key(&layout, Key::Tab);
    assert_eq!((model.active, model.selection()), (0, None));
    model.key(&layout, Key::Tab);
    assert_eq!(model.selection(), Some(1));
    // A single tab never switches.
    let (layout, mut model) = setup((1920, 1080), &[vec![ItemKind::Card; 2]], false);
    assert_eq!(model.key(&layout, Key::Tab), Outcome::Unchanged);
    assert_eq!(model.key(&layout, Key::Right), Outcome::Unchanged);
}

#[test]
fn the_option_column_is_reachable_by_keyboard() {
    let tabs = [vec![ItemKind::Card, ItemKind::Card, ItemKind::Option]];
    let (layout, mut model) = setup((1920, 1080), &tabs, false);
    model.key(&layout, Key::Down);
    model.key(&layout, Key::Right);
    model.key(&layout, Key::Right);
    assert_eq!(model.selection(), Some(2));
    assert_eq!(model.key(&layout, Key::Enter), Outcome::Share);
}

#[test]
fn space_toggles_the_checkbox_only_when_shown() {
    let (layout, mut model) = setup((1920, 1080), &[vec![ItemKind::Card; 2]], true);
    assert!(!model.remember);
    assert_eq!(model.key(&layout, Key::Space), Outcome::Redraw);
    assert!(model.remember);
    let now = Instant::now();
    model.press(&layout, Some(center(layout.checkbox_hit.unwrap())), now);
    assert!(!model.remember);

    let (layout, mut model) = setup((1920, 1080), &[vec![ItemKind::Card; 2]], false);
    assert_eq!(model.key(&layout, Key::Space), Outcome::Unchanged);
    assert!(!model.remember);
}

#[test]
fn a_click_selects_and_a_double_click_shares() {
    let (layout, mut model) = setup((1920, 1080), &[vec![ItemKind::Card; 3]], false);
    let card = center(layout.item_rect(0, 2, 0).unwrap());
    let start = Instant::now();
    assert_eq!(model.press(&layout, Some(card), start), Outcome::Redraw);
    assert_eq!(model.selection(), Some(2));
    let late = start + Duration::from_secs(2);
    assert_eq!(model.press(&layout, Some(card), late), Outcome::Redraw);
    let quick = late + Duration::from_millis(150);
    assert_eq!(model.press(&layout, Some(card), quick), Outcome::Share);
    // Outside the panel and Cancel both cancel.
    assert_eq!(model.press(&layout, None, quick), Outcome::Cancel);
    assert_eq!(
        model.press(&layout, Some(center(layout.cancel)), quick),
        Outcome::Cancel
    );
    assert_eq!(model.key(&layout, Key::Escape), Outcome::Cancel);
}

#[test]
fn hover_reports_changes_only() {
    let (layout, mut model) = setup((1920, 1080), &[vec![ItemKind::Card; 3]], false);
    let card = center(layout.item_rect(0, 1, 0).unwrap());
    assert_eq!(model.hover(&layout, Some(card)), Outcome::Redraw);
    assert_eq!(model.hovered, Some(Hit::Item(1)));
    assert_eq!(model.hover(&layout, Some(card)), Outcome::Unchanged);
    assert_eq!(model.hover(&layout, None), Outcome::Redraw);
}

#[test]
fn keyboard_and_wheel_keep_the_grid_in_view() {
    let (layout, mut model) = setup((1280, 560), &[vec![ItemKind::Card; 9]], false);
    let max = layout.max_scroll(0);
    assert!(max > 0);
    model.key(&layout, Key::Down);
    for _ in 0..8 {
        model.key(&layout, Key::Right);
    }
    assert_eq!(model.selection(), Some(8));
    assert_eq!(model.scroll(), max, "the last card is scrolled into view");
    let rect = layout.item_rect(0, 8, model.scroll()).unwrap();
    assert!(rect.y >= layout.grid.y && rect.bottom() <= layout.grid.bottom());

    model.key(&layout, Key::Left);
    model.key(&layout, Key::Up);
    model.key(&layout, Key::Up);
    assert_eq!(model.scroll(), 0, "back at the top row");

    assert_eq!(
        model.wheel(&layout, -15.0),
        Outcome::Unchanged,
        "clamped at 0"
    );
    assert_eq!(model.wheel(&layout, 15.0), Outcome::Redraw);
    assert_eq!(model.scroll(), 60);
    model.wheel(&layout, 10_000.0);
    assert_eq!(model.scroll(), max);
}
