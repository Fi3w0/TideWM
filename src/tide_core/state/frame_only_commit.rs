//! Commits that change nothing on screen.
//!
//! Some clients drive their own clock with frame callbacks: Firefox's
//! refresh driver sends `wl_surface.frame` plus `commit` on every callback,
//! with no buffer and no damage, whenever a page keeps it ticking. Each such
//! commit used to request a redraw of every output showing the window. The
//! damage tracker then found nothing to draw, so the output rendered an empty
//! frame only to answer the callback: about 26 empty frames a second for a
//! card in the live overview, and one per retrace on the desktop.
//!
//! A commit is frame-only when nothing the renderer reads from the window's
//! surface tree changed: per surface its buffer commit counter, size, scale,
//! transform, viewport and subsurface offset, opaque region, alpha
//! multiplier and blur region, plus the tree's order and the window
//! geometry. Such a commit requests no redraw. Its frame callbacks are held
//! like a `max_fps` cap holds them and answered by the cap's timer one
//! retrace (or the card's `frame_throttle`) after the last answer, without
//! a render. A frame that renders anyway answers them first.
//!
//! A commit carrying presentation feedback or a FIFO barrier takes the
//! normal path: both wait for a presented frame. Everything else that a
//! commit can change on screen moves the fingerprint, so a missed case
//! costs an empty frame, never a stale picture, as long as the fingerprint
//! covers what the renderer reads.

use std::{cell::RefCell, time::Duration};

use smithay::{
    backend::renderer::utils::{CommitCounter, RendererSurfaceStateUserData, SurfaceView},
    output::Output,
    reexports::wayland_server::{backend::ObjectId, protocol::wl_surface::WlSurface, Resource},
    utils::{Logical, Point, Rectangle, Size, Transform},
    wayland::{
        alpha_modifier::AlphaModifierSurfaceCachedState,
        background_effect::BackgroundEffectSurfaceCachedState,
        compositor::{
            with_states, with_surface_tree_downward, RectangleKind, SubsurfaceCachedState,
            SurfaceData, TraversalAction,
        },
        fifo::FifoBarrierCachedState,
        presentation::PresentationFeedbackCachedState,
        shell::xdg::SurfaceCachedState,
    },
};

use super::{SessionLock, Tide};

/// What the renderer reads from one surface of a window's tree.
#[derive(Clone, Debug, PartialEq)]
struct SurfacePrint {
    id: ObjectId,
    commit: Option<CommitCounter>,
    buffer: Option<Size<i32, Logical>>,
    scale: i32,
    transform: Transform,
    view: Option<SurfaceView>,
    opaque: Vec<Rectangle<i32, Logical>>,
    offset: Point<i32, Logical>,
    alpha: Option<u32>,
    blur: Option<Vec<(bool, Rectangle<i32, Logical>)>>,
}

/// The whole tree, root first, plus the root's window geometry.
#[derive(Clone, Debug, PartialEq)]
struct TreePrint {
    surfaces: Vec<SurfacePrint>,
    geometry: Option<Rectangle<i32, Logical>>,
}

/// Last fingerprint of a root, kept on the root surface itself so it goes
/// away with the surface.
#[derive(Default)]
struct LastPrint(RefCell<Option<TreePrint>>);

fn surface_print(surface: &WlSurface, states: &SurfaceData) -> SurfacePrint {
    let renderer = states
        .data_map
        .get::<RendererSurfaceStateUserData>()
        .map(|data| {
            let data = data.lock().unwrap();
            (
                data.current_commit(),
                data.buffer_size(),
                data.buffer_scale(),
                data.buffer_transform(),
                data.view(),
                data.opaque_regions().map(<[_]>::to_vec).unwrap_or_default(),
            )
        });
    let (commit, buffer, scale, transform, view, opaque) = match renderer {
        Some((commit, buffer, scale, transform, view, opaque)) => {
            (Some(commit), buffer, scale, transform, view, opaque)
        }
        None => (None, None, 1, Transform::Normal, None, Vec::new()),
    };
    let offset = states
        .cached_state
        .get::<SubsurfaceCachedState>()
        .current()
        .location;
    let alpha = states
        .cached_state
        .get::<AlphaModifierSurfaceCachedState>()
        .current()
        .multiplier();
    let blur = states
        .cached_state
        .get::<BackgroundEffectSurfaceCachedState>()
        .current()
        .blur_region
        .as_ref()
        .map(|region| {
            region
                .rects
                .iter()
                .map(|(kind, rect)| (matches!(kind, RectangleKind::Add), *rect))
                .collect()
        });
    SurfacePrint {
        id: surface.id(),
        commit,
        buffer,
        scale,
        transform,
        view,
        opaque,
        offset,
        alpha,
        blur,
    }
}

