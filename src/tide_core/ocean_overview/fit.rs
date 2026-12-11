//! Camera views for the Ocean overview, pure: the zoom and origin that show
//! every window, and the ones that frame a single window.

use smithay::utils::{Logical, Rectangle, Size};

use crate::ocean::{OceanCamera, OceanPoint};

/// The smallest zoom a view is ever given. The renderer clamps to the same.
pub(crate) const FLOOR_ZOOM: f64 = 0.05;
/// However large `padding` is, this share of each viewport side stays for
/// the windows.
const MIN_SHARE: f64 = 0.2;

/// The smallest rectangle holding all of `rects`, in world units. Done in
/// `f64` so windows far out in the world cannot overflow.
fn bounds(rects: &[Rectangle<i32, Logical>]) -> Option<(f64, f64, f64, f64)> {
    rects.iter().fold(None, |acc, rect| {
        let (left, top) = (f64::from(rect.loc.x), f64::from(rect.loc.y));
        let (right, bottom) = (left + f64::from(rect.size.w), top + f64::from(rect.size.h));
        Some(match acc {
            None => (left, top, right, bottom),
            Some((l, t, r, b)) => (l.min(left), t.min(top), r.max(right), b.max(bottom)),
        })
    })
}

/// The view at `zoom` with `(left, top, right, bottom)` in the middle.
fn centred(
    (left, top, right, bottom): (f64, f64, f64, f64),
    viewport: Size<i32, Logical>,
    zoom: f64,
) -> OceanCamera {
    let (vw, vh) = (f64::from(viewport.w.max(1)), f64::from(viewport.h.max(1)));
    let (cx, cy) = ((left + right) / 2.0, (top + bottom) / 2.0);
    OceanCamera {
        origin: OceanPoint {
            x: cx - vw / zoom / 2.0,
            y: cy - vh / zoom / 2.0,
        },
        zoom,
    }
}

/// The largest zoom at which `(left, top, right, bottom)` fits inside the
/// viewport less `padding` on every side.
fn fitting_zoom(
    (left, top, right, bottom): (f64, f64, f64, f64),
    viewport: Size<i32, Logical>,
    padding: f64,
) -> f64 {
    let (vw, vh) = (f64::from(viewport.w.max(1)), f64::from(viewport.h.max(1)));
    let padding = padding.max(0.0);
    let room_w = (vw - padding * 2.0).max(vw * MIN_SHARE);
    let room_h = (vh - padding * 2.0).max(vh * MIN_SHARE);
    let (width, height) = ((right - left).max(1.0), (bottom - top).max(1.0));
    (room_w / width).min(room_h / height)
}

/// The view that fits every rectangle in `rects`, or `None` when there are
/// none. It only ever zooms out: the zoom is capped at `zoom_cap`, the zoom
/// the camera had.
pub(crate) fn fit_all(
    rects: &[Rectangle<i32, Logical>],
    viewport: Size<i32, Logical>,
    padding: f64,
    zoom_cap: f64,
) -> Option<OceanCamera> {
    let bounds = bounds(rects)?;
    let zoom = fitting_zoom(bounds, viewport, padding)
        .min(zoom_cap)
        .max(FLOOR_ZOOM);
    Some(centred(bounds, viewport, zoom))
}

