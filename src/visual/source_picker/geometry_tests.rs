use super::*;

fn measure(text: &str, size: f32) -> i32 {
    (text.chars().count() as f32 * size * 0.6) as i32
}

fn tab(label: &str, items: Vec<ItemKind>) -> TabSpec<'_> {
    let count = items
        .iter()
        .filter(|kind| **kind != ItemKind::Virtual)
        .count();
    TabSpec {
        label,
        count,
        items,
    }
}

fn lay(output: (i32, i32), tabs: &[Vec<ItemKind>], toggle: bool) -> Layout {
    let specs: Vec<TabSpec<'_>> = tabs
        .iter()
        .enumerate()
        .map(|(index, items)| tab(["Screens", "Windows"][index.min(1)], items.clone()))
        .collect();
    let toggle = toggle.then_some("Remember for OBS Studio");
    Layout::new(output, &specs, toggle, &measure)
}

fn cards(count: usize) -> Vec<ItemKind> {
    vec![ItemKind::Card; count]
}

fn two_monitors() -> Vec<ItemKind> {
    vec![
        ItemKind::Monitor(Rect::new(0, 0, 2560, 1440)),
        ItemKind::Monitor(Rect::new(2560, 200, 1920, 1080)),
        ItemKind::Virtual,
    ]
}

fn center(rect: Rect) -> (f64, f64) {
    (
        rect.x as f64 + rect.w as f64 / 2.0,
        rect.y as f64 + rect.h as f64 / 2.0,
    )
}

/// Distinct left edges of a tab's items: one per column.
fn columns(layout: &Layout, tab: usize) -> usize {
    let mut xs: Vec<i32> = layout.grids[tab].items.iter().map(|rect| rect.x).collect();
    xs.sort_unstable();
    xs.dedup();
    xs.len()
}

#[test]
fn a_wide_output_gets_the_full_panel_and_three_columns() {
    let layout = lay((1920, 1080), &[cards(5)], false);
    assert_eq!(layout.panel.w, PANEL_W);
    assert_eq!(layout.panel.x, (1920 - PANEL_W) / 2);
    assert_eq!(layout.panel.y, (1080 - layout.panel.h) / 2);
    assert_eq!(columns(&layout, 0), 3);
    let items = &layout.grids[0].items;
    assert_eq!(items[3].y, items[0].y + CARD_H + GRID_GAP);
    assert_eq!(card_thumb(items[0]).h, THUMB_H);
    // The icon overlaps the thumbnail's bottom-left corner.
    let (thumb, icon) = (card_thumb(items[0]), card_icon(items[0]));
    assert!(icon.y < thumb.bottom() && icon.bottom() > thumb.bottom());
    assert!(card_text(items[0]).0.x > icon.right());
}

#[test]
fn narrow_outputs_shrink_the_panel_and_drop_columns() {
    let two = lay((520, 900), &[cards(4)], false);
    assert_eq!(two.panel.w, 520 - MARGIN * 2);
    assert_eq!(columns(&two, 0), 2);

    let one = lay((300, 900), &[cards(4)], false);
    assert_eq!(one.panel.w, 300);
    assert_eq!(columns(&one, 0), 1);
}

#[test]
fn monitors_sit_on_the_desk_with_labels_and_the_virtual_button_below() {
    let layout = lay((1920, 1080), &[two_monitors()], false);
    let grid = &layout.grids[0];
    let desk = grid.desk.expect("a desk");
    let (left, right) = (grid.items[0], grid.items[1]);
    for (item, label) in [(left, grid.labels[0]), (right, grid.labels[1])] {
        assert!(item.x >= desk.x && item.right() <= desk.right());
        let label = label.expect("a label");
        assert!(label.y >= item.bottom() && label.bottom() <= desk.bottom());
    }
    // Real proportions and arrangement: the left monitor is bigger and
    // the right one starts lower.
    assert!(left.w > right.w && left.right() < right.x && right.y > left.y);
    let virtual_button = grid.items[2];
    assert_eq!(virtual_button.y, desk.bottom() + GAP);
    assert_eq!(virtual_button.h, VIRTUAL_H);
    assert!(grid.labels[2].is_none());
}