/// Whether this surface's commit waits for a presented frame.
fn awaits_presentation(states: &SurfaceData) -> bool {
    !states
        .cached_state
        .get::<PresentationFeedbackCachedState>()
        .current()
        .callbacks
        .is_empty()
        || states
            .cached_state
            .get::<FifoBarrierCachedState>()
            .current()
            .barrier
            .as_ref()
            .is_some_and(|barrier| !barrier.is_signaled())
}

/// The tree's fingerprint, or `None` when a surface in it waits for a
/// presented frame.
fn tree_print(root: &WlSurface) -> Option<TreePrint> {
    let mut surfaces = Vec::new();
    let mut presents = false;
    with_surface_tree_downward(
        root,
        (),
        |_, _, ()| TraversalAction::DoChildren(()),
        |surface, states, ()| {
            presents |= awaits_presentation(states);
            surfaces.push(surface_print(surface, states));
        },
        |_, _, ()| true,
    );
    if presents {
        return None;
    }
    let geometry = with_states(root, |states| {
        states
            .cached_state
            .get::<SurfaceCachedState>()
            .current()
            .geometry
    });
    Some(TreePrint { surfaces, geometry })
}

impl Tide {
    /// Records the fingerprint of a mapped window's tree after a commit
    /// and reports whether the commit left it unchanged. Only mapped
    /// toplevels take part; any other root always redraws.
    pub(crate) fn commit_is_frame_only(&self, root: &WlSurface) -> bool {
        if self.mapped_toplevel_window(root).is_none() {
            return false;
        }
        let print = tree_print(root);
        with_states(root, |states| {
            let last = states.data_map.get_or_insert(LastPrint::default);
            let mut last = last.0.borrow_mut();
            let unchanged = print.is_some() && *last == print;
            *last = print;
            unchanged
        })
    }

    /// Answers a frame-only commit of a mapped window without a redraw: its
    /// frame callbacks wait for the next slot of the fastest output that
    /// draws it. A window no output draws gets none, as with any commit.
    pub(crate) fn hold_frame_only_commit(&mut self, root: &WlSurface) {
        let Some(window) = self.mapped_toplevel_window(root) else {
            return;
        };
        // A frame already on its way answers the callbacks; a locked
        // session draws no windows; Depth trickles a sleeping window's.
        if self.render.motion.redraw_requests.is_global()
            || !matches!(self.session_lock, SessionLock::Unlocked)
            || self.depth_asleep(root)
        {
            return;
        }
        self.refresh_space();
        let outputs: Vec<Output> = self.space.outputs().cloned().collect();
        let mut slot: Option<(Output, Duration, Duration)> = None;
        for output in outputs {
            // A dark output (DPMS off, VT switched away) renders nothing and
            // answered no callbacks before; it answers none here either.
            if !self.output_shows_frames(&output) {
                continue;
            }
            let Some(placements) = self.render_placements(&output) else {
                continue;
            };
            let Some(placement) = placements
                .iter()
                .find(|placement| placement.surface() == Some(root))
            else {
                continue;
            };
            let period = crate::backend::udev::live_output_refresh_period(&output)
                .unwrap_or(crate::backend::animation_pacing::IDLE_MAINTENANCE);
            let gap = self
                .frame_gap(root, placement.frame_throttle)
                .unwrap_or_default()
                .max(period);
            if slot.as_ref().is_none_or(|(_, best, _)| gap < *best) {
                slot = Some((output, gap, period));
            }
        }
        if let Some((output, gap, period)) = slot {
            self.hold_frame_request(&window, &output, gap, period);
        }
    }
}