/// The view that centres `rect` at `zoom`, zooming out only as far as the
/// window needs to fit, and no further than `min_zoom` unless the window is
/// larger than that allows.
pub(crate) fn frame(
    rect: Rectangle<i32, Logical>,
    viewport: Size<i32, Logical>,
    padding: f64,
    zoom: f64,
    min_zoom: f64,
) -> OceanCamera {
    let bounds = bounds(&[rect]).unwrap_or_default();
    // Never below the configured minimum: better to show part of a huge
    // window at the smallest allowed zoom than a window too small to read.
    let zoom = fitting_zoom(bounds, viewport, padding)
        .min(zoom)
        .max(min_zoom)
        .max(FLOOR_ZOOM);
    centred(bounds, viewport, zoom)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::utils::Point;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new(Point::from((x, y)), Size::from((w, h)))
    }

    fn viewport() -> Size<i32, Logical> {
        Size::from((1000, 600))
    }

    /// Where a world point lands on screen under `view`.
    fn on_screen(view: OceanCamera, x: f64, y: f64) -> (f64, f64) {
        (
            (x - view.origin.x) * view.zoom,
            (y - view.origin.y) * view.zoom,
        )
    }

    #[test]
    fn nothing_to_fit_gives_no_view() {
        assert!(fit_all(&[], viewport(), 50.0, 1.0).is_none());
    }

    #[test]
    fn every_window_ends_up_inside_the_padding() {
        let rects = [rect(-3000, -500, 800, 600), rect(2000, 1500, 900, 700)];
        let view = fit_all(&rects, viewport(), 50.0, 1.0).unwrap();
        assert!(view.zoom < 1.0);
        for r in rects {
            let (l, t) = on_screen(view, f64::from(r.loc.x), f64::from(r.loc.y));
            let (rr, b) = on_screen(
                view,
                f64::from(r.loc.x + r.size.w),
                f64::from(r.loc.y + r.size.h),
            );
            assert!(l >= 49.9 && t >= 49.9, "{l} {t}");
            assert!(rr <= 950.1 && b <= 550.1, "{rr} {b}");
        }
    }

    #[test]
    fn the_windows_are_centred_and_the_tight_axis_touches_the_padding() {
        let view = fit_all(&[rect(0, 0, 4000, 100)], viewport(), 50.0, 1.0).unwrap();
        // 900 px of room for 4000 of width.
        assert!((view.zoom - 0.225).abs() < 1e-9);
        let (left, y) = on_screen(view, 0.0, 50.0);
        assert!((left - 50.0).abs() < 1e-9);
        assert!((y - 300.0).abs() < 1e-9, "vertically centred, got {y}");
    }

    #[test]
    fn it_never_zooms_in_past_the_cap() {
        let view = fit_all(&[rect(0, 0, 100, 100)], viewport(), 50.0, 0.6).unwrap();
        assert_eq!(view.zoom, 0.6);
        let (cx, cy) = on_screen(view, 50.0, 50.0);
        assert!((cx - 500.0).abs() < 1e-9 && (cy - 300.0).abs() < 1e-9);
    }

    #[test]
    fn a_huge_world_stops_at_the_floor_and_odd_input_stays_finite() {
        let view = fit_all(
            &[
                rect(i32::MIN, i32::MIN, 10, 10),
                rect(i32::MAX - 10, 0, 10, 10),
            ],
            viewport(),
            50.0,
            1.0,
        )
        .unwrap();
        assert_eq!(view.zoom, FLOOR_ZOOM);
        assert!(view.origin.x.is_finite() && view.origin.y.is_finite());
        // Padding larger than the viewport still leaves room.
        let view = fit_all(&[rect(0, 0, 500, 500)], viewport(), 9_999.0, 1.0).unwrap();
        assert!(view.zoom > 0.0 && view.zoom.is_finite());
        // A degenerate viewport does not divide by zero.
        let view = fit_all(&[rect(0, 0, 5, 5)], Size::from((0, 0)), 0.0, 1.0).unwrap();
        assert!(view.zoom.is_finite() && view.origin.x.is_finite());
    }

    #[test]
    fn framing_keeps_the_zoom_when_the_window_fits() {
        let view = frame(rect(100, 100, 400, 300), viewport(), 50.0, 0.8, 0.25);
        assert_eq!(view.zoom, 0.8);
        let (cx, cy) = on_screen(view, 300.0, 250.0);
        assert!((cx - 500.0).abs() < 1e-9 && (cy - 300.0).abs() < 1e-9);
    }

    #[test]
    fn framing_zooms_out_to_a_window_larger_than_the_screen() {
        let view = frame(rect(0, 0, 3000, 1000), viewport(), 50.0, 1.0, 0.25);
        assert!((view.zoom - 0.3).abs() < 1e-9);
        let huge = frame(rect(0, 0, 20_000, 10_000), viewport(), 50.0, 1.0, 0.25);
        assert_eq!(huge.zoom, 0.25, "never below the configured minimum");
    }
}
