//! Tests for the spread's grid.

use super::*;

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
    Rectangle::new(Point::from((x, y)), Size::from((w, h)))
}

fn params() -> SpreadParams {
    SpreadParams {
        area: rect(48, 48, 1824, 984),
        gap: 24,
        title_room: 22,
        max_upscale: 1.0,
    }
}

fn item(x: i32, y: i32, w: i32, h: i32) -> SpreadItem {
    SpreadItem {
        source: rect(x, y, w, h),
    }
}

/// `count` windows of mixed shapes spread over a 1920x1080 screen.
fn windows(count: usize) -> Vec<SpreadItem> {
    let shapes = [
        (900, 1000),
        (1200, 700),
        (500, 500),
        (1600, 900),
        (400, 800),
    ];
    (0..count)
        .map(|i| {
            let (w, h) = shapes[i % shapes.len()];
            item((i as i32 * 211) % 900, (i as i32 * 97) % 300, w, h)
        })
        .collect()
}

fn overlaps(a: Rectangle<i32, Logical>, b: Rectangle<i32, Logical>) -> bool {
    a.loc.x < b.loc.x + b.size.w
        && b.loc.x < a.loc.x + a.size.w
        && a.loc.y < b.loc.y + b.size.h
        && b.loc.y < a.loc.y + a.size.h
}

#[test]
fn nothing_to_lay_out_gives_nothing() {
    assert!(layout(&[], &params()).is_empty());
    let degenerate = SpreadParams {
        area: rect(0, 0, 0, 100),
        ..params()
    };
    assert!(layout(&windows(3), &degenerate).is_empty());
}

#[test]
fn cards_never_overlap_and_stay_inside_the_area() {
    for count in [1, 2, 3, 7, 12, 20, 33] {
        let p = params();
        let slots = layout(&windows(count), &p);
        assert_eq!(slots.len(), count);
        for (i, a) in slots.iter().enumerate() {
            let inside = a.rect.loc.x >= p.area.loc.x - 1
                && a.rect.loc.y >= p.area.loc.y - 1
                && a.rect.loc.x + a.rect.size.w <= p.area.loc.x + p.area.size.w + 1
                && a.rect.loc.y + a.rect.size.h + p.title_room <= p.area.loc.y + p.area.size.h + 1;
            assert!(
                inside,
                "{count} windows: card {i} {:?} leaves the area",
                a.rect
            );
            for b in &slots[i + 1..] {
                assert!(!overlaps(a.rect, b.rect), "{count} windows: {a:?} {b:?}");
            }
        }
    }
}

#[test]
fn a_card_is_never_bigger_than_its_window_by_default() {
    for count in [1, 2, 7, 20] {
        let items = windows(count);
        for (item, slot) in items.iter().zip(layout(&items, &params())) {
            assert!(
                slot.rect.size.w <= item.source.size.w + 1,
                "{item:?} {slot:?}"
            );
            assert!(
                slot.rect.size.h <= item.source.size.h + 1,
                "{item:?} {slot:?}"
            );
        }
    }
}

#[test]
fn a_small_window_stays_its_real_size_and_upscale_can_grow_it() {
    let items = [item(0, 0, 300, 200)];
    let slot = layout(&items, &params())[0];
    assert_eq!(slot.rect.size, Size::from((300, 200)));
    let grown = layout(
        &items,
        &SpreadParams {
            max_upscale: 2.0,
            ..params()
        },
    )[0];
    assert_eq!(grown.rect.size, Size::from((600, 400)));
}

#[test]
fn aspect_ratios_are_kept() {
    let items = windows(9);
    for (item, slot) in items.iter().zip(layout(&items, &params())) {
        let real = f64::from(item.source.size.w) / f64::from(item.source.size.h);
        let card = f64::from(slot.rect.size.w) / f64::from(slot.rect.size.h);
        assert!((real - card).abs() / real < 0.03, "{real} vs {card}");
    }
}

#[test]
fn every_card_leaves_room_for_its_title() {
    let p = params();
    for count in [1, 4, 13] {
        for slot in layout(&windows(count), &p) {
            assert!(
                slot.rect.loc.y + slot.rect.size.h + p.title_room
                    <= p.area.loc.y + p.area.size.h + 1
            );
        }
    }
    // With no title the same cards may sit lower and be larger.
    let bare = SpreadParams { title_room: 0, ..p };
    let with: i32 = layout(&windows(7), &p).iter().map(|s| s.rect.size.w).sum();
    let without: i32 = layout(&windows(7), &bare)
        .iter()
        .map(|s| s.rect.size.w)
        .sum();
    assert!(without >= with);
}

