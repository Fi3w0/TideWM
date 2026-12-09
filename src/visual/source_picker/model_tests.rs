use std::time::{Duration, Instant};

use super::super::geometry::{ItemKind, Layout, Rect, TabSpec};
use super::*;

fn measure(text: &str, size: f32) -> i32 {
    (text.chars().count() as f32 * size * 0.6) as i32
}

fn setup(output: (i32, i32), tabs: &[Vec<ItemKind>], toggle: bool) -> (Layout, Model) {
    let specs: Vec<TabSpec<'_>> = tabs
        .iter()
        .map(|items| TabSpec {
            label: "Tab",
            count: items.len(),
            items: items.clone(),
        })
        .collect();
    let mut layout = Layout::new(output, &specs, toggle.then_some("Remember"), &measure);
    layout.fit_buttons(60, 120);
    let model = Model::new(tabs.len(), toggle, false);
    (layout, model)
}

/// A press and a release at the same spot.
fn click(model: &mut Model, layout: &Layout, at: (f64, f64), now: Instant) -> Outcome {
    let pressed = model.press(layout, Some(at), now);
    match model.release(layout, Some(at)) {
        Outcome::Unchanged => pressed,
        released => released,
    }
}

fn monitors() -> Vec<ItemKind> {
    vec![
        ItemKind::Monitor(Rect::new(0, 0, 1920, 1080)),
        ItemKind::Monitor(Rect::new(1920, 0, 1920, 1080)),
        ItemKind::Virtual,
    ]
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
    let share = center(layout.share);
    assert_eq!(
        click(&mut model, &layout, share, now),
        Outcome::Unchanged,
        "a disabled Share does nothing"
    );
    assert_eq!(model.key(&layout, Key::Down), Outcome::Redraw);
    assert_eq!(model.selection(), Some(0));
    assert_eq!(model.key(&layout, Key::Enter), Outcome::Share);
    assert_eq!(click(&mut model, &layout, share, now), Outcome::Share);
}

#[test]
fn buttons_act_on_release_over_themselves() {
    let (layout, mut model) = setup((1920, 1080), &[vec![ItemKind::Card; 2]], false);
    let now = Instant::now();
    assert_eq!(
        model.press(&layout, Some(center(layout.cancel)), now),
        Outcome::Redraw
    );
    assert_eq!(model.pressed, Some(Hit::Cancel));
    // Dragged off before release: nothing happens.
    assert_eq!(
        model.release(&layout, Some(center(layout.share))),
        Outcome::Redraw
    );
    assert_eq!(model.pressed, None);
    assert_eq!(
        model.release(&layout, Some(center(layout.cancel))),
        Outcome::Unchanged
    );
    assert_eq!(
        click(&mut model, &layout, center(layout.close), now),
        Outcome::Cancel
    );
    assert_eq!(
        click(&mut model, &layout, center(layout.cancel), now),
        Outcome::Cancel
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
    let tabs = [monitors(), vec![ItemKind::Card; 3]];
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
fn monitors_and_the_virtual_button_are_reachable_by_keyboard() {
    let (layout, mut model) = setup((1920, 1080), &[monitors()], false);
    model.key(&layout, Key::Down);
    assert_eq!(model.selection(), Some(0));
    model.key(&layout, Key::Right);
    assert_eq!(model.selection(), Some(1));
    model.key(&layout, Key::Right);
    assert_eq!(model.selection(), Some(2), "the virtual button");
    model.key(&layout, Key::Up);
    assert!(
        model.selection().is_some_and(|item| item < 2),
        "back on the desk"
    );
    model.key(&layout, Key::Down);
    assert_eq!(model.selection(), Some(2));
    assert_eq!(model.key(&layout, Key::Enter), Outcome::Share);
}

#[test]
fn space_and_a_click_flip_the_switch_only_when_shown() {
    let (layout, mut model) = setup((1920, 1080), &[vec![ItemKind::Card; 2]], true);
    assert!(!model.remember);
    assert_eq!(model.key(&layout, Key::Space), Outcome::Redraw);
    assert!(model.remember);
    let now = Instant::now();
    click(&mut model, &layout, center(layout.toggle.unwrap()), now);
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
    // A press outside the panel cancels at once.
    assert_eq!(model.press(&layout, None, quick), Outcome::Cancel);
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
    assert!(rect.y >= layout.content.y && rect.bottom() <= layout.content.bottom());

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
