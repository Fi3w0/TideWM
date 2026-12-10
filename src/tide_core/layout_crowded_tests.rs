use super::*;
use crate::ocean::test_protocol::ProtocolFixture;

const OUTPUT: (i32, i32) = (1920, 1080);

fn area(w: i32, h: i32) -> Rectangle<i32, Logical> {
    Rectangle::new((0, 0).into(), (w, h).into())
}

fn context(gap: i32) -> TilingContext {
    TilingContext {
        area: area(OUTPUT.0, OUTPUT.1),
        gap,
    }
}

fn surface(window: &Window) -> WlSurface {
    window.toplevel().unwrap().wl_surface().clone()
}

/// `count` windows opened in a row, each focused when it opens (so each one
/// targets its predecessor), the way a user opens terminals.
fn opened_in_a_row(count: usize, gap: i32, fitted: bool) -> BspLayout {
    let mut protocol = ProtocolFixture::new();
    let mut tree = BspLayout::default();
    let mut focus: Option<WlSurface> = None;
    for _ in 0..count {
        let window = protocol.window_with_min((0, 0));
        if fitted {
            tree.insert_fitted(
                window.clone(),
                focus.as_ref(),
                context(gap),
                SplitBias::Auto,
            );
        } else {
            tree.insert(window.clone(), focus.as_ref());
        }
        focus = Some(surface(&window));
    }
    tree
}

fn rects(tree: &BspLayout, gap: i32) -> Vec<Rectangle<i32, Logical>> {
    tree.layout(area(OUTPUT.0, OUTPUT.1), gap, SplitBias::Auto)
        .into_iter()
        .map(|(_, rect)| rect)
        .collect()
}

fn overlapping_pairs(rects: &[Rectangle<i32, Logical>]) -> usize {
    let mut pairs = 0;
    for (index, left) in rects.iter().enumerate() {
        pairs += rects[index + 1..]
            .iter()
            .filter(|right| left.overlaps(**right))
            .count();
    }
    pairs
}

#[test]
fn a_dozen_windows_in_a_row_stay_above_the_floor() {
    for gap in [0, 8, 20] {
        let floor = MIN_TILE_SPAN;
        for count in [13, 30] {
            let tree = opened_in_a_row(count, gap, true);
            let rects = rects(&tree, gap);
            assert_eq!(rects.len(), count);
            assert_eq!(overlapping_pairs(&rects), 0, "gap {gap}, {count} windows");
            let thin = rects
                .iter()
                .filter(|rect| rect.size.w.min(rect.size.h) < floor)
                .count();
            assert_eq!(thin, 0, "gap {gap}, {count} windows: {rects:?}");
        }
    }
    // Without the rule, the same row ends in slivers: what this fixes.
    let rects = rects(&opened_in_a_row(13, 8, false), 8);
    assert!(rects.iter().any(|rect| rect.size.w.min(rect.size.h) < 16));
}

#[test]
fn a_hundred_windows_never_overlap_and_every_tile_has_area() {
    for gap in [0, 8, 30] {
        let tree = opened_in_a_row(100, gap, true);
        let rects = rects(&tree, gap);
        assert_eq!(rects.len(), 100);
        assert!(
            rects
                .iter()
                .all(|rect| rect.size.w >= 1 && rect.size.h >= 1),
            "gap {gap}"
        );
        assert_eq!(overlapping_pairs(&rects), 0, "gap {gap}");
    }
}

#[test]
fn a_chain_of_splits_is_repacked_before_it_overlaps() {
    // Opening windows without the rule (or a Scroll strip switched to
    // Classic) builds one long chain of splits, which runs out of pixels.
    for (w, h) in [(1920, 1080), (800, 600)] {
        let mut chain = opened_in_a_row(100, 8, false);
        let fit = TilingContext {
            area: area(w, h),
            gap: 8,
        };
        let laid_out = |tree: &BspLayout| -> Vec<_> {
            tree.layout(fit.area, 8, SplitBias::Auto)
                .into_iter()
                .map(|(_, rect)| rect)
                .collect()
        };
        assert!(overlapping_pairs(&laid_out(&chain)) > 0, "{w}x{h}");
        assert!(chain.repack_if_empty_tiles(fit, SplitBias::Auto));
        let rects = laid_out(&chain);
        assert_eq!(rects.len(), 100);
        assert_eq!(overlapping_pairs(&rects), 0, "{w}x{h}");
        assert!(rects.iter().all(|r| r.size.w >= 1 && r.size.h >= 1));
        // A tree that fits is left alone.
        assert!(!chain.repack_if_empty_tiles(fit, SplitBias::Auto));
    }
    // Few windows are never rebuilt, whatever the area.
    let mut few = opened_in_a_row(5, 8, false);
    let tiny = TilingContext {
        area: area(4, 4),
        gap: 8,
    };
    assert!(!few.repack_if_empty_tiles(tiny, SplitBias::Auto));
}

