//! Pure camera geometry for Ocean: framing rects and scrolling them into view.

use smithay::utils::{Logical, Rectangle, Size};

use super::{OceanCamera, OceanPoint};

/// How tightly [`frame_rect`] frames: screen-pixel padding around the rect
/// and the zoom range it may pick. Callers cap `max_zoom` at 1.0 so framing
/// shrinks to fit but never magnifies a small window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Framing {
    pub padding: f64,
    pub min_zoom: f64,
    pub max_zoom: f64,
}

/// How much of a world rect is on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Full,
    Partial,
    Hidden,
}

/// Smallest rect holding every rect in `rects`, or `None` for no rects.
pub fn union_rects(
    rects: impl IntoIterator<Item = Rectangle<i32, Logical>>,
) -> Option<Rectangle<i32, Logical>> {
    rects.into_iter().reduce(|a, b| {
        let left = a.loc.x.min(b.loc.x);
        let top = a.loc.y.min(b.loc.y);
        let right = (a.loc.x + a.size.w).max(b.loc.x + b.size.w);
        let bottom = (a.loc.y + a.size.h).max(b.loc.y + b.size.h);
        Rectangle::new((left, top).into(), (right - left, bottom - top).into())
    })
}

/// The camera that shows all of `rect`, centred, with `framing.padding`
/// screen pixels around it, at the largest zoom that fits.
pub fn frame_rect(
    viewport: Size<i32, Logical>,
    rect: Rectangle<i32, Logical>,
    framing: Framing,
) -> OceanCamera {
    let (min, max) = if framing.min_zoom <= framing.max_zoom {
        (framing.min_zoom, framing.max_zoom)
    } else {
        (framing.max_zoom, framing.min_zoom)
    };
    let usable_w = (viewport.w as f64 - 2.0 * framing.padding).max(1.0);
    let usable_h = (viewport.h as f64 - 2.0 * framing.padding).max(1.0);
    let fit_w = usable_w / (rect.size.w.max(1) as f64);
    let fit_h = usable_h / (rect.size.h.max(1) as f64);
    let zoom = fit_w.min(fit_h).clamp(min, max);
    let center_x = rect.loc.x as f64 + rect.size.w as f64 / 2.0;
    let center_y = rect.loc.y as f64 + rect.size.h as f64 / 2.0;
    OceanCamera {
        origin: OceanPoint {
            x: center_x - viewport.w as f64 / (2.0 * zoom),
            y: center_y - viewport.h as f64 / (2.0 * zoom),
        },
        zoom,
    }
}

/// Which part of `rect` (world) is inside the viewport under `camera`.
pub fn visibility(
    viewport: Size<i32, Logical>,
    camera: OceanCamera,
    rect: Rectangle<i32, Logical>,
) -> Visibility {
    let view_w = viewport.w as f64 / camera.zoom;
    let view_h = viewport.h as f64 / camera.zoom;
    let left = rect.loc.x as f64;
    let top = rect.loc.y as f64;
    let right = left + rect.size.w as f64;
    let bottom = top + rect.size.h as f64;
    let (view_left, view_top) = (camera.origin.x, camera.origin.y);
    let (view_right, view_bottom) = (view_left + view_w, view_top + view_h);
    if right <= view_left || left >= view_right || bottom <= view_top || top >= view_bottom {
        Visibility::Hidden
    } else if left >= view_left && right <= view_right && top >= view_top && bottom <= view_bottom {
        Visibility::Full
    } else {
        Visibility::Partial
    }
}

