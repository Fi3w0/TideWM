//! The region drag behind `pick-region` and the screencast picker's Region
//! card: who asked, and the rectangle being dragged.
//!
//! A left press starts the drag on the output under the pointer, motion
//! stretches it, and the release (or Enter) accepts it, the way slurp and
//! KDE Spectacle work. A finger or a pen's tip drags the same way: down
//! starts, motion stretches, up accepts, and a tap without motion is not a
//! region. The rectangle never leaves the output where the drag
//! started: the far corner is clamped to that output. Escape and any other
//! button cancel. Nothing here touches the compositor or draws, so the
//! geometry is testable on its own; `state::region_pick` drives it and
//! `visual::region_pick` draws it.

use std::os::unix::net::UnixStream;

use smithay::{
    backend::input::TouchSlot,
    reexports::calloop::RegistrationToken,
    utils::{Logical, Point, Rectangle, Transform},
};

use crate::ipc::ConnectionLease;

/// Who asked for the region and gets the answer.
pub(crate) enum RegionRequester {
    /// A `pick-region` IPC request: one reply line on `stream`.
    Ipc {
        stream: UnixStream,
        _lease: ConnectionLease,
    },
    /// The `pick-region` action, from a keybind or `tidectl action`: nobody
    /// waits, so the answer goes out as a `region-picked` or
    /// `region-pick-cancelled` event.
    Event,
    /// The built-in screencast picker's Region card. The picker stays open
    /// underneath, hidden, and gets the region back.
    #[cfg(feature = "screencast")]
    Picker,
}

/// What holds the drag: the pointer (mouse or touchpad), one finger of a
/// touchscreen, or a pen's tip. Only that contact moves and ends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DragSource {
    Pointer,
    Touch(TouchSlot),
    Pen,
}

/// A region pick in progress.
pub(crate) struct RegionPick {
    pub(crate) requester: RegionRequester,
    /// `None` until a press, touch or pen tip goes down on an output.
    pub(crate) drag: Option<RegionDrag>,
    /// The contact that started `drag`.
    pub(crate) source: DragSource,
    /// The timeout that cancels the pick, when it has one.
    pub(crate) timer: Option<RegistrationToken>,
    /// A line the overlay shows on every output to say who asked, for a
    /// request that comes from a sandboxed app (the Screenshot portal).
    pub(crate) caption: Option<String>,
}

impl RegionPick {
    pub(crate) fn new(requester: RegionRequester, timer: Option<RegistrationToken>) -> Self {
        Self {
            requester,
            drag: None,
            source: DragSource::Pointer,
            timer,
            caption: None,
        }
    }
}

/// The scale and transform an output had when a drag began on it. The
/// picked rectangle means nothing once either changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OutputLook {
    pub(crate) scale: f64,
    pub(crate) transform: Transform,
}

/// The rectangle being dragged, in global logical coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RegionDrag {
    /// The output the drag started on, which holds the whole rectangle.
    pub(crate) output: String,
    /// That output's place in the global layout.
    pub(crate) bounds: Rectangle<i32, Logical>,
    pub(crate) anchor: Point<f64, Logical>,
    pub(crate) cursor: Point<f64, Logical>,
    /// The output's scale and transform at the start, once known.
    pub(crate) look: Option<OutputLook>,
}

/// An accepted region: `rect` is in logical pixels from the top-left
/// corner of `output`, which sits at `origin` in the global layout.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PickedRegion {
    pub(crate) output: String,
    pub(crate) origin: Point<i32, Logical>,
    pub(crate) rect: Rectangle<i32, Logical>,
    /// The output's scale and transform when the drag began.
    pub(crate) look: Option<OutputLook>,
}

impl PickedRegion {
    /// The `pick-region` reply: output-local rectangle plus its global
    /// position, which `grim -g` takes.
    pub(crate) fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "output": self.output,
            "x": self.rect.loc.x,
            "y": self.rect.loc.y,
            "width": self.rect.size.w,
            "height": self.rect.size.h,
            "layout_x": self.origin.x.saturating_add(self.rect.loc.x),
            "layout_y": self.origin.y.saturating_add(self.rect.loc.y),
        })
    }
}

/// Clamps `point` into `bounds`, edges included: a drag may end on the
/// output's right or bottom edge, which takes in the last pixel.
fn clamp_into(point: Point<f64, Logical>, bounds: Rectangle<i32, Logical>) -> Point<f64, Logical> {
    let (x0, y0) = (bounds.loc.x as f64, bounds.loc.y as f64);
    let x1 = x0 + bounds.size.w.max(0) as f64;
    let y1 = y0 + bounds.size.h.max(0) as f64;
    let x = if point.x.is_finite() { point.x } else { x0 };
    let y = if point.y.is_finite() { point.y } else { y0 };
    (x.clamp(x0, x1), y.clamp(y0, y1)).into()
}

impl RegionDrag {
    /// Starts a drag at `at` on the output `output` placed at `bounds`.
    pub(crate) fn start(
        output: String,
        bounds: Rectangle<i32, Logical>,
        at: Point<f64, Logical>,
    ) -> Self {
        let anchor = clamp_into(at, bounds);
        Self {
            output,
            bounds,
            anchor,
            cursor: anchor,
            look: None,
        }
    }

    /// Moves the far corner to `at`, kept on the drag's output.
    pub(crate) fn update(&mut self, at: Point<f64, Logical>) {
        self.cursor = clamp_into(at, self.bounds);
    }

    /// The rectangle in whole logical pixels from the output's top-left
    /// corner. Both corners round down, so a click without motion is empty.
    pub(crate) fn rect(&self) -> Rectangle<i32, Logical> {
        let local = |value: f64, origin: i32, size: i32| {
            ((value - origin as f64).floor() as i64).clamp(0, i64::from(size.max(0))) as i32
        };
        let (ax, cx) = (
            local(self.anchor.x, self.bounds.loc.x, self.bounds.size.w),
            local(self.cursor.x, self.bounds.loc.x, self.bounds.size.w),
        );
        let (ay, cy) = (
            local(self.anchor.y, self.bounds.loc.y, self.bounds.size.h),
            local(self.cursor.y, self.bounds.loc.y, self.bounds.size.h),
        );
        Rectangle::new(
            (ax.min(cx), ay.min(cy)).into(),
            ((ax - cx).abs(), (ay - cy).abs()).into(),
        )
    }

    /// The accepted region, or `None` while it is empty.
    pub(crate) fn picked(&self) -> Option<PickedRegion> {
        let rect = self.rect();
        (rect.size.w > 0 && rect.size.h > 0).then(|| PickedRegion {
            output: self.output.clone(),
            origin: self.bounds.loc,
            rect,
            look: self.look,
        })
    }
}

#[cfg(test)]
#[path = "region_pick_tests.rs"]
mod tests;
