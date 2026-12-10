//! Model-neutral window placement input for the shared renderer.
//!
//! A spatial engine owns where windows live. Rendering only needs the window,
//! its logical rectangle, the camera/view transform, and a small amount of
//! presentation policy. Classic currently produces these records from its
//! active `Space` plus bounded swim previews. Ocean will produce the same
//! records from world rectangles and per-output cameras without teaching the
//! renderer about reefs, bookmarks, or workspace ownership.

use std::time::Duration;

use smithay::{
    desktop::Window,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Physical, Point, Rectangle, Size},
};

/// Whether a placement is part of the spatial engine's authoritative scene or
/// a non-interactive preview of content owned elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlacementRole {
    Authoritative,
    Preview,
}

/// How the renderer should size a window's last committed buffer for this
/// placement when no lifecycle/layout animation already supplies a size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ContentSizing {
    Committed,
    FitPlacement,
}

/// Spatial geometry class used by renderer-side `floating_only` policies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlacementKind {
    Tiled,
    Floating,
}

/// Whether this window is composited in the ordinary desktop band or the
/// fullscreen band above Top/Overlay layer-shell surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlacementStack {
    Normal,
    Fullscreen,
}

/// How an overview card is marked. Outside the overview every placement is
/// `Plain` and keeps whatever focus decoration the window really has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum CardEmphasis {
    #[default]
    Plain,
    /// The card the keyboard or a click will pick: it wears the active
    /// border whatever the real focus is.
    Selected,
    /// The card under the pointer: a faint version of the active border.
    Hovered,
}

/// Applies a fractional camera/view translation at the final logical-pixel
/// boundary. Shared by compositor-owned chrome which follows a placement but
/// does not consume the full window animation sample.
pub(crate) fn translated_rect(
    mut rect: Rectangle<i32, Logical>,
    view_offset: Point<f64, Logical>,
) -> Rectangle<i32, Logical> {
    rect.loc += Point::from((view_offset.x.round() as i32, view_offset.y.round() as i32));
    rect
}

/// Maps `rect` through a uniform scale about `origin` (`origin + p * scale`),
/// rounding each edge once. Adjacent rectangles keep sharing their edge, so
/// scaled tiles never open a one pixel seam.
pub(crate) fn scaled_rect(
    rect: Rectangle<i32, Logical>,
    scale: f64,
    origin: Point<f64, Logical>,
) -> Rectangle<i32, Logical> {
    let edge = |from: i32, shift: f64| (shift + f64::from(from) * scale).round() as i32;
    let left = edge(rect.loc.x, origin.x);
    let top = edge(rect.loc.y, origin.y);
    let right = edge(rect.loc.x + rect.size.w, origin.x);
    let bottom = edge(rect.loc.y + rect.size.h, origin.y);
    Rectangle::new(
        Point::from((left, top)),
        Size::from(((right - left).max(1), (bottom - top).max(1))),
    )
}

/// One window positioned in an output's model-neutral render scene.
///
/// `rect` remains in global logical coordinates, matching Smithay `Space` and
/// TideWM's decoration helpers. `view_offset` is render-only and may contain a
/// fractional camera translation. Keeping the transform separate avoids
/// rounding until the existing visual-sample aggregation point.
#[derive(Clone)]
pub(crate) struct PlacedWindow {
    pub(crate) window: Window,
    pub(crate) rect: Rectangle<i32, Logical>,
    pub(crate) view_offset: Point<f64, Logical>,
    /// View pixels per model pixel. Ocean uses this to invert pointer input
    /// after producing an already camera-transformed rectangle.
    pub(crate) view_scale: f64,
    pub(crate) role: PlacementRole,
    pub(crate) content_sizing: ContentSizing,
    pub(crate) kind: PlacementKind,
    pub(crate) stack: PlacementStack,
    /// Smallest gap between frame callbacks sent to this window while this
    /// placement is on screen. `None` answers every frame, as always.
    pub(crate) frame_throttle: Option<Duration>,
    /// Factor applied to border width, corner radii and shadow geometry, so
    /// decoration shrinks with a scaled placement instead of staying at full
    /// size around a small window. `1.0` leaves decoration untouched.
    pub(crate) decoration_scale: f64,
    /// Whether open, move and physics animations offset this placement.
    /// Those offsets are in real pixels, so a scaled placement turns them off.
    pub(crate) animate_lifecycle: bool,
    /// Overview marking. `Some` also means the real keyboard focus no longer
    /// decides this window's border: the overview does.
    pub(crate) emphasis: Option<CardEmphasis>,
    /// Logical rectangle, in global coordinates, that the window and its
    /// border and shadow are all cropped to. `None` draws them whole. The
    /// window keeps the rounding it would have uncropped, except on the
    /// sides the region cuts (see `overview::crop::Cut`).
    pub(crate) clip: Option<Rectangle<i32, Logical>>,
    /// Size of the Classic tile this window was configured to. Classic
    /// ignores client minimum sizes, so a client may draw larger than its
    /// tile; the excess is cut off and the border, rounding and shadow
    /// follow the tile (sway's convention). Popups stay whole. `None`
    /// leaves the window whole.
    pub(crate) tile: Option<Size<i32, Logical>>,
    /// Draw the overview's pin mark on this window's card.
    pub(crate) pin_mark: bool,
    /// The window is parked in the Depth Deck. Only the overview draws such
    /// a window, as a dimmed card in the trailing slot of its workspace's row.
    pub(crate) parked: bool,
    /// How dark the window is drawn, `0` to `1`: its opacity falls by this
    /// much over a black backing of the same shape.
    pub(crate) dim: f32,
    /// How much of the placement is drawn at all, `0` to `1`: window, border,
    /// shadow and the dim's backing all scale by it. An overview card with no
    /// place on the real desktop fades with the zoom through this.
    pub(crate) fade: f32,
}

