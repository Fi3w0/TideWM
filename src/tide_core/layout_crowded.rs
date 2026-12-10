//! Where Classic puts its next tile once the focused one has become small.
//!
//! Each new window splits the focused tile in two. Opened in a row, that
//! halves the same tile again and again, and a dozen windows later the
//! newest tiles are slivers. When the tile that would be split cannot give
//! both halves a usable size, the new window splits the largest tile of the
//! workspace instead.

use super::*;

/// The smallest size, in logical pixels, a tile may be left with on the split
/// axis when a new window splits it (before the tile's own gaps are added).
/// About the width of a terminal showing a few columns; below it a tile can
/// show nothing useful.
pub(crate) const MIN_TILE_SPAN: i32 = 64;

/// What the BSP tree needs to know about the screen to place a window: the
/// area its tiles share and the gap between them, as the last retile used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TilingContext {
    pub area: Rectangle<i32, Logical>,
    pub gap: i32,
}

/// Smallest half of a tile's `span` that still holds a window: the tile gap on
/// both sides plus `MIN_TILE_SPAN`.
fn split_floor(gap: i32) -> i32 {
    gap.max(0).saturating_mul(2).saturating_add(MIN_TILE_SPAN)
}

/// Whether splitting `area` leaves both halves at least `floor` along the axis
/// the layout will split it on.
fn splits_above_floor(area: Rectangle<i32, Logical>, bias: SplitBias, floor: i32) -> bool {
    let span = match split_axis(area, bias) {
        Axis::Horizontal => area.size.w,
        Axis::Vertical => area.size.h,
    };
    span / 2 >= floor
}

/// Every leaf of `root` with its path and the area the layout gives it before
/// the gap is applied, in tree order.
fn leaf_areas(
    root: &Node,
    fit: TilingContext,
    bias: SplitBias,
) -> Vec<(Vec<Side>, Rectangle<i32, Logical>)> {
    let minimums = Minimums::of_tree(root, fit.gap, ClientMinimums::Ignore);
    let mut leaves = Vec::new();
    let mut pending = vec![(root, fit.area, Vec::new())];
    while let Some((node, area, path)) = pending.pop() {
        match node {
            Node::Leaf(_) => leaves.push((path, area)),
            Node::Split {
                ratio,
                first,
                second,
            } => {
                let (_, first_area, second_area) = split_node(node, area, *ratio, bias, &minimums);
                let (mut first_path, mut second_path) = (path.clone(), path);
                first_path.push(Side::First);
                second_path.push(Side::Second);
                pending.push((second, second_area, second_path));
                pending.push((first, first_area, first_path));
            }
        }
    }
    leaves
}

/// The leaf a new window splits. `wanted` (the focused tile, or the last one)
/// keeps it while both halves stay above the floor. Otherwise the largest
/// tile that can still be split above the floor, and when no tile can be, the
/// largest tile. Ties go to the tile nearest `wanted`, then to the earlier one
/// in tree order, so the choice never depends on anything but the tree.
fn split_target(root: &Node, wanted: Vec<Side>, fit: TilingContext, bias: SplitBias) -> Vec<Side> {
    let leaves = leaf_areas(root, fit, bias);
    let Some((_, wanted_area)) = leaves.iter().find(|(path, _)| *path == wanted) else {
        return wanted;
    };
    let floor = split_floor(fit.gap);
    if splits_above_floor(*wanted_area, bias, floor) {
        return wanted;
    }
    // Twice the centre, so odd sizes stay exact.
    let centre = |area: &Rectangle<i32, Logical>| {
        (
            2 * i64::from(area.loc.x) + i64::from(area.size.w),
            2 * i64::from(area.loc.y) + i64::from(area.size.h),
        )
    };
    let (wx, wy) = centre(wanted_area);
    let rank = |index: usize, area: &Rectangle<i32, Logical>| {
        let (x, y) = centre(area);
        let size = i64::from(area.size.w) * i64::from(area.size.h);
        (
            std::cmp::Reverse(size),
            (x - wx).pow(2) + (y - wy).pow(2),
            index,
        )
    };
    let best = |only_splittable: bool| {
        leaves
            .iter()
            .enumerate()
            .filter(|(_, (_, area))| !only_splittable || splits_above_floor(*area, bias, floor))
            .min_by_key(|(index, (_, area))| rank(*index, area))
            .map(|(_, (path, _))| path.clone())
    };
    best(true).or_else(|| best(false)).unwrap_or(wanted)
}

