//! The picker's drawn glyphs, on the mockup's 16-unit grid: the close X in
//! the header, the plus on the virtual screen button and the corner marks
//! on the region button. Everything else that looks like an icon is the
//! application's own.

use super::{
    geometry::Rect,
    paint::{Canvas, Rgba},
};

/// Stroke width in grid units, as in the mockup's SVGs.
const STROKE: f32 = 1.6;

/// Maps 16-unit coordinates into the logical box `rect`.
fn at(rect: Rect, x: f32, y: f32) -> (f32, f32) {
    let unit = rect.w.min(rect.h) as f32 / 16.0;
    (rect.x as f32 + x * unit, rect.y as f32 + y * unit)
}

fn stroke(rect: Rect) -> f32 {
    STROKE * rect.w.min(rect.h) as f32 / 16.0
}

pub(crate) fn close(canvas: &mut Canvas, rect: Rect, color: Rgba) {
    let width = stroke(rect);
    canvas.line(at(rect, 3.5, 3.5), at(rect, 12.5, 12.5), width, color);
    canvas.line(at(rect, 12.5, 3.5), at(rect, 3.5, 12.5), width, color);
}

pub(crate) fn plus(canvas: &mut Canvas, rect: Rect, color: Rgba) {
    let width = stroke(rect);
    canvas.line(at(rect, 8.0, 3.0), at(rect, 8.0, 13.0), width, color);
    canvas.line(at(rect, 3.0, 8.0), at(rect, 13.0, 8.0), width, color);
}

/// Four corner marks around an empty middle: a part of the screen.
pub(crate) fn region(canvas: &mut Canvas, rect: Rect, color: Rgba) {
    let width = stroke(rect);
    for (x, y, dx, dy) in [
        (2.5, 2.5, 1.0, 1.0),
        (13.5, 2.5, -1.0, 1.0),
        (2.5, 13.5, 1.0, -1.0),
        (13.5, 13.5, -1.0, -1.0),
    ] {
        canvas.line(at(rect, x, y), at(rect, x + dx * 4.0, y), width, color);
        canvas.line(at(rect, x, y), at(rect, x, y + dy * 4.0), width, color);
    }
}