impl PlacedWindow {
    pub(crate) fn authoritative(window: Window, rect: Rectangle<i32, Logical>) -> Self {
        Self {
            window,
            rect,
            view_offset: Point::from((0.0, 0.0)),
            view_scale: 1.0,
            role: PlacementRole::Authoritative,
            content_sizing: ContentSizing::Committed,
            kind: PlacementKind::Tiled,
            stack: PlacementStack::Normal,
            frame_throttle: None,
            decoration_scale: 1.0,
            animate_lifecycle: true,
            emphasis: None,
            clip: None,
            tile: None,
            pin_mark: false,
            parked: false,
            dim: 0.0,
            fade: 1.0,
        }
    }

    pub(crate) fn preview(window: Window, rect: Rectangle<i32, Logical>) -> Self {
        Self {
            window,
            rect,
            view_offset: Point::from((0.0, 0.0)),
            view_scale: 1.0,
            role: PlacementRole::Preview,
            content_sizing: ContentSizing::FitPlacement,
            kind: PlacementKind::Tiled,
            stack: PlacementStack::Normal,
            frame_throttle: None,
            decoration_scale: 1.0,
            animate_lifecycle: true,
            emphasis: None,
            clip: None,
            tile: None,
            pin_mark: false,
            parked: false,
            dim: 0.0,
            fade: 1.0,
        }
    }

    pub(crate) fn with_view_offset(mut self, view_offset: Point<f64, Logical>) -> Self {
        self.view_offset = view_offset;
        self
    }

    pub(crate) fn with_view_scale(mut self, view_scale: f64) -> Self {
        self.view_scale = view_scale.max(0.05);
        self
    }

    pub(crate) fn fit_content_to_placement(mut self) -> Self {
        self.content_sizing = ContentSizing::FitPlacement;
        self
    }

    pub(crate) fn with_kind(mut self, kind: PlacementKind) -> Self {
        self.kind = kind;
        self
    }

    pub(crate) fn with_stack(mut self, stack: PlacementStack) -> Self {
        self.stack = stack;
        self
    }

    pub(crate) fn with_frame_throttle(mut self, throttle: Option<Duration>) -> Self {
        self.frame_throttle = throttle;
        self
    }

    pub(crate) fn without_lifecycle_animation(mut self) -> Self {
        self.animate_lifecycle = false;
        self
    }

    /// Maps this placement through a uniform scale about `origin`: a model
    /// point `p` lands on `origin + p * scale`. Each edge is rounded once, so
    /// tiles that shared an edge before still share it, at any scale. The
    /// view scale and the decoration scale follow, which keeps borders,
    /// radii and shadows in proportion with the window.
    pub(crate) fn transformed(mut self, scale: f64, origin: Point<f64, Logical>) -> Self {
        self.rect = scaled_rect(self.rect, scale, origin);
        self.view_offset = Point::from((self.view_offset.x * scale, self.view_offset.y * scale));
        self.view_scale = (self.view_scale * scale).max(0.05);
        self.decoration_scale = (self.decoration_scale * scale).clamp(0.01, 16.0);
        self
    }

    pub(crate) fn with_emphasis(mut self, emphasis: CardEmphasis) -> Self {
        self.emphasis = Some(emphasis);
        self
    }

    pub(crate) fn with_pin_mark(mut self, pin_mark: bool) -> Self {
        self.pin_mark = pin_mark;
        self
    }

    pub(crate) fn with_parked(mut self, parked: bool) -> Self {
        self.parked = parked;
        self
    }

    pub(crate) fn with_dim(mut self, dim: f32) -> Self {
        self.dim = dim.clamp(0.0, 1.0);
        self
    }

