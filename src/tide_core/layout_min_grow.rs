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

use std::hash::{Hash, Hasher};

use smithay::utils::Size;

use super::minimum::leaf_minimum;
use super::*;

/// How the compositor trims a tile's slot before promising it to the
/// client (outside tab band, pseudo-tile scale), or `None` for a window whose
/// slot is not its size (fullscreen). Shortfall is judged on the trimmed
/// rectangle, the one the client was configured to.
pub(crate) type Presentation<'a> =
    &'a dyn Fn(&WlSurface, Rectangle<i32, Logical>) -> Option<Rectangle<i32, Logical>>;

/// One commit where a tiled client rendered at its XDG minimum on the
/// flagged axes because its promised tile was smaller.
pub(crate) struct MinimumRefusal<'a> {
    pub(crate) output: &'a str,
    pub(crate) workspace: u32,
    pub(crate) area: Rectangle<i32, Logical>,
    pub(crate) gap: i32,
    pub(crate) surface: &'a WlSurface,
    /// The client's declared minimum, zero for none.
    pub(crate) minimum: Size<i32, Logical>,
    pub(crate) actual: Size<i32, Logical>,
    pub(crate) promised: Size<i32, Logical>,
    pub(crate) width_at_min: bool,
    pub(crate) height_at_min: bool,
    pub(crate) present: Presentation<'a>,
}

impl BspLayout {
    /// How far, over every tile and both axes, presented tiles fall short of
    /// their clients' minimum sizes (see `shortfall`).
    fn minimum_shortfall(
        &self,
        area: Rectangle<i32, Logical>,
        gap: i32,
        bias: SplitBias,
        present: Presentation<'_>,
    ) -> i64 {
        self.layout(area, gap, bias)
            .iter()
            .filter_map(|(window, rect)| {
                let surface = window.toplevel()?.wl_surface();
                Some(shortfall(
                    leaf_minimum(window),
                    present(surface, *rect)?.size,
                ))
            })
            .fold(0, i64::saturating_add)
    }

    /// Identity of everything a grow decision reads from this tree: its
    /// shape, its windows and its ratios. A walk with no surface-state reads.
    fn fingerprint(&self, hasher: &mut impl Hasher) {
        self.len.hash(hasher);
        let mut pending: Vec<&Node> = self.root.iter().collect();
        while let Some(node) = pending.pop() {
            match node {
                Node::Leaf(window) => {
                    window
                        .toplevel()
                        .map(|t| t.wl_surface().clone())
                        .hash(hasher);
                }
                Node::Split {
                    ratio,
                    first,
                    second,
                } => {
                    ratio.to_bits().hash(hasher);
                    pending.push(second);
                    pending.push(first);
                }
            }
        }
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
    /// Answers one [`MinimumRefusal`]: grows the nearest split toward the
    /// client's minimum where that helps the workspace overall, and returns
    /// whether the workspace needs a retile (a kept grow, or a layout that
    /// already has more room for this tile than it was promised, as after a
    /// raised minimum). A tiled client cannot be refused tiling for its
    /// minimum, so with neither the window simply keeps its tile.
    ///
    /// A refusal that changed nothing is remembered per surface, keyed by
    /// every input of the decision, so the client's later identical commits
    /// skip the layout work until something changes.
    pub(crate) fn make_room_for_minimum(&mut self, refusal: &MinimumRefusal<'_>) -> bool {
        let key = self.refusal_key(refusal);
        if self.minimum_refusals.get(refusal.surface) == Some(&key) {
            return false;
        }
        let mut changed = false;
        for (constrained, axis, delta) in [
            (
                refusal.width_at_min,
                Axis::Horizontal,
                refusal.actual.w - refusal.promised.w,
            ),
            (
                refusal.height_at_min,
                Axis::Vertical,
                refusal.actual.h - refusal.promised.h,
            ),
        ] {
            if constrained {
                changed |= self.grow_for_client_minimum(refusal, axis, f64::from(delta));
            }
        }
        changed = changed || self.tile_nearer_minimum(refusal);
        if changed {
            self.minimum_refusals.remove(refusal.surface);
        } else {
            self.minimum_refusals.insert(refusal.surface.clone(), key);
        }
        changed
    }

    fn refusal_key(&self, refusal: &MinimumRefusal<'_>) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (refusal.output, refusal.workspace).hash(&mut hasher);
        let rect = refusal.area;
        (
            rect.loc.x,
            rect.loc.y,
            rect.size.w,
            rect.size.h,
            refusal.gap,
        )
            .hash(&mut hasher);
        (refusal.minimum.w, refusal.minimum.h).hash(&mut hasher);
        (refusal.actual.w, refusal.actual.h).hash(&mut hasher);
        (refusal.promised.w, refusal.promised.h).hash(&mut hasher);
        (refusal.width_at_min, refusal.height_at_min).hash(&mut hasher);
        (self.scroll.config.is_some(), self.split_bias as u8).hash(&mut hasher);
        (self.algorithm(refusal.output, refusal.workspace) as u8).hash(&mut hasher);
        if let Some(tree) = self
            .trees
            .get(&(refusal.output.to_string(), refusal.workspace))
        {
            tree.fingerprint(&mut hasher);
        }
        hasher.finish()
    }

    /// Grows the nearest BSP split around the refusing surface by
    /// `delta_pixels` on `axis`, keeping the grow only when it lowers the
    /// workspace's total shortfall below client minimums (see the module
    /// docs). Master/cascade/Scroll return false.
    fn grow_for_client_minimum(
        &mut self,
        refusal: &MinimumRefusal<'_>,
        axis: Axis,
        delta_pixels: f64,
    ) -> bool {
        let (output, workspace) = (refusal.output, refusal.workspace);
        if self.scroll.config.is_some() || self.algorithm(output, workspace) != LayoutAlgorithm::Bsp
        {
            return false;
        }
        let bias = self.split_bias;
        let (area, gap, present) = (refusal.area, refusal.gap, refusal.present);
        let Some(tree) = self.trees.get_mut(&(output.to_string(), workspace)) else {
            return false;
        };
        let Some((path, previous, next)) =
            tree.grown_ratio(refusal.surface, area, gap, bias, axis, delta_pixels)
        else {
            return false;
        };
        let before = tree.minimum_shortfall(area, gap, bias, present);
        tree.set_ratio(&path, next);
        if tree.minimum_shortfall(area, gap, bias, present) >= before {
            tree.set_ratio(&path, previous);
            return false;
        }
        self.bump_topology_revision();
        true
    }

    /// Whether laying the workspace out now would bring the refusing tile
    /// closer to the client's minimum than `promised`, the size it was last
    /// configured to. True after a client raised its minimum: the layout
    /// already makes room for known minimums, so a plain retile catches up
    /// even when no grow is kept.
    fn tile_nearer_minimum(&self, refusal: &MinimumRefusal<'_>) -> bool {
        let minimum = (refusal.minimum.w.max(1), refusal.minimum.h.max(1));
        self.layout(refusal.output, refusal.workspace, refusal.area, refusal.gap)
            .iter()
            .find(|(window, _)| is_window(window, refusal.surface))
            .and_then(|(_, rect)| (refusal.present)(refusal.surface, *rect))
            .is_some_and(|rect| {
                shortfall(minimum, rect.size) < shortfall(minimum, refusal.promised)
            })
    }
}

#[cfg(test)]
#[path = "layout_min_grow_tests.rs"]
mod tests;
