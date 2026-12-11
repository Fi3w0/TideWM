use super::*;
use crate::ocean::test_protocol::ProtocolFixture;

fn area(w: i32, h: i32) -> Rectangle<i32, Logical> {
    Rectangle::new((0, 0).into(), (w, h).into())
}

/// Client minimum for window `index` under minimum pattern `pattern`.
fn minimum(pattern: usize, index: usize) -> (i32, i32) {
    let i = index as i32;
    match pattern {
        0 => (0, 0),
        1 => (300, 200),
        2 => (100 + (37 * i) % 400, 50 + (53 * i) % 300),
        _ => (if index.is_multiple_of(3) { 640 } else { 0 }, 120),
    }
}

/// The split each new window lands in under insertion pattern `pattern`.
fn insert_target(pattern: usize, windows: &[Window], index: usize) -> Option<WlSurface> {
    let pick = match pattern {
        0 => return None,
        1 => 0,
        _ => index / 2,
    };
    windows
        .get(pick)
        .and_then(|window| window.toplevel())
        .map(|toplevel| toplevel.wl_surface().clone())
}

/// A tree of `count` windows built the way Classic builds one.
fn build(
    protocol: &mut ProtocolFixture,
    count: usize,
    min_pattern: usize,
    insert_pattern: usize,
) -> BspLayout {
    let mut tree = BspLayout::default();
    let mut windows = Vec::new();
    for index in 0..count {
        let window = protocol.window_with_min(minimum(min_pattern, index));
        let target = insert_target(insert_pattern, &windows, index);
        tree.insert(window.clone(), target.as_ref());
        windows.push(window);
    }
    if count > 2 {
        tree.set_ratio(&[], 0.3);
        tree.set_ratio(&[Side::Second], 0.7);
    }
    tree
}

fn laid_out(
    tree: &BspLayout,
    area: Rectangle<i32, Logical>,
    bias: SplitBias,
    minimums: &Minimums,
) -> Vec<(Window, Rectangle<i32, Logical>)> {
    let mut out = Vec::new();
    collect(tree.root.as_ref().unwrap(), area, bias, minimums, &mut out);
    out
}

#[test]
fn memoized_minimums_lay_out_exactly_like_the_uncached_walk() {
    let mut protocol = ProtocolFixture::new();
    for count in 1..=12usize {
        for min_pattern in 0..4 {
            for insert_pattern in 0..3 {
                let tree = build(&mut protocol, count, min_pattern, insert_pattern);
                for (w, h) in [(1920, 1080), (1200, 900), (800, 1200), (500, 300)] {
                    for gap in [0, 8] {
                        for bias in [SplitBias::Auto, SplitBias::Horizontal, SplitBias::Vertical] {
                            for clients in [ClientMinimums::Honour, ClientMinimums::Ignore] {
                                let root = tree.root.as_ref().unwrap();
                                let memo = Minimums::of_tree(root, gap, clients);
                                let walk = Minimums::uncached(gap, clients);
                                assert!(
                                    laid_out(&tree, area(w, h), bias, &memo)
                                        == laid_out(&tree, area(w, h), bias, &walk),
                                    "{count} windows, minimums {min_pattern}, insertion \
                                     {insert_pattern}, {w}x{h}, gap {gap}, {bias:?}, \
                                     {clients:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    // Deep trees exhaust the fit search budget; the answer still matches.
    for count in [40usize, 100] {
        for min_pattern in 0..4 {
            let tree = build(&mut protocol, count, min_pattern, 0);
            let root = tree.root.as_ref().unwrap();
            let area = area(2560, 1440);
            let memo = Minimums::of_tree(root, 8, ClientMinimums::Honour);
            let walk = Minimums::uncached(8, ClientMinimums::Honour);
            assert!(
                laid_out(&tree, area, SplitBias::Auto, &memo)
                    == laid_out(&tree, area, SplitBias::Auto, &walk),
                "{count} windows, minimums {min_pattern}"
            );
        }
    }
}

#[test]
fn classic_layout_matches_a_tree_with_no_client_minimums() {
    let mut protocol = ProtocolFixture::new();
    for count in 1..=12usize {
        for min_pattern in 1..4 {
            for insert_pattern in 0..3 {
                let plain = build(&mut protocol, count, 0, insert_pattern);
                let declared = build(&mut protocol, count, min_pattern, insert_pattern);
                for (w, h) in [(1920, 1080), (1200, 900), (800, 1200), (500, 300)] {
                    let rects = |tree: &BspLayout| -> Vec<_> {
                        tree.layout(area(w, h), 8, SplitBias::Auto)
                            .into_iter()
                            .map(|(_, rect)| rect)
                            .collect()
                    };
                    assert_eq!(
                        rects(&declared),
                        rects(&plain),
                        "{count} windows, minimums {min_pattern}, insertion \
                         {insert_pattern}, {w}x{h}"
                    );
                }
            }
        }
    }
}

#[test]
fn one_pass_reads_each_client_minimum_once() {
    let mut protocol = ProtocolFixture::new();
    for (count, min_pattern) in [(1usize, 0), (12, 2), (200, 0), (200, 2)] {
        let tree = build(&mut protocol, count, min_pattern, 0);
        let windows = tree.windows();
        let last = windows.last().unwrap().toplevel().unwrap().wl_surface();
        let reads = |pass: &dyn Fn()| {
            LEAF_READS.with(|reads| reads.set(0));
            pass();
            LEAF_READS.with(std::cell::Cell::get)
        };
        let area = area(2560, 1440);
        let reef = reads(&|| {
            drop(tree.layout_honouring_client_minimums(area, 8, SplitBias::Auto));
        });
        assert_eq!(reef, count, "reef layout of {count} windows");
        let reef_resize = reads(&|| {
            let resize =
                tree.resize_splits_with(last, area, SplitBias::Auto, ClientMinimums::Honour);
            drop(resize);
        });
        assert_eq!(reef_resize, count, "reef resize splits of {count} windows");
        // Classic never asks a client for its minimum.
        let layout = reads(&|| drop(tree.layout(area, 8, SplitBias::Auto)));
        assert_eq!(layout, 0, "layout of {count} windows");
        let resize = reads(&|| drop(tree.resize_splits(last, area, SplitBias::Auto)));
        assert_eq!(resize, 0, "resize splits of {count} windows");
        let hit = reads(&|| {
            drop(tree.hit_test_split(area, 8, (1280.0, 720.0).into(), SplitBias::Auto));
        });
        assert_eq!(hit, 0, "hit test of {count} windows");
    }
}