    pub(crate) fn with_fade(mut self, fade: f32) -> Self {
        self.fade = fade.clamp(0.0, 1.0);
        self
    }

    pub(crate) fn with_clip(mut self, clip: Option<Rectangle<i32, Logical>>) -> Self {
        self.clip = clip;
        self
    }

    pub(crate) fn with_tile(mut self, tile: Option<Size<i32, Logical>>) -> Self {
        self.tile = tile;
        self
    }

    /// The size the window is shown at. `animated` is the size an animation
    /// scales its content to (a visual sample's size), shown whole and
    /// rounded the way the sample rounds it. Otherwise the committed buffer
    /// is shown, cut to the tile on any axis where it is larger.
    pub(crate) fn frame_size(&self, animated: Option<Size<f64, Logical>>) -> Size<i32, Logical> {
        let drawn = self.window.geometry().size;
        match (animated, self.tile) {
            (Some(size), _) => Size::from((
                size.w.round().max(1.0) as i32,
                size.h.round().max(1.0) as i32,
            )),
            (None, Some(tile)) => {
                Size::from((drawn.w.min(tile.w.max(1)), drawn.h.min(tile.h.max(1))))
            }
            (None, None) => drawn,
        }
    }

    /// The output-local physical rectangle the window's own surfaces are
    /// cropped to when its tile cuts them, `None` when nothing is cut.
    /// `origin` is the output-local logical point the window geometry is
    /// drawn at; `animated` is as for `frame_size`.
    pub(crate) fn tile_crop(
        &self,
        animated: Option<Size<f64, Logical>>,
        origin: Point<i32, Logical>,
        output_scale: f64,
    ) -> Option<Rectangle<i32, Physical>> {
        let frame = self.frame_size(animated);
        (animated.is_none() && frame != self.window.geometry().size)
            .then(|| Rectangle::new(origin, frame).to_physical_precise_round(output_scale))
    }

    /// The sides of this placement that its clip region cuts off.
    pub(crate) fn cut(&self) -> crate::tide_core::overview::crop::Cut {
        self.clip
            .map(|region| crate::tide_core::overview::crop::Cut::of(self.rect, region))
            .unwrap_or_default()
    }

    pub(crate) fn surface(&self) -> Option<&WlSurface> {
        self.window.toplevel().map(|toplevel| toplevel.wl_surface())
    }

    pub(crate) fn replacement_eligible(&self) -> bool {
        self.role == PlacementRole::Authoritative
    }

    pub(crate) fn fits_content_to_placement(&self) -> bool {
        self.content_sizing == ContentSizing::FitPlacement
    }

    pub(crate) fn is_floating(&self) -> bool {
        self.kind == PlacementKind::Floating
    }

    pub(crate) fn is_fullscreen(&self) -> bool {
        self.stack == PlacementStack::Fullscreen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translated_rect_rounds_the_shared_view_transform_once() {
        let rect = Rectangle::new(Point::from((20, 30)), Size::from((400, 250)));
        assert_eq!(
            translated_rect(rect, Point::from((10.6, -4.6))),
            Rectangle::new(Point::from((31, 25)), Size::from((400, 250)))
        );
    }

    #[test]
    fn zero_view_transform_preserves_the_spatial_rect() {
        let rect = Rectangle::new(Point::from((-20, 5)), Size::from((80, 60)));
        assert_eq!(translated_rect(rect, Point::from((0.0, 0.0))), rect);
    }

    #[test]
    fn scaled_tiles_keep_sharing_their_edges_at_fractional_scales() {
        // Two tiles that touch at x = 333 and no gap between them.
        let left = Rectangle::new(Point::from((0, 0)), Size::from((333, 200)));
        let right = Rectangle::new(Point::from((333, 0)), Size::from((667, 200)));
        for scale in [0.5, 0.375, 0.3, 1.0 / 3.0, 0.625, 0.7] {
            let origin = Point::from((13.4, 7.7));
            let a = scaled_rect(left, scale, origin);
            let b = scaled_rect(right, scale, origin);
            assert_eq!(a.loc.x + a.size.w, b.loc.x, "seam at scale {scale}");
        }
    }

    #[test]
    fn scaled_rect_at_unit_scale_is_the_identity() {
        let rect = Rectangle::new(Point::from((-20, 5)), Size::from((81, 63)));
        assert_eq!(scaled_rect(rect, 1.0, Point::from((0.0, 0.0))), rect);
    }

    #[test]
    fn scaled_rect_never_collapses_below_one_pixel() {
        let rect = Rectangle::new(Point::from((10, 10)), Size::from((2, 2)));
        let scaled = scaled_rect(rect, 0.1, Point::from((0.0, 0.0)));
        assert!(scaled.size.w >= 1 && scaled.size.h >= 1);
    }
}
