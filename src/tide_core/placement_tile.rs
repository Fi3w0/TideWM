//! How a Classic window's committed buffer meets its tile.

use smithay::utils::{Logical, Physical, Point, Rectangle, Size};

use super::PlacedWindow;

/// How a Classic window's buffer meets its tile (`PlacedWindow::tile_fit`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TileFit {
    /// The size shown in the output, after any cut and animation scale.
    pub(crate) frame: Size<i32, Logical>,
    /// Content scale per axis; 1 on a cut axis.
    pub(crate) scale: (f64, f64),
    /// The part of the buffer shown, before the scale.
    pub(crate) source: Size<i32, Logical>,
    /// The axes (width, height) on which the tile cuts the buffer.
    pub(crate) cut: (bool, bool),
}

impl PlacedWindow {
    pub(crate) fn with_tile(mut self, tile: Option<Size<i32, Logical>>) -> Self {
        self.tile = tile;
        self
    }

    /// How the committed buffer meets the tile, during an animation or not.
    /// `animated` is the size an animation moves the window to (a visual
    /// sample's size). On an axis where the buffer is larger than the tile
    /// the content is never rescaled: it is cut, to the tile at rest and to
    /// the animated size while that is smaller. On every other axis the
    /// content is scaled to the animated size, as it is for any window.
    pub(crate) fn tile_fit(&self, animated: Option<Size<f64, Logical>>) -> TileFit {
        let drawn = self.window.geometry().size;
        let tile = self.tile.filter(|tile| tile.w > 0 && tile.h > 0);
        let axis = |drawn: i32, tile: Option<i32>, animated: Option<f64>| {
            let animated = animated.map(|size| size.round().max(1.0) as i32);
            match (tile, animated) {
                (Some(tile), animated) if drawn > tile => {
                    (animated.map_or(tile, |size| size.min(drawn)), 1.0, true)
                }
                (_, Some(size)) => (size, f64::from(size) / f64::from(drawn.max(1)), false),
                (_, None) => (drawn, 1.0, false),
            }
        };
        let (w, scale_w, cut_w) = axis(drawn.w, tile.map(|t| t.w), animated.map(|s| s.w));
        let (h, scale_h, cut_h) = axis(drawn.h, tile.map(|t| t.h), animated.map(|s| s.h));
        TileFit {
            frame: Size::from((w, h)),
            scale: (scale_w, scale_h),
            source: Size::from((
                if cut_w { w } else { drawn.w },
                if cut_h { h } else { drawn.h },
            )),
            cut: (cut_w, cut_h),
        }
    }

    /// The size the window is shown at.
    pub(crate) fn frame_size(&self, animated: Option<Size<f64, Logical>>) -> Size<i32, Logical> {
        self.tile_fit(animated).frame
    }

    /// The output-local physical rectangle the window's own surfaces are
    /// cropped to when its tile cuts them, `None` when nothing is cut.
    /// `origin` is the output-local logical point the window geometry is
    /// drawn at; `animated` is as for `tile_fit`. Only a cut axis is
    /// bounded, so a window that fits on the other axis keeps its shadow
    /// and margins there.
    pub(crate) fn tile_crop(
        &self,
        animated: Option<Size<f64, Logical>>,
        origin: Point<i32, Logical>,
        output_scale: f64,
    ) -> Option<Rectangle<i32, Physical>> {
        const UNBOUNDED: i32 = 1 << 20;
        let fit = self.tile_fit(animated);
        if !fit.cut.0 && !fit.cut.1 {
            return None;
        }
        let (x, w) = if fit.cut.0 {
            (origin.x, fit.frame.w)
        } else {
            (origin.x - UNBOUNDED, 2 * UNBOUNDED)
        };
        let (y, h) = if fit.cut.1 {
            (origin.y, fit.frame.h)
        } else {
            (origin.y - UNBOUNDED, 2 * UNBOUNDED)
        };
        Some(Rectangle::new((x, y).into(), (w, h).into()).to_physical_precise_round(output_scale))
    }

    /// Whether the tile cuts this window's buffer on either axis.
    pub(crate) fn is_clipped(&self) -> bool {
        let fit = self.tile_fit(None);
        fit.cut.0 || fit.cut.1
    }
}
