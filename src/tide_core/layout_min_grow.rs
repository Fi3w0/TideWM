//! Growing a BSP tile toward its client's minimum size without starving others.
//!
//! When a client renders at its XDG minimum because its tile is smaller,
//! Classic grows the nearest split around it. If the workspace cannot fit
//! every minimum, that grow pushes a neighbour below its own minimum, the
//! neighbour refuses in turn, and the workspace is reconfigured every frame
//! forever. A grow is therefore kept only when it lowers the workspace's
//! total shortfall below client minimums. The shortfall is a non-negative
//! integer, so a run of grows always ends. A minimum that cannot fit then
//! stays larger than its tile, as with no grow at all (sway never re-lays
//! out on an oversized tiled commit; it clips the surface instead).

use smithay::utils::Size;

use super::minimum::leaf_minimum;
use super::*;

impl BspLayout {
    /// How far, over every tile and both axes, tiles fall short of their
    /// clients' minimum sizes (see `shortfall`).
    fn minimum_shortfall(&self, area: Rectangle<i32, Logical>, gap: i32, bias: SplitBias) -> i64 {
        self.layout(area, gap, bias)
            .iter()
            .map(|(window, rect)| shortfall(leaf_minimum(window), rect.size))
            .fold(0, i64::saturating_add)
    }
}

impl BspLayout {
    /// The nearest split on `axis` around `target`, its stored ratio, and the
    /// ratio that gives `target`'s side `delta_pixels` more than it gets now.
    /// "Now" is the ratio the layout actually uses: it already clamps the
    /// stored ratio so each side gets its minimum footprint, and growing the
    /// stored ratio inside that clamp would change nothing on screen.
    fn grown_ratio(
        &self,
        target: &WlSurface,
        area: Rectangle<i32, Logical>,
        gap: i32,
        bias: SplitBias,
        axis: Axis,
        delta_pixels: f64,
    ) -> Option<(Vec<Side>, f32, f32)> {
        let hit = self
            .resize_splits(target, area, bias)
            .into_iter()
            .find(|hit| hit.axis == axis)?;
        let root = self.root.as_ref()?;
        let node = node_at_path(root, &hit.path)?;
        let Node::Split { ratio, .. } = node else {
            return None;
        };
        let minimums = Minimums::of_tree(root, gap);
        let (first_area, _) = split_areas(node, hit.area, *ratio, axis, &minimums);
        let (first_span, span) = match axis {
            Axis::Horizontal => (first_area.size.w, hit.area.size.w),
            Axis::Vertical => (first_area.size.h, hit.area.size.h),
        };
        if span <= 0 {
            return None;
        }
        let toward_first = if hit.target_side == Some(Side::First) {
            1.0
        } else {
            -1.0
        };
        let used = first_span as f32 / span as f32;
        let next = (used + delta_pixels as f32 * toward_first / span as f32).clamp(0.05, 0.95);
        ((next - *ratio).abs() > f32::EPSILON).then_some((hit.path, *ratio, next))
    }
}

/// Squared pixels a tile falls short of its minimum, per axis. Squaring
/// makes one tile crushed far below its minimum cost more than two tiles a
/// little short, so a grow cannot buy a small gain by starving a neighbour.
fn shortfall(minimum: (i32, i32), size: Size<i32, Logical>) -> i64 {
    let short = |minimum: i32, size: i32| {
        let short = i64::from(minimum).saturating_sub(i64::from(size)).max(0);
        short.saturating_mul(short)
    };
    short(minimum.0, size.w).saturating_add(short(minimum.1, size.h))
}

impl Layouts {
    /// Grows the nearest BSP split around `surface` by `delta_pixels` on
    /// `axis`, for a client whose XDG minimum is larger than its tile: a real
    /// layout constraint should resize the tree, not eject the window into
    /// floating. The grow is kept only when it lowers the workspace's total
    /// shortfall below client minimums (see the module docs).
    /// Master/cascade/Scroll return false.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn grow_for_client_minimum(
        &mut self,
        output: &str,
        workspace: u32,
        area: Rectangle<i32, Logical>,
        gap: i32,
        surface: &WlSurface,
        axis: Axis,
        delta_pixels: f64,
    ) -> bool {
        if self.scroll.config.is_some() || self.algorithm(output, workspace) != LayoutAlgorithm::Bsp
        {
            return false;
        }
        let bias = self.split_bias;
        let Some(tree) = self.trees.get_mut(&(output.to_string(), workspace)) else {
            return false;
        };
        let Some((path, previous, next)) =
            tree.grown_ratio(surface, area, gap, bias, axis, delta_pixels)
        else {
            return false;
        };
        let before = tree.minimum_shortfall(area, gap, bias);
        tree.set_ratio(&path, next);
        if tree.minimum_shortfall(area, gap, bias) >= before {
            tree.set_ratio(&path, previous);
            return false;
        }
        self.bump_topology_revision();
        true
    }

    /// Whether laying `surface`'s workspace out now would bring its tile
    /// closer to the client's minimum than `promised`, the size it was last
    /// configured to. True after a client raised its minimum: the layout
    /// already makes room for known minimums, so a plain retile catches up
    /// even when no grow is kept.
    pub(crate) fn tile_nearer_minimum(
        &self,
        output: &str,
        workspace: u32,
        area: Rectangle<i32, Logical>,
        gap: i32,
        surface: &WlSurface,
        promised: Size<i32, Logical>,
    ) -> bool {
        self.layout(output, workspace, area, gap)
            .iter()
            .find(|(window, _)| is_window(window, surface))
            .is_some_and(|(window, rect)| {
                let minimum = leaf_minimum(window);
                shortfall(minimum, rect.size) < shortfall(minimum, promised)
            })
    }
}

#[cfg(test)]
#[path = "layout_min_grow_tests.rs"]
mod tests;
