//! Integer geometry for beside placement: wide arithmetic so extreme world
//! coordinates never overflow.

use smithay::utils::{Logical, Rectangle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Rect64 {
    pub(super) x: i64,
    pub(super) y: i64,
    pub(super) w: i64,
    pub(super) h: i64,
}

impl Rect64 {
    pub(super) fn from_rect(rect: Rectangle<i32, Logical>) -> Self {
        Self {
            x: i64::from(rect.loc.x),
            y: i64::from(rect.loc.y),
            w: i64::from(rect.size.w),
            h: i64::from(rect.size.h),
        }
    }

    pub(super) fn left(self) -> i64 {
        self.x
    }

    pub(super) fn top(self) -> i64 {
        self.y
    }

    pub(super) fn right(self) -> i64 {
        self.x + self.w
    }

    pub(super) fn bottom(self) -> i64 {
        self.y + self.h
    }

    pub(super) fn inflated(self, pad: i64) -> Self {
        Self {
            x: self.x - pad,
            y: self.y - pad,
            w: self.w + 2 * pad,
            h: self.h + 2 * pad,
        }
    }

    /// Canonical sort key so tie-breaking and BFS order do not depend on the
    /// caller's obstacle slice ordering.
    pub(super) fn order_key(self) -> (i64, i64, i64, i64) {
        (self.y, self.x, self.h, self.w)
    }
}

/// Strict intersection with positive area; touching edges do not overlap.
pub(super) fn overlaps(a: Rect64, b: Rect64) -> bool {
    a.left().max(b.left()) < a.right().min(b.right())
        && a.top().max(b.top()) < a.bottom().min(b.bottom())
}

/// True when `candidate` clears every obstacle by at least `gap` pixels.
pub(super) fn is_free(candidate: Rect64, obstacles: &[Rect64], gap: i64) -> bool {
    obstacles
        .iter()
        .all(|&obs| !overlaps(candidate, obs.inflated(gap)))
}

/// True when `a` and `b` overlap or sit within `gap` pixels of each other.
pub(super) fn is_near(a: Rect64, b: Rect64, gap: i64) -> bool {
    overlaps(a, b.inflated(gap + 1))
}

/// True when `candidate` lies completely inside `view`.
pub(super) fn visible_fully(candidate: Rect64, view: Rect64) -> bool {
    candidate.left() >= view.left()
        && candidate.right() <= view.right()
        && candidate.top() >= view.top()
        && candidate.bottom() <= view.bottom()
}

pub(super) fn centred_in_view(view: Rect64, (w, h): (i64, i64)) -> Rect64 {
    Rect64 {
        x: view.x + (view.w - w) / 2,
        y: view.y + (view.h - h) / 2,
        w,
        h,
    }
}

/// Four times the squared distance between rectangle centres.
///
/// Doubling avoids half-pixel truncation on odd sizes, and `i128` keeps the
/// square from overflowing when coordinates sit near opposite `i32` limits.
pub(super) fn centre_distance_sq(a: Rect64, b: Rect64) -> i128 {
    let dx = i128::from((2 * a.x + a.w) - (2 * b.x + b.w));
    let dy = i128::from((2 * a.y + a.h) - (2 * b.y + b.h));
    dx * dx + dy * dy
}

pub(super) fn saturate_i32(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}