/// The camera origin that brings `rect` into view with `margin` screen
/// pixels to spare, moving as little as possible; `None` when it is already
/// inside the margin. A rect that is entirely off screen, or bigger than the
/// view on an axis, is centred on that axis instead.
pub fn scroll_into_view(
    viewport: Size<i32, Logical>,
    camera: OceanCamera,
    rect: Rectangle<i32, Logical>,
    margin: f64,
) -> Option<OceanPoint> {
    let margin = (margin / camera.zoom).max(0.0);
    let hidden = visibility(viewport, camera, rect) == Visibility::Hidden;
    let axis = |origin: f64, view: f64, start: f64, size: f64| -> f64 {
        let end = start + size;
        if hidden || size + 2.0 * margin > view {
            start + size / 2.0 - view / 2.0
        } else if start < origin + margin {
            start - margin
        } else if end > origin + view - margin {
            end + margin - view
        } else {
            origin
        }
    };
    let origin = OceanPoint {
        x: axis(
            camera.origin.x,
            viewport.w as f64 / camera.zoom,
            rect.loc.x as f64,
            rect.size.w as f64,
        ),
        y: axis(
            camera.origin.y,
            viewport.h as f64 / camera.zoom,
            rect.loc.y as f64,
            rect.size.h as f64,
        ),
    };
    ((origin.x - camera.origin.x).abs() > 1e-6 || (origin.y - camera.origin.y).abs() > 1e-6)
        .then_some(origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> Size<i32, Logical> {
        (1000, 800).into()
    }

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    fn at(x: f64, y: f64, zoom: f64) -> OceanCamera {
        OceanCamera {
            origin: OceanPoint { x, y },
            zoom,
        }
    }

    const FRAMING: Framing = Framing {
        padding: 50.0,
        min_zoom: 0.1,
        max_zoom: 1.0,
    };

    #[test]
    fn frame_rect_fits_and_centres_the_rect() {
        // 3000x1000 world px in a 1000x800 view with 50 px padding: width
        // limits, zoom 900/3000 = 0.3, and the rect centre sits mid-screen.
        let camera = frame_rect(view(), rect(100, 200, 3000, 1000), FRAMING);
        assert!((camera.zoom - 0.3).abs() < 1e-9);
        let centre_x = camera.origin.x + 500.0 / camera.zoom;
        let centre_y = camera.origin.y + 400.0 / camera.zoom;
        assert!((centre_x - 1600.0).abs() < 1e-6 && (centre_y - 700.0).abs() < 1e-6);
    }

    #[test]
    fn frame_rect_never_magnifies_past_the_cap_or_below_the_floor() {
        let small = frame_rect(view(), rect(0, 0, 100, 100), FRAMING);
        assert_eq!(small.zoom, 1.0);
        let huge = frame_rect(view(), rect(0, 0, 100_000, 100_000), FRAMING);
        assert_eq!(huge.zoom, 0.1);
        let empty = frame_rect(view(), rect(5, 5, 0, 0), FRAMING);
        assert_eq!(empty.zoom, 1.0);
    }

    #[test]
    fn union_covers_every_rect() {
        let all = union_rects([
            rect(0, 0, 10, 10),
            rect(-50, 20, 10, 10),
            rect(90, -5, 20, 20),
        ]);
        assert_eq!(all, Some(rect(-50, -5, 160, 35)));
        assert_eq!(union_rects(std::iter::empty()), None);
    }

    #[test]
    fn visibility_tells_full_partial_hidden() {
        let camera = at(0.0, 0.0, 1.0);
        assert_eq!(
            visibility(view(), camera, rect(100, 100, 200, 200)),
            Visibility::Full
        );
        assert_eq!(
            visibility(view(), camera, rect(900, 100, 200, 200)),
            Visibility::Partial
        );
        assert_eq!(
            visibility(view(), camera, rect(1000, 0, 100, 100)),
            Visibility::Hidden
        );
        // Zoomed out the same rect shows more of the world.
        assert_eq!(
            visibility(view(), at(0.0, 0.0, 0.5), rect(900, 100, 200, 200)),
            Visibility::Full
        );
    }

    #[test]
    fn a_fully_visible_rect_does_not_move_the_camera() {
        assert_eq!(
            scroll_into_view(view(), at(0.0, 0.0, 1.0), rect(100, 100, 200, 200), 0.0),
            None
        );
        assert_eq!(
            scroll_into_view(view(), at(0.0, 0.0, 1.0), rect(100, 100, 200, 200), 24.0),
            None
        );
    }

    #[test]
    fn a_partly_visible_rect_scrolls_just_enough() {
        // Sticks out 100 px on the right: move right by 100 plus the margin.
        let origin =
            scroll_into_view(view(), at(0.0, 0.0, 1.0), rect(900, 100, 200, 200), 20.0).unwrap();
        assert!((origin.x - 120.0).abs() < 1e-9 && origin.y == 0.0);
        // Sticks out on the top-left: move left and up only.
        let origin =
            scroll_into_view(view(), at(0.0, 0.0, 1.0), rect(-80, -30, 200, 200), 0.0).unwrap();
        assert!((origin.x + 80.0).abs() < 1e-9 && (origin.y + 30.0).abs() < 1e-9);
    }

    #[test]
    fn a_hidden_rect_is_centred_and_an_oversized_one_too() {
        let origin =
            scroll_into_view(view(), at(0.0, 0.0, 1.0), rect(3000, 2000, 200, 200), 0.0).unwrap();
        assert!((origin.x - (3100.0 - 500.0)).abs() < 1e-9);
        assert!((origin.y - (2100.0 - 400.0)).abs() < 1e-9);
        // Wider than the view and partly visible: centred on x, y untouched.
        let origin =
            scroll_into_view(view(), at(0.0, 0.0, 1.0), rect(-100, 100, 1500, 200), 0.0).unwrap();
        assert!((origin.x - (650.0 - 500.0)).abs() < 1e-9 && origin.y == 0.0);
    }
}
