//! A region source: a rectangle of one output, streamed on its own.
//!
//! The portal has no region source type, so a region is offered as part of
//! the monitor type: a chooser answers with a `region` selection naming an
//! offered output and a rectangle on it (see `chooser::protocol`). The stream
//! then carries only that rectangle. Its size follows the output's scale, so
//! a scale change renegotiates the stream like a window resize does.
//!
//! The rectangle is kept in logical pixels relative to the output's top-left
//! corner, the space slurp and wlr-screencopy regions use. Each frame turns
//! it into buffer pixels against the output as it is then
//! (`capture::output_capture_rect`), and the capture core crops its readback
//! to that.

/// Longest region edge accepted, in logical pixels.
pub(crate) const MAX_REGION_EDGE: i32 = 32_768;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct CastRegion {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: i32,
    pub(crate) height: i32,
}

impl CastRegion {
    /// A region with both edges between 1 and [`MAX_REGION_EDGE`] and its
    /// corner within that distance of the output origin.
    pub(crate) fn new(x: i64, y: i64, width: i64, height: i64) -> Option<Self> {
        let edge = 1..=i64::from(MAX_REGION_EDGE);
        let corner = -i64::from(MAX_REGION_EDGE)..=i64::from(MAX_REGION_EDGE);
        if !edge.contains(&width)
            || !edge.contains(&height)
            || !corner.contains(&x)
            || !corner.contains(&y)
        {
            return None;
        }
        Some(Self {
            x: i32::try_from(x).ok()?,
            y: i32::try_from(y).ok()?,
            width: i32::try_from(width).ok()?,
            height: i32::try_from(height).ok()?,
        })
    }

    /// The part of this region inside an output of `logical` size, or
    /// `None` when they do not overlap.
    pub(crate) fn clamp_to(self, logical: (i32, i32)) -> Option<Self> {
        let left = self.x.max(0);
        let top = self.y.max(0);
        let right = self.x.saturating_add(self.width).min(logical.0);
        let bottom = self.y.saturating_add(self.height).min(logical.1);
        (right > left && bottom > top).then_some(Self {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        })
    }

    pub(crate) fn rect(self) -> smithay::utils::Rectangle<i32, smithay::utils::Logical> {
        smithay::utils::Rectangle::new((self.x, self.y).into(), (self.width, self.height).into())
    }

    /// `WxH+X+Y`, for logs, thread names and the stream's mapping id.
    pub(crate) fn describe(self) -> String {
        format!("{}x{}+{}+{}", self.width, self.height, self.x, self.y)
    }
}

#[cfg(test)]
#[path = "region_tests.rs"]
mod tests;
