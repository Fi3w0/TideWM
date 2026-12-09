//! The picker's line icons, drawn on a 24-unit grid like the mockup's SVGs:
//! the cast glyph in the header, the source type icons, the check mark and
//! the restore checkbox.

use super::{
    geometry::Rect,
    paint::{Canvas, Rgba},
};

/// Maps 24-unit icon coordinates into the logical box `rect`.
struct Grid {
    x: f32,
    y: f32,
    u: f32,
}

impl Grid {
    fn new(rect: Rect) -> Self {
        Self {
            x: rect.x as f32,
            y: rect.y as f32,
            u: rect.w.min(rect.h) as f32 / 24.0,
        }
    }

    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.u, self.y + y * self.u)
    }

    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let (x, y) = self.at(x, y);
        (x, y, w * self.u, h * self.u)
    }
}

/// A screen on a stand, as both the cast glyph and the monitor icon use.
fn screen(canvas: &mut Canvas, grid: &Grid, stroke: f32, color: Rgba) {
    canvas.ring_f(grid.rect(3.0, 4.0, 18.0, 13.0), 2.0 * grid.u, stroke, color);
    canvas.line(grid.at(8.0, 21.0), grid.at(16.0, 21.0), stroke, color);
    canvas.line(grid.at(12.0, 17.0), grid.at(12.0, 21.0), stroke, color);
}

/// The header's screen-cast glyph.
pub(crate) fn cast(canvas: &mut Canvas, rect: Rect, color: Rgba) {
    let grid = Grid::new(rect);
    let stroke = 1.6 * grid.u;
    screen(canvas, &grid, stroke, color);
    canvas.arc(grid.at(11.0, 13.0), 4.0 * grid.u, stroke, color);
    canvas.arc(grid.at(8.5, 10.5), 1.5 * grid.u, stroke, color);
}

pub(crate) fn monitor(canvas: &mut Canvas, rect: Rect, color: Rgba) {
    let grid = Grid::new(rect);
    screen(canvas, &grid, 1.6 * grid.u, color);
}

pub(crate) fn window(canvas: &mut Canvas, rect: Rect, color: Rgba) {
    let grid = Grid::new(rect);
    let stroke = 1.6 * grid.u;
    canvas.ring_f(grid.rect(3.0, 4.0, 18.0, 16.0), 2.0 * grid.u, stroke, color);
    canvas.line(grid.at(3.0, 8.5), grid.at(21.0, 8.5), stroke, color);
}

/// A screen with a smaller one inside: the virtual screen option.
pub(crate) fn virtual_screen(canvas: &mut Canvas, rect: Rect, color: Rgba) {
    let grid = Grid::new(rect);
    let stroke = 1.6 * grid.u;
    canvas.ring_f(grid.rect(3.0, 5.0, 18.0, 13.0), 2.0 * grid.u, stroke, color);
    canvas.ring_f(grid.rect(7.0, 9.0, 10.0, 5.0), grid.u, stroke, color);
}

pub(crate) fn check(canvas: &mut Canvas, rect: Rect, stroke: f32, color: Rgba) {
    let grid = Grid::new(rect);
    let stroke = stroke * grid.u;
    canvas.line(grid.at(5.0, 12.5), grid.at(9.5, 17.0), stroke, color);
    canvas.line(grid.at(9.5, 17.0), grid.at(19.0, 7.5), stroke, color);
}

/// The restore checkbox: filled with a dark check when on, outlined in
/// `off` when not.
pub(crate) fn checkbox(canvas: &mut Canvas, rect: Rect, on: bool, colors: [Rgba; 3]) {
    let [accent, ink, off] = colors;
    if on {
        canvas.fill(rect, 4.0, accent);
        check(canvas, rect, 3.0, ink);
    } else {
        canvas.ring(rect, 4.0, 1.5, off);
    }
}
