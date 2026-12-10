//! Minimum footprints of BSP subtrees, memoized for one layout pass.
//!
//! Classic ignores client-declared XDG minimum sizes, like sway, i3 and
//! Hyprland: every tile gets its layout share and a client that draws larger
//! is clipped to its tile. Its only floors are a pixel per tile and the gaps
//! between tiles. Ocean reefs still honour client minimums.

use std::marker::PhantomData;

use super::*;

#[cfg(test)]
thread_local! {
    /// Client minimum reads on this thread, so tests can pin a pass's work.
    static LEAF_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether a BSP pass reads client-declared XDG minimum sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClientMinimums {
    /// Ocean reefs: a leaf's footprint is its client's minimum.
    Honour,
    /// Classic: every leaf's footprint is one pixel.
    Ignore,
}

/// A leaf's footprint under `clients`.
fn leaf_footprint(window: &Window, clients: ClientMinimums) -> (i32, i32) {
    match clients {
        ClientMinimums::Honour => leaf_minimum(window),
        ClientMinimums::Ignore => (1, 1),
    }
}

/// A leaf's client-declared minimum footprint. Zero-sized minima are not a
/// constraint; use one pixel so arithmetic stays well-formed.
pub(super) fn leaf_minimum(window: &Window) -> (i32, i32) {
    #[cfg(test)]
    LEAF_READS.with(|reads| reads.set(reads.get() + 1));
    let minimum = window
        .toplevel()
        .map(|toplevel| {
            with_states(toplevel.wl_surface(), |states| {
                let mut guard = states.cached_state.get::<SurfaceCachedState>();
                guard.current().min_size
            })
        })
        .unwrap_or_else(|| (0, 0).into());
    (minimum.w.max(1), minimum.h.max(1))
}

/// Component-wise lower bound for a subtree. A split can choose either
/// orientation, so taking the smaller width and height independently is
/// deliberately optimistic; it is a feasibility hint for choosing the split
/// axis, not a promised rectangle. The actual per-node choice still falls
/// back to the aspect-driven axis when neither orientation fits.
fn subtree_minimum(node: &Node, gap: i32, clients: ClientMinimums) -> (i32, i32) {
    let gap = gap.max(0);
    match node {
        Node::Leaf(window) => leaf_footprint(window, clients),
        Node::Split { first, second, .. } => combine(
            subtree_minimum(first, gap, clients),
            subtree_minimum(second, gap, clients),
            gap,
        ),
    }
}

fn combine(first: (i32, i32), second: (i32, i32), gap: i32) -> (i32, i32) {
    let (fw, fh) = first;
    let (sw, sh) = second;
    let horizontal = (fw.saturating_add(sw).saturating_add(gap), fh.max(sh));
    let vertical = (fw.max(sw), fh.saturating_add(sh).saturating_add(gap));
    (horizontal.0.min(vertical.0), horizontal.1.min(vertical.1))
}

/// Every subtree minimum of one tree for one gap, computed bottom-up once.
///
/// Choosing a split axis asks for subtree minimums at every node the fit
/// search visits. Recomputing them there walked the subtree and locked each
/// leaf's surface state on every visit, so one layout of a deep tree cost
/// far more than its window count (100 windows: 28 ms in a release build).
/// The answers are identical; they are just looked up. The memo borrows the
/// tree for its whole life, so node addresses stay valid keys and it cannot
/// outlive the pass that built it.
pub(super) struct Minimums<'tree> {
    gap: i32,
    clients: ClientMinimums,
    by_node: HashMap<*const Node, Footprints>,
    /// False only for the test-only uncached walk.
    memoized: bool,
    tree: PhantomData<&'tree Node>,
}

#[derive(Clone, Copy)]
struct Footprints {
    /// With the pass's gap between split children.
    gapped: (i32, i32),
    gapless: (i32, i32),
}

impl<'tree> Minimums<'tree> {
    pub(super) fn of_tree(root: &'tree Node, gap: i32, clients: ClientMinimums) -> Self {
        let gap = gap.max(0);
        let mut by_node = HashMap::new();
        // Iterative post-order, like `collect`: deep chains must not
        // recurse once per window.
        let mut pending = vec![(root, false)];
        while let Some((node, children_done)) = pending.pop() {
            match node {
                Node::Leaf(window) => {
                    let minimum = leaf_footprint(window, clients);
                    let footprints = Footprints {
                        gapped: minimum,
                        gapless: minimum,
                    };
                    by_node.insert(std::ptr::from_ref(node), footprints);
                }
                Node::Split { first, second, .. } if !children_done => {
                    pending.push((node, true));
                    pending.push((second, false));
                    pending.push((first, false));
                }
                Node::Split { first, second, .. } => {
                    let first: Footprints = by_node[&std::ptr::from_ref(&**first)];
                    let second: Footprints = by_node[&std::ptr::from_ref(&**second)];
                    let footprints = Footprints {
                        gapped: combine(first.gapped, second.gapped, gap),
                        gapless: combine(first.gapless, second.gapless, 0),
                    };
                    by_node.insert(std::ptr::from_ref(node), footprints);
                }
            }
        }
        Self {
            gap,
            clients,
            by_node,
            memoized: true,
            tree: PhantomData,
        }
    }

    /// No memo: every query walks the subtree, as layout did before.
    #[cfg(test)]
    pub(super) fn uncached(gap: i32, clients: ClientMinimums) -> Self {
        Self {
            gap: gap.max(0),
            clients,
            by_node: HashMap::new(),
            memoized: false,
            tree: PhantomData,
        }
    }

    /// `node`'s minimum with this pass's gap between split children.
    pub(super) fn of(&self, node: &Node) -> (i32, i32) {
        match self.by_node.get(&std::ptr::from_ref(node)) {
            Some(footprints) => footprints.gapped,
            None => self.walk(node, self.gap),
        }
    }

    /// `node`'s minimum with no gaps; a leaf's is its own footprint.
    pub(super) fn gapless(&self, node: &Node) -> (i32, i32) {
        match self.by_node.get(&std::ptr::from_ref(node)) {
            Some(footprints) => footprints.gapless,
            None => self.walk(node, 0),
        }
    }

    /// The slow answer for a node the memo does not hold. Every node a pass
    /// asks about is in its own tree, so a miss on a memoized pass is a bug;
    /// release builds still answer correctly.
    fn walk(&self, node: &Node, gap: i32) -> (i32, i32) {
        debug_assert!(
            !self.memoized,
            "subtree minimum asked for a node outside this pass's tree"
        );
        subtree_minimum(node, gap, self.clients)
    }
}

#[cfg(test)]
#[path = "layout_minimum_tests.rs"]
mod tests;
