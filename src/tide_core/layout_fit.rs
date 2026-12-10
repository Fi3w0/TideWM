//! Bounded feasibility search used by Classic's adaptive split-axis choice.

use super::*;

/// Upper bound on subtree visits for one top-level fit query. The search
/// tries both orientations at every split, which is exponential in tree depth
/// when a deep tree cannot satisfy every leaf minimum; past this budget the
/// query answers "does not fit" and the caller keeps its default axis.
const FIT_SEARCH_BUDGET: u32 = 256;

/// Recursively test whether a subtree can fit without overflowing a leaf's
/// client minimum. Children may choose their own orientation, which is what
/// distinguishes a real two-row result from the optimistic component-wise
/// bounds in `Minimums`. The search is bounded: subtrees whose gapless
/// optimistic minimum already exceeds the area are rejected without
/// descending, and the total work is capped by `FIT_SEARCH_BUDGET`.
pub(super) fn fits_node(node: &Node, area: Rectangle<i32, Logical>, minimums: &Minimums) -> bool {
    let mut budget = FIT_SEARCH_BUDGET;
    fits_node_bounded(node, area, minimums, &mut budget)
}

fn fits_node_bounded(
    node: &Node,
    area: Rectangle<i32, Logical>,
    minimums: &Minimums,
    budget: &mut u32,
) -> bool {
    match node {
        Node::Leaf(_) => {
            let (min_w, min_h) = minimums.gapless(node);
            area.size.w >= min_w && area.size.h >= min_h
        }
        Node::Split {
            ratio,
            first,
            second,
        } => {
            if *budget == 0 {
                return false;
            }
            *budget -= 1;
            // Splits partition the area exactly, so a fit implies the area
            // covers the gapless optimistic minimum; reject early otherwise.
            let (min_w, min_h) = minimums.gapless(node);
            if area.size.w < min_w || area.size.h < min_h {
                return false;
            }
            for axis in [Axis::Horizontal, Axis::Vertical] {
                let (first_area, second_area) = split_areas(node, area, *ratio, axis, minimums);
                if fits_node_bounded(first, first_area, minimums, budget)
                    && fits_node_bounded(second, second_area, minimums, budget)
                {
                    return true;
                }
            }
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocean::test_protocol::ProtocolFixture;

    fn area(w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((0, 0).into(), (w, h).into())
    }

    #[test]
    fn bsp_layout_of_many_unfittable_windows_stays_bounded() {
        // A right-leaning chain whose tail cannot fit used to take
        // exponential time in `fits_node` (30 windows: ~8 s in debug).
        for (count, mw, mh) in [(30usize, 1, 1), (100, 1, 1), (200, 1, 1), (100, 40, 30)] {
            let mut protocol = ProtocolFixture::new();
            let mut layout = BspLayout::default();
            for _ in 0..count {
                let window = protocol.window_with_min((mw, mh));
                layout.insert(window, None);
            }
            let started = std::time::Instant::now();
            let rects =
                layout.layout_honouring_client_minimums(area(1920, 1080), 8, SplitBias::Auto);
            let elapsed = started.elapsed();
            assert_eq!(rects.len(), count);
            assert!(
                elapsed < std::time::Duration::from_secs(2),
                "{count} windows took {elapsed:?}"
            );
            eprintln!("bsp layout of {count} unfittable windows: {elapsed:?}");
        }
    }
}
