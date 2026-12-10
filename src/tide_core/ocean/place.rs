//! Pure beside-anchor placement for TideWM's Ocean canvas.
//!
//! New windows open beside the focused window (or the cluster it belongs to)
//! at their own requested size without moving or shrinking existing windows.
//! A row grows to the right until it would be wider than the view, then the
//! next window starts a new row under the cluster.
//! All geometry runs in `i64` (with `i128` for squared distances) and saturates
//! back to `i32` only at the boundary so extreme world coordinates cannot
//! overflow or panic.

use smithay::utils::{Logical, Point, Rectangle, Size};

mod geom;
use geom::{
    centre_distance_sq, centred_in_view, is_free, is_near, overlaps, saturate_i32, visible_fully,
    Rect64,
};

/// Inputs for placing a newly mapped Ocean window beside existing ones.
#[derive(Debug, Clone, Copy)]
pub(super) struct BesideRequest<'a> {
    /// Size the new window wants (already clamped by the caller). w,h >= 1.
    pub size: Size<i32, Logical>,
    /// The focused window's world rect, if there is one on this canvas.
    pub anchor: Option<Rectangle<i32, Logical>>,
    /// Every window already placed on this canvas (the anchor is one of them
    /// when it exists). Order is NOT meaningful: the result must be identical
    /// for any permutation of this slice.
    pub obstacles: &'a [Rectangle<i32, Logical>],
    /// The camera's visible world rectangle.
    pub view: Rectangle<i32, Logical>,
    /// Configured gap between windows, >= 0 (clamp negatives to 0).
    pub gap: i32,
}

/// Returns the rectangle (always `request.size`) for the new window.
pub(super) fn beside_rect(request: &BesideRequest<'_>) -> Rectangle<i32, Logical> {
    let size = (i64::from(request.size.w), i64::from(request.size.h));
    let view = Rect64::from_rect(request.view);
    let gap = i64::from(request.gap).max(0);
    let obstacles = canonical_obstacles(request.obstacles);

    // Step 1: ignore an anchor outside the current view so the window opens
    // where the user is looking.
    let effective_anchor = request
        .anchor
        .map(Rect64::from_rect)
        .filter(|&anchor| overlaps(anchor, view));

    // Step 2: with no visible anchor, centre in the view when free; otherwise
    // anchor to the obstacle whose centre is nearest the view centre.
    let anchor = match effective_anchor {
        Some(anchor) => anchor,
        None => {
            let centred = centred_in_view(view, size);
            if is_free(centred, &obstacles, gap) {
                return finish(centred, request.size);
            }
            let Some(nearest) = obstacles
                .iter()
                .copied()
                .min_by_key(|&obs| (centre_distance_sq(obs, view), obs.order_key()))
            else {
                return finish(centred, request.size);
            };
            nearest
        }
    };

    // Step 3: build the anchor's `near`-connected cluster in canonical BFS order.
    let cluster = build_cluster(anchor, &obstacles, gap);

    // Step 4a, rows: windows fill a row to the right of the anchor while the
    // row still fits the view's width, then a new row starts below the whole
    // cluster, left-aligned with it, so windows build a compact grid. A spot
    // that is off screen only because the camera sits elsewhere still counts:
    // the camera follows the new window.
    let bbox = cluster_bbox(&cluster, anchor);
    for candidate in member_candidates(anchor, size, gap).into_iter().take(2) {
        if is_free(candidate, &obstacles, gap)
            && (visible_fully(candidate, view) || candidate.right() - bbox.left() <= view.w)
        {
            return finish(candidate, request.size);
        }
    }
    let new_row = Rect64 {
        x: bbox.left(),
        y: bbox.bottom() + gap,
        w: size.0,
        h: size.1,
    };
    if is_free(new_row, &obstacles, gap) {
        return finish(new_row, request.size);
    }

    // Step 4b, passes 1 and 2: prefer the first free, fully visible candidate;
    // keep the first free candidate overall in case none fits on screen.
    let mut first_free: Option<Rect64> = None;
    for &member in &cluster {
        for candidate in member_candidates(member, size, gap) {
            if !is_free(candidate, &obstacles, gap) {
                continue;
            }
            if visible_fully(candidate, view) {
                return finish(candidate, request.size);
            }
            if first_free.is_none() {
                first_free = Some(candidate);
            }
        }
    }
    if let Some(candidate) = first_free {
        return finish(candidate, request.size);
    }

    // Step 4, pass 3: try the four edges of the cluster bounding box.
    for candidate in bbox_candidates(bbox, size, gap) {
        if is_free(candidate, &obstacles, gap) {
            return finish(candidate, request.size);
        }
    }

    // Step 4, pass 4: march right past any crowded neighbourhood.
    finish(
        march_right(bbox, anchor, size, &obstacles, gap),
        request.size,
    )
}