#[test]
fn the_largest_tile_is_split_and_the_choice_is_deterministic() {
    let mut first_run = None;
    for _ in 0..3 {
        let mut protocol = ProtocolFixture::new();
        let mut tree = BspLayout::default();
        let mut windows = Vec::new();
        let mut focus: Option<WlSurface> = None;
        for _ in 0..40 {
            let window = protocol.window_with_min((0, 0));
            tree.insert_fitted(window.clone(), focus.as_ref(), context(8), SplitBias::Auto);
            focus = Some(surface(&window));
            windows.push(window);
        }
        // The newest tile is too small to split; the next window must land
        // in a tile that is at least as big as every other splittable one.
        let before = rects(&tree, 8);
        let biggest = before
            .iter()
            .map(|r| i64::from(r.size.w) * i64::from(r.size.h))
            .max()
            .unwrap();
        let newest = windows.last().unwrap();
        tree.insert_fitted(
            protocol.window_with_min((0, 0)),
            Some(&surface(newest)),
            context(8),
            SplitBias::Auto,
        );
        let after = rects(&tree, 8);
        assert_eq!(after.len(), 41);
        assert_eq!(overlapping_pairs(&after), 0);
        let smallest_new = after
            .iter()
            .map(|r| i64::from(r.size.w) * i64::from(r.size.h))
            .min()
            .unwrap();
        // Splitting the biggest tile halves it; nothing falls below that
        // half unless it already was smaller.
        let before_smallest = before
            .iter()
            .map(|r| i64::from(r.size.w) * i64::from(r.size.h))
            .min()
            .unwrap();
        assert!(
            smallest_new >= before_smallest.min(biggest / 3),
            "{after:?}"
        );
        let shape: Vec<_> = after
            .iter()
            .map(|r| (r.loc.x, r.loc.y, r.size.w, r.size.h))
            .collect();
        match &first_run {
            None => first_run = Some(shape),
            Some(first) => assert_eq!(&shape, first, "same inputs, same layout"),
        }
    }
}

#[test]
fn a_tile_big_enough_keeps_the_focused_insertion() {
    for count in 1..=6 {
        let mut protocol = ProtocolFixture::new();
        let (mut plain, mut fitted) = (BspLayout::default(), BspLayout::default());
        let mut focus: Option<WlSurface> = None;
        for _ in 0..count {
            let window = protocol.window_with_min((0, 0));
            plain.insert(window.clone(), focus.as_ref());
            fitted.insert_fitted(window.clone(), focus.as_ref(), context(8), SplitBias::Auto);
            focus = Some(surface(&window));
        }
        assert_eq!(rects(&plain, 8), rects(&fitted, 8), "{count} windows");
    }
}

#[test]
fn a_full_workspace_still_takes_a_window() {
    // A one-pixel-wide output cannot hold a floor, let alone 20 tiles; the
    // window still goes in (on the largest tile) rather than being lost.
    let mut protocol = ProtocolFixture::new();
    let mut tree = BspLayout::default();
    let fit = TilingContext {
        area: area(30, 20),
        gap: 4,
    };
    let mut focus: Option<WlSurface> = None;
    for _ in 0..20 {
        let window = protocol.window_with_min((0, 0));
        tree.insert_fitted(window.clone(), focus.as_ref(), fit, SplitBias::Auto);
        focus = Some(surface(&window));
    }
    assert_eq!(tree.len(), 20);
    let laid_out: Vec<_> = tree
        .layout(fit.area, 4, SplitBias::Auto)
        .into_iter()
        .map(|(_, rect)| rect)
        .collect();
    assert_eq!(overlapping_pairs(&laid_out), 0, "{laid_out:?}");
}