impl Layouts {
    /// Records `output`'s tiling area and gap, as the retile just used them.
    pub(crate) fn note_tiling(&mut self, output: &str, fit: TilingContext) {
        if self.tiling.get(output) != Some(&fit) {
            self.tiling.insert(output.to_owned(), fit);
        }
    }

    /// Forgets the outputs `keep` rejects.
    pub(crate) fn retain_tiling(&mut self, keep: impl Fn(&str) -> bool) {
        self.tiling.retain(|output, _| keep(output));
    }

    /// The screen context for a new tile on `workspace` when its tree is a
    /// plain Classic BSP one. None under Scroll, Master and Cascade (where
    /// the tree order is the window order), and before the first retile.
    pub(super) fn fitted_insertion(&self, output: &str, workspace: u32) -> Option<TilingContext> {
        let fit = self.tiling.get(output).copied()?;
        self.is_classic_bsp(output, workspace).then_some(fit)
    }

    fn is_classic_bsp(&self, output: &str, workspace: u32) -> bool {
        self.scroll.config.is_none()
            && matches!(
                self.algorithm(output, workspace),
                LayoutAlgorithm::Bsp | LayoutAlgorithm::Floating
            )
    }

    /// Rebuilds `workspace`'s tree when `fit` leaves some window without any
    /// area (a Scroll strip switched to Classic is one split per window and
    /// runs out of pixels), so every window gets a tile and no two overlap.
    /// A tree that already fits is left alone. Returns whether it rebuilt.
    pub(crate) fn repack_crowded(
        &mut self,
        output: &str,
        workspace: u32,
        fit: TilingContext,
    ) -> bool {
        if !self.is_classic_bsp(output, workspace) {
            return false;
        }
        let bias = self.split_bias;
        let key = (output.to_owned(), workspace);
        let repacked = self
            .trees
            .get_mut(&key)
            .is_some_and(|tree| tree.repack_if_empty_tiles(fit, bias));
        if repacked {
            self.bump_topology_revision();
        }
        repacked
    }
}

impl BspLayout {
    /// `insert`, except that a tile too small to split gives way to the
    /// largest one (see the module docs). `bias` is the tree's split bias.
    pub(crate) fn insert_fitted(
        &mut self,
        window: Window,
        target: Option<&WlSurface>,
        fit: TilingContext,
        bias: SplitBias,
    ) {
        let Some(root) = self.root.take() else {
            return self.insert(window, target);
        };
        let wanted = target
            .and_then(|target| find_path(&root, target))
            .unwrap_or_else(|| last_leaf_path(&root));
        let path = split_target(&root, wanted, fit, bias);
        self.root = Some(insert_at(root, &path, window));
        self.len += 1;
    }
}

impl BspLayout {
    /// Fewest windows worth checking for an empty tile; a handful always fit.
    const REPACK_FROM: usize = 12;

    /// Reinserts every window, in tree order, as if opened in a row, when
    /// some tile of the current tree has no area. Returns whether it did.
    fn repack_if_empty_tiles(&mut self, fit: TilingContext, bias: SplitBias) -> bool {
        let empty = |tree: &Self| {
            tree.root.as_ref().is_some_and(|root| {
                leaf_areas(root, fit, bias)
                    .iter()
                    .any(|(_, area)| area.size.w < 1 || area.size.h < 1)
            })
        };
        if self.len < Self::REPACK_FROM || !empty(self) {
            return false;
        }
        let mut rebuilt = Self::default();
        let mut previous: Option<WlSurface> = None;
        for window in self.windows() {
            let surface = window.toplevel().map(|t| t.wl_surface().clone());
            rebuilt.insert_fitted(window, previous.as_ref(), fit, bias);
            previous = surface;
        }
        *self = rebuilt;
        true
    }
}

#[cfg(test)]
#[path = "layout_crowded_tests.rs"]
mod tests;