/// Deduplicates and sorts obstacles into canonical order so downstream passes
/// cannot observe the caller's slice ordering.
fn canonical_obstacles(raw: &[Rectangle<i32, Logical>]) -> Vec<Rect64> {
    let mut out: Vec<Rect64> = raw.iter().copied().map(Rect64::from_rect).collect();
    out.sort_unstable_by_key(|rect| rect.order_key());
    out.dedup();
    out
}

/// Connected component of `anchor` under `is_near`, ordered by BFS.
///
/// Expects `obstacles` sorted by `Rect64::order_key` and deduplicated, so
/// neighbours discovered from any node are enqueued in canonical `(y, x, h, w)`
/// order.
fn build_cluster(anchor: Rect64, obstacles: &[Rect64], gap: i64) -> Vec<Rect64> {
    let mut cluster = Vec::with_capacity(obstacles.len().min(16) + 1);
    cluster.push(anchor);

    let mut visited = vec![false; obstacles.len()];
    for (idx, &obs) in obstacles.iter().enumerate() {
        if obs == anchor {
            visited[idx] = true;
        }
    }

    let mut head = 0;
    while head < cluster.len() {
        let current = cluster[head];
        head += 1;
        for (idx, &obs) in obstacles.iter().enumerate() {
            if !visited[idx] && is_near(current, obs, gap) {
                visited[idx] = true;
                cluster.push(obs);
            }
        }
    }

    cluster
}

/// All eight side/alignment candidates around one cluster member in the fixed
/// Right, Below, Left, Above and (first, second) alignment order.
fn member_candidates(member: Rect64, (w, h): (i64, i64), gap: i64) -> [Rect64; 8] {
    let right_x = member.right() + gap;
    let below_y = member.bottom() + gap;
    let left_x = member.left() - gap - w;
    let above_y = member.top() - gap - h;
    let align_y_second = member.bottom() - h;
    let align_x_second = member.right() - w;

    [
        Rect64 {
            x: right_x,
            y: member.top(),
            w,
            h,
        },
        Rect64 {
            x: right_x,
            y: align_y_second,
            w,
            h,
        },
        Rect64 {
            x: member.left(),
            y: below_y,
            w,
            h,
        },
        Rect64 {
            x: align_x_second,
            y: below_y,
            w,
            h,
        },
        Rect64 {
            x: left_x,
            y: member.top(),
            w,
            h,
        },
        Rect64 {
            x: left_x,
            y: align_y_second,
            w,
            h,
        },
        Rect64 {
            x: member.left(),
            y: above_y,
            w,
            h,
        },
        Rect64 {
            x: align_x_second,
            y: above_y,
            w,
            h,
        },
    ]
}

fn cluster_bbox(cluster: &[Rect64], fallback: Rect64) -> Rect64 {
    let mut iter = cluster.iter().copied();
    let Some(first) = iter.next() else {
        return fallback;
    };
    let mut left = first.left();
    let mut top = first.top();
    let mut right = first.right();
    let mut bottom = first.bottom();
    for rect in iter {
        left = left.min(rect.left());
        top = top.min(rect.top());
        right = right.max(rect.right());
        bottom = bottom.max(rect.bottom());
    }
    Rect64 {
        x: left,
        y: top,
        w: right - left,
        h: bottom - top,
    }
}

/// Pass 3 candidates around the cluster bounding box, aligned to its top
/// (Right/Left) or left (Below/Above) edge.
fn bbox_candidates(bbox: Rect64, (w, h): (i64, i64), gap: i64) -> [Rect64; 4] {
    [
        Rect64 {
            x: bbox.right() + gap,
            y: bbox.top(),
            w,
            h,
        },
        Rect64 {
            x: bbox.left(),
            y: bbox.bottom() + gap,
            w,
            h,
        },
        Rect64 {
            x: bbox.left() - gap - w,
            y: bbox.top(),
            w,
            h,
        },
        Rect64 {
            x: bbox.left(),
            y: bbox.top() - gap - h,
            w,
            h,
        },
    ]
}

/// Pass 4 fallback: march right from `bbox.right + gap` at `anchor.top`,
/// jumping past the farthest colliding obstacle on each step until clear.
fn march_right(
    bbox: Rect64,
    anchor: Rect64,
    (w, h): (i64, i64),
    obstacles: &[Rect64],
    gap: i64,
) -> Rect64 {
    let mut candidate = Rect64 {
        x: bbox.right() + gap,
        y: anchor.top(),
        w,
        h,
    };
    for _ in 0..=obstacles.len() {
        let mut max_right: Option<i64> = None;
        for &obs in obstacles {
            if overlaps(candidate, obs.inflated(gap)) {
                let right = obs.right();
                max_right = Some(match max_right {
                    Some(current) => current.max(right),
                    None => right,
                });
            }
        }
        match max_right {
            Some(right) => candidate.x = right + gap,
            None => break,
        }
    }
    candidate
}

fn finish(rect: Rect64, size: Size<i32, Logical>) -> Rectangle<i32, Logical> {
    Rectangle::new(
        Point::from((saturate_i32(rect.x), saturate_i32(rect.y))),
        size,
    )
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
