use super::*;

fn measure(text: &str, size: f32) -> i32 {
    (text.chars().count() as f32 * size * 0.6) as i32
}

fn lay(output: (i32, i32), tabs: &[Vec<ItemKind>], checkbox: bool) -> Layout {
    Layout::new(output, tabs, checkbox, &measure)
}

fn cards(count: usize) -> Vec<ItemKind> {
    vec![ItemKind::Card; count]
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
    // Cards keep a 16:9 thumbnail.
    let thumb = card_thumb(layout.grids[0].items[0]);
    assert_eq!(thumb.h, thumb.w * 9 / 16);
    // Rows are a card plus the gap apart.
    let items = &layout.grids[0].items;
    assert_eq!(items[3].y, items[0].h + GRID_GAP);
}

#[test]
fn narrow_outputs_shrink_the_panel_and_drop_columns() {
    let two = lay((520, 900), &[cards(4)], false);
    assert_eq!(two.panel.w, 520 - 48);
    assert_eq!(columns(&two, 0), 2);

    let one = lay((300, 900), &[cards(4)], false);
    assert_eq!(one.panel.w, 300);
    assert_eq!(columns(&one, 0), 1);
}

#[test]
fn options_stack_in_the_cell_after_the_monitors() {
    let tabs = [vec![ItemKind::Card, ItemKind::Card, ItemKind::Option]];
    let layout = lay((1920, 1080), &tabs, false);
    let items = &layout.grids[0].items;
    assert_eq!(items[2].y, 0, "same row as the monitors");
    assert_eq!(items[2].x, items[1].x + items[1].w + GRID_GAP);
    assert_eq!(items[2].h, OPTION_H);

    // A full row of monitors pushes the options to the next row.
    let tabs = [vec![
        ItemKind::Card,
        ItemKind::Card,
        ItemKind::Card,
        ItemKind::Option,
        ItemKind::Option,
    ]];
    let layout = lay((1920, 1080), &tabs, false);
    let items = &layout.grids[0].items;
    assert_eq!(items[3].x, items[0].x);
    assert_eq!(items[3].y, items[0].h + GRID_GAP);
    assert_eq!(items[4].y, items[3].y + OPTION_H + GRID_GAP);
    assert_eq!(layout.grids[0].content_h, items[4].bottom());
}

#[test]
fn both_tabs_share_one_panel_height() {
    let tabs = [cards(1), cards(7)];
    let layout = lay((1920, 1200), &tabs, true);
    assert_eq!(layout.tabs.len(), 2);
    assert_eq!(layout.grid.h, layout.grids[1].content_h);
    assert_eq!(layout.max_scroll(0), 0);
    let single = lay((1920, 1200), &[cards(7)], true);
    assert!(single.tabs.is_empty() && single.tab_bar.is_none());
    assert!(single.panel.h < layout.panel.h, "no segment row");
}

#[test]
fn a_short_output_scrolls_the_grid() {
    let layout = lay((1280, 600), &[cards(12)], false);
    assert!(layout.panel.h <= 600 - 48);
    assert!(layout.grid.h < layout.grids[0].content_h);
    assert_eq!(
        layout.max_scroll(0),
        layout.grids[0].content_h - layout.grid.h
    );
    // The footer stays inside the panel.
    assert!(layout.share.bottom() <= layout.panel.h);
}

#[test]
fn tiny_outputs_do_not_panic_or_overflow() {
    for output in [(1, 1), (20, 20), (120, 90), (0, 0), (-5, 40)] {
        let layout = lay(output, &[cards(3), cards(2)], true);
        assert!(layout.panel.w >= 1 && layout.panel.h >= 1);
        assert!(layout.panel.w <= output.0.max(1));
        assert!(layout.panel.h <= output.1.max(1));
        assert!(layout.grid.h >= 0);
        let _ = layout.hit((0.0, 0.0), 0, 0);
        let _ = layout.hit((5.0, 5.0), 1, layout.max_scroll(1));
    }
}

#[test]
fn hit_testing_finds_every_control() {
    let layout = lay((1920, 1080), &[cards(2), cards(4)], true);
    let center = |rect: Rect| {
        (
            rect.x as f64 + rect.w as f64 / 2.0,
            rect.y as f64 + rect.h as f64 / 2.0,
        )
    };
    assert_eq!(layout.hit(center(layout.share), 0, 0), Some(Hit::Share));
    assert_eq!(layout.hit(center(layout.cancel), 0, 0), Some(Hit::Cancel));
    assert_eq!(
        layout.hit(center(layout.checkbox.unwrap()), 0, 0),
        Some(Hit::Checkbox)
    );
    assert_eq!(layout.hit(center(layout.tabs[1]), 0, 0), Some(Hit::Tab(1)));
    let card = layout.item_rect(1, 3, 0).unwrap();
    assert_eq!(layout.hit(center(card), 1, 0), Some(Hit::Item(3)));
    // Tab 0 has two items, so the same spot is empty there.
    assert_eq!(layout.hit(center(card), 0, 0), None);
    // The header and the gaps hit nothing.
    assert_eq!(layout.hit(center(layout.title), 0, 0), None);
    assert!(layout.checkbox_hit.unwrap().x + layout.checkbox_hit.unwrap().w <= layout.cancel.x);
}

#[test]
fn a_scrolled_away_card_is_not_hit() {
    let layout = lay((1280, 560), &[cards(9)], false);
    let scroll = layout.max_scroll(0);
    assert!(scroll > 0);
    let first = layout.item_rect(0, 0, scroll).unwrap();
    let point = (first.x as f64 + 4.0, first.y as f64 + 4.0);
    assert!(first.y < layout.grid.y, "scrolled above the viewport");
    assert_ne!(layout.hit(point, 0, scroll), Some(Hit::Item(0)));
    let last = layout.item_rect(0, 8, scroll).unwrap();
    assert!(last.bottom() <= layout.grid.bottom());
    let point = (last.x as f64 + 4.0, last.bottom() as f64 - 4.0);
    assert_eq!(layout.hit(point, 0, scroll), Some(Hit::Item(8)));
}