#[test]
fn both_tabs_share_one_panel_height() {
    let tabs = [two_monitors(), cards(7)];
    let layout = lay((1920, 1200), &tabs, true);
    assert_eq!(layout.tabs.len(), 2);
    assert!(layout.tab_line.is_some());
    assert_eq!(layout.content.h, layout.grids[1].content_h);
    assert_eq!(layout.max_scroll(0), 0);
    let single = lay((1920, 1200), &[cards(7)], true);
    assert!(single.tabs.is_empty() && single.tab_line.is_none());
    assert!(single.panel.h < layout.panel.h, "no tab row");
}

#[test]
fn a_short_output_scrolls_the_content() {
    let layout = lay((1280, 600), &[cards(12)], false);
    assert!(layout.panel.h <= 600 - MARGIN * 2);
    assert!(layout.content.h < layout.grids[0].content_h);
    assert_eq!(
        layout.max_scroll(0),
        layout.grids[0].content_h - layout.content.h
    );
    // The action bar stays inside the panel.
    assert!(layout.share.bottom() <= layout.panel.h);
}

#[test]
fn tiny_outputs_do_not_panic_or_overflow() {
    for output in [(1, 1), (20, 20), (120, 90), (0, 0), (-5, 40)] {
        let layout = lay(output, &[two_monitors(), cards(2)], true);
        assert!(layout.panel.w >= 1 && layout.panel.h >= 1);
        assert!(layout.panel.w <= output.0.max(1));
        assert!(layout.panel.h <= output.1.max(1));
        assert!(layout.content.h >= 0);
        let _ = layout.hit((0.0, 0.0), 0, 0);
        let _ = layout.hit((5.0, 5.0), 1, layout.max_scroll(1));
    }
}

#[test]
fn hit_testing_finds_every_control() {
    let mut layout = lay((1920, 1080), &[two_monitors(), cards(4)], true);
    layout.fit_buttons(measure(CANCEL, BUTTON_TEXT), 120);
    assert_eq!(layout.hit(center(layout.close), 0, 0), Some(Hit::Close));
    assert_eq!(layout.hit(center(layout.share), 0, 0), Some(Hit::Share));
    assert_eq!(layout.hit(center(layout.cancel), 0, 0), Some(Hit::Cancel));
    assert_eq!(
        layout.hit(center(layout.toggle.unwrap()), 0, 0),
        Some(Hit::Toggle)
    );
    assert_eq!(layout.hit(center(layout.tabs[1]), 0, 0), Some(Hit::Tab(1)));
    let card = layout.item_rect(1, 3, 0).unwrap();
    assert_eq!(layout.hit(center(card), 1, 0), Some(Hit::Item(3)));
    // A monitor's label selects it too.
    let label = layout.label_rect(0, 1, 0).unwrap();
    assert_eq!(layout.hit(center(label), 0, 0), Some(Hit::Item(1)));
    let virtual_button = layout.item_rect(0, 2, 0).unwrap();
    assert_eq!(layout.hit(center(virtual_button), 0, 0), Some(Hit::Item(2)));
    // The header text hits nothing, and the toggle stops short of Cancel.
    assert_eq!(layout.hit(center(layout.title), 0, 0), None);
    let toggle = layout.toggle_hit.unwrap();
    assert!(toggle.right() <= layout.cancel.x);
    // Share sits right, Cancel just left of it.
    assert_eq!(layout.share.right(), layout.panel.w - PAD);
    assert!(layout.cancel.right() < layout.share.x);
}

#[test]
fn a_long_share_label_is_capped() {
    let mut layout = lay((1920, 1080), &[cards(2)], false);
    layout.fit_buttons(60, 10_000);
    assert!(layout.share.w <= SHARE_TEXT_MAX + 44);
    assert!(layout.cancel.x > PAD);
}

#[test]
fn a_scrolled_away_card_is_not_hit() {
    let layout = lay((1280, 560), &[cards(9)], false);
    let scroll = layout.max_scroll(0);
    assert!(scroll > 0);
    let first = layout.item_rect(0, 0, scroll).unwrap();
    let point = (first.x as f64 + 4.0, first.y as f64 + 4.0);
    assert!(first.y < layout.content.y, "scrolled above the viewport");
    assert_ne!(layout.hit(point, 0, scroll), Some(Hit::Item(0)));
    let last = layout.item_rect(0, 8, scroll).unwrap();
    assert!(last.bottom() <= layout.content.bottom());
    let point = (last.x as f64 + 4.0, last.bottom() as f64 - 4.0);
    assert_eq!(layout.hit(point, 0, scroll), Some(Hit::Item(8)));
}