#[test]
fn the_same_windows_give_the_same_grid_every_time() {
    for count in [2, 7, 20, 150] {
        let items = windows(count);
        assert_eq!(layout(&items, &params()), layout(&items, &params()));
    }
}

#[test]
fn windows_keep_to_their_side_of_the_screen() {
    // One window far left, one far right: left stays left.
    let items = [item(1400, 100, 500, 400), item(20, 100, 500, 400)];
    let slots = layout(&items, &params());
    assert!(slots[0].rect.loc.x > slots[1].rect.loc.x);
    // And the assignment is no worse than the crossed one.
    let swapped = [items[1], items[0]];
    let again = layout(&swapped, &params());
    assert_eq!(again[0].rect, slots[1].rect);
    assert_eq!(again[1].rect, slots[0].rect);
}

#[test]
fn the_assignment_minimises_the_total_distance() {
    // Three windows in a column on the left of the screen, a grid of
    // three: whichever order they come in, the layout is the same set of
    // cells, and the windows sit in the cells nearest their own height.
    let tall = [
        item(0, 0, 300, 200),
        item(0, 400, 300, 200),
        item(0, 800, 300, 200),
    ];
    let p = SpreadParams {
        area: rect(0, 0, 1920, 1080),
        ..params()
    };
    let slots = layout(&tall, &p);
    let rows = [slots[0].row, slots[1].row, slots[2].row];
    let ys = [
        slots[0].rect.loc.y,
        slots[1].rect.loc.y,
        slots[2].rect.loc.y,
    ];
    // The top window gets the top-most card, the bottom one the bottom.
    assert!(ys[0] <= ys[1] && ys[1] <= ys[2], "{ys:?} {rows:?}");
}

#[test]
fn hungarian_beats_greedy_on_a_trap() {
    // Greedy takes the 1 first and pays 9 for the other row.
    let cost = vec![vec![1.0, 2.0], vec![2.0, 9.0]];
    assert_eq!(hungarian(&cost), vec![1, 0]);
    let trivial = vec![vec![0.0]];
    assert_eq!(hungarian(&trivial), vec![0]);
}

#[test]
fn an_unfinished_last_row_is_centred() {
    let items = windows(7);
    let p = params();
    let slots = layout(&items, &p);
    let last_row = slots.iter().map(|s| s.row).max().unwrap();
    let last: Vec<_> = slots.iter().filter(|s| s.row == last_row).collect();
    let left = last.iter().map(|s| s.rect.loc.x).min().unwrap();
    let right = last
        .iter()
        .map(|s| s.rect.loc.x + s.rect.size.w)
        .max()
        .unwrap();
    let margin_left = left - p.area.loc.x;
    let margin_right = p.area.loc.x + p.area.size.w - right;
    assert!(
        (margin_left - margin_right).abs() <= p.gap + 40,
        "{margin_left} {margin_right}"
    );
}

#[test]
fn many_windows_fall_back_to_reading_order() {
    let items = windows(ASSIGNMENT_LIMIT + 30);
    let slots = layout(&items, &params());
    assert_eq!(slots.len(), items.len());
    for (i, a) in slots.iter().enumerate() {
        for b in &slots[i + 1..] {
            assert!(!overlaps(a.rect, b.rect));
        }
    }
}

#[test]
fn a_window_with_no_size_still_gets_a_card() {
    let slots = layout(&[item(0, 0, 0, 0)], &params());
    assert_eq!(slots[0].rect.size, Size::from((640, 360)));
}

#[test]
fn rows_count_up_from_the_top() {
    let slots = layout(&windows(10), &params());
    let rows: std::collections::BTreeSet<_> = slots.iter().map(|s| s.row).collect();
    assert_eq!(
        rows.iter().copied().collect::<Vec<_>>(),
        (0..rows.len()).collect::<Vec<_>>()
    );
    for a in &slots {
        for b in &slots {
            if a.row < b.row {
                assert!(a.rect.loc.y <= b.rect.loc.y + b.rect.size.h);
            }
        }
    }
}
