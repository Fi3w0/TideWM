//! A small premultiplied ARGB8888 painter that takes logical coordinates
//! and draws at the output's scale, so the picker stays sharp on HiDPI.
//!
//! Shapes are antialiased by coverage: rounded rects reuse the toast's
//! rounded-rect coverage, and strokes use their distance fields. Hairlines
//! snap to whole physical pixels so they stay crisp at fractional scales.
//! An optional clip keeps grid content inside the scrolling viewport.

use fontdue::Font;

use super::geometry::Rect;
use crate::text::{blend_premultiplied, rasterize_line};

/// Straight-alpha color, 0..=1.
pub(crate) type Rgba = [f32; 4];

pub(crate) const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

pub(crate) const fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    [color[0], color[1], color[2], alpha]
}

pub(crate) struct Canvas {
    pub(crate) pixels: Vec<u8>,
    pub(crate) width: i32,
    pub(crate) height: i32,
    /// Physical pixels per logical pixel.
    pub(crate) k: f64,
    /// Physical clip as `(x0, y0, x1, y1)`.
    clip: (i32, i32, i32, i32),
}

impl Canvas {
    /// A transparent canvas for a `size` logical panel at scale `k`.
    pub(crate) fn new(size: (i32, i32), k: f64) -> Self {
        let width = ((size.0 as f64 * k).round() as i32).max(1);
        let height = ((size.1 as f64 * k).round() as i32).max(1);
        Self {
            pixels: vec![0; width as usize * height as usize * 4],
            width,
            height,
            k,
            clip: (0, 0, width, height),
        }
    }

    pub(crate) fn px(&self, value: i32) -> i32 {
        (value as f64 * self.k).round() as i32
    }

    pub(crate) fn pxf(&self, value: f32) -> f32 {
        value * self.k as f32
    }

    /// Physical `(x0, y0, x1, y1)` of a logical rect.
    fn bounds(&self, rect: Rect) -> (i32, i32, i32, i32) {
        (
            self.px(rect.x),
            self.px(rect.y),
            self.px(rect.x + rect.w),
            self.px(rect.y + rect.h),
        )
    }

    /// Restricts drawing to `rect`, or lifts the clip with `None`.
    pub(crate) fn set_clip(&mut self, rect: Option<Rect>) {
        self.clip = match rect {
            Some(rect) => {
                let (x0, y0, x1, y1) = self.bounds(rect);
                (
                    x0.clamp(0, self.width),
                    y0.clamp(0, self.height),
                    x1.clamp(0, self.width),
                    y1.clamp(0, self.height),
                )
            }
            None => (0, 0, self.width, self.height),
        };
    }

    fn blend(&mut self, x: i32, y: i32, color: Rgba, coverage: f32) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        if coverage <= 0.0 || x < cx0 || y < cy0 || x >= cx1 || y >= cy1 {
            return;
        }
        let alpha = color[3] * coverage.min(1.0);
        blend_premultiplied(
            &mut self.pixels,
            self.width,
            x,
            y,
            [color[0], color[1], color[2], alpha],
        );
    }

    /// Paints `coverage` over the physical box `(x0, y0, x1, y1)`.
    fn shade(
        &mut self,
        (x0, y0, x1, y1): (i32, i32, i32, i32),
        color: Rgba,
        coverage: impl Fn(f32, f32) -> f32,
    ) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        for y in y0.max(cy0)..y1.min(cy1) {
            for x in x0.max(cx0)..x1.min(cx1) {
                let cover = coverage(x as f32 + 0.5, y as f32 + 0.5);
                self.blend(x, y, color, cover);
            }
        }
    }

    /// A filled rounded rect; `radius` is logical.
    pub(crate) fn fill(&mut self, rect: Rect, radius: f32, color: Rgba) {
        let (x0, y0, x1, y1) = self.bounds(rect);
        let r = self.pxf(radius);
        self.shade((x0, y0, x1, y1), color, |x, y| {
            rounded_coverage(x, y, (x0, y0, x1, y1), r)
        });
    }

    /// A rounded outline `width` logical pixels thick, inside `rect`.
    pub(crate) fn ring(&mut self, rect: Rect, radius: f32, width: f32, color: Rgba) {
        let (x, y, w, h) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
        self.ring_f((x, y, w, h), radius, width, color);
    }

    /// [`Self::ring`] for a fractional logical rect, as icons need.
    pub(crate) fn ring_f(
        &mut self,
        (x, y, w, h): (f32, f32, f32, f32),
        radius: f32,
        width: f32,
        color: Rgba,
    ) {
        let k = self.k as f32;
        let outer = (
            (x * k).round() as i32,
            (y * k).round() as i32,
            ((x + w) * k).round() as i32,
            ((y + h) * k).round() as i32,
        );
        let t = self.pxf(width).round().max(1.0) as i32;
        let inner = (outer.0 + t, outer.1 + t, outer.2 - t, outer.3 - t);
        let r = self.pxf(radius);
        self.shade(outer, color, |x, y| {
            let inside = if inner.2 > inner.0 && inner.3 > inner.1 {
                rounded_coverage(x, y, inner, (r - t as f32).max(0.0))
            } else {
                0.0
            };
            (rounded_coverage(x, y, outer, r) - inside).max(0.0)
        });
    }

    /// A horizontal hairline `w` long at logical `(x, y)`: whole physical
    /// pixels, as thick as the scale rounds to, so it stays crisp.
    pub(crate) fn hline(&mut self, x: i32, y: i32, w: i32, color: Rgba) {
        let y0 = self.px(y);
        let t = (self.k.round() as i32).max(1);
        self.shade((self.px(x), y0, self.px(x + w), y0 + t), color, |_, _| 1.0);
    }

    /// [`Self::ring`] drawn in dashes of `dash` logical pixels with `gap`
    /// between them, spaced evenly around the outline.
    pub(crate) fn dashed_ring(
        &mut self,
        rect: Rect,
        radius: f32,
        dash: f32,
        gap: f32,
        color: Rgba,
    ) {
        let (x0, y0, x1, y1) = self.bounds(rect);
        let t = (self.k.round() as i32).max(1);
        let r = self
            .pxf(radius)
            .min((x1 - x0) as f32 / 2.0)
            .min((y1 - y0) as f32 / 2.0);
        let inner = (x0 + t, y0 + t, x1 - t, y1 - t);
        let half = t as f32 / 2.0;
        // The centerline the dashes run along.
        let (cx0, cy0, cx1, cy1) = (
            x0 as f32 + half,
            y0 as f32 + half,
            x1 as f32 - half,
            y1 as f32 - half,
        );
        let rc = (r - half).max(0.0);
        let perimeter =
            2.0 * ((cx1 - cx0 - 2.0 * rc) + (cy1 - cy0 - 2.0 * rc)) + std::f32::consts::TAU * rc;
        let period = self.pxf(dash + gap);
        let period = perimeter / (perimeter / period).round().max(1.0);
        let on = period * dash / (dash + gap);
        self.shade((x0, y0, x1, y1), color, |x, y| {
            let inside = if inner.2 > inner.0 && inner.3 > inner.1 {
                rounded_coverage(x, y, inner, (r - t as f32).max(0.0))
            } else {
                0.0
            };
            let cover = (rounded_coverage(x, y, (x0, y0, x1, y1), r) - inside).max(0.0);
            if cover <= 0.0 {
                return 0.0;
            }
            let along = outline_position(x, y, (cx0, cy0, cx1, cy1), rc);
            if along.rem_euclid(period) < on {
                cover
            } else {
                0.0
            }
        });
    }

    /// `icon` scaled into `rect` (logical) with its corners rounded.
    pub(crate) fn image(&mut self, rect: Rect, radius: f32, icon: &super::icon::AppIcon) {
        let (x0, y0, x1, y1) = self.bounds(rect);
        let (dw, dh) = ((x1 - x0).max(1), (y1 - y0).max(1));
        let r = self.pxf(radius);
        let (cx0, cy0, cx1, cy1) = self.clip;
        for y in y0.max(cy0)..y1.min(cy1) {
            for x in x0.max(cx0)..x1.min(cx1) {
                let mask = rounded_coverage(x as f32 + 0.5, y as f32 + 0.5, (x0, y0, x1, y1), r);
                if mask <= 0.0 {
                    continue;
                }
                let [pr, pg, pb, pa] = icon.sample((x - x0, y - y0), (dw, dh));
                if pa <= 0.0 {
                    continue;
                }
                self.blend(x, y, [pr / pa, pg / pa, pb / pa, 1.0], pa * mask);
            }
        }
    }

    /// A round-capped line from `a` to `b` in logical coordinates.
    pub(crate) fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, color: Rgba) {
        let k = self.k as f32;
        let (ax, ay, bx, by) = (a.0 * k, a.1 * k, b.0 * k, b.1 * k);
        let half = (width * k / 2.0).max(0.5);
        let bounds = (
            (ax.min(bx) - half - 1.0).floor() as i32,
            (ay.min(by) - half - 1.0).floor() as i32,
            (ax.max(bx) + half + 1.0).ceil() as i32,
            (ay.max(by) + half + 1.0).ceil() as i32,
        );
        self.shade(bounds, color, |x, y| {
            let (dx, dy) = (bx - ax, by - ay);
            let len = dx * dx + dy * dy;
            let t = if len > 0.0 {
                (((x - ax) * dx + (y - ay) * dy) / len).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (px, py) = (ax + dx * t - x, ay + dy * t - y);
            (half + 0.5 - (px * px + py * py).sqrt()).clamp(0.0, 1.0)
        });
    }

    /// One line of text in `rect` (logical), vertically centered and cut
    /// with an ellipsis at the right edge. `bold` thickens the strokes,
    /// since only the regular face is bundled. Returns the logical width.
    pub(crate) fn text(
        &mut self,
        font: &Font,
        text: &str,
        size: f32,
        rect: Rect,
        color: Rgba,
        bold: bool,
    ) -> i32 {
        let size = self.pxf(size);
        let (x0, y0, x1, y1) = self.bounds(rect);
        let line = rasterize_line(font, text, size, (x1 - x0).max(0));
        let (ascent, descent) = font
            .horizontal_line_metrics(size)
            .map(|m| (m.ascent, m.descent))
            .unwrap_or((size * 0.8, -size * 0.2));
        let baseline = y0 + (((y1 - y0) as f32 - (ascent - descent)) / 2.0 + ascent).round() as i32;
        let saved = self.clip;
        self.clip = (
            x0.max(saved.0),
            y0.max(saved.1),
            x1.min(saved.2),
            y1.min(saved.3),
        );
        let embolden = (self.k as f32 * 0.6).max(0.5);
        let mut pen = x0;
        for glyph in &line.glyphs {
            let metrics = glyph.metrics;
            let gx0 = pen + metrics.xmin;
            let gy0 = baseline - metrics.ymin - metrics.height as i32;
            let extra = if bold { embolden.ceil() as usize } else { 0 };
            for gy in 0..metrics.height {
                for gx in 0..metrics.width + extra {
                    let at = |column: usize| {
                        if column < metrics.width {
                            f32::from(glyph.bitmap[gy * metrics.width + column]) / 255.0
                        } else {
                            0.0
                        }
                    };
                    let mut cover = at(gx);
                    if bold && gx >= 1 {
                        cover = cover.max(at(gx - 1) * embolden.min(1.0));
                    }
                    self.blend(gx0 + gx as i32, gy0 + gy as i32, color, cover);
                }
            }
            pen += metrics.advance_width.round().max(1.0) as i32;
        }
        self.clip = saved;
        ((line.advance as f64) / self.k).round() as i32
    }
}

/// Coverage of a physical pixel center by a rounded box.
fn rounded_coverage(x: f32, y: f32, (x0, y0, x1, y1): (i32, i32, i32, i32), radius: f32) -> f32 {
    let (w, h) = ((x1 - x0) as f32, (y1 - y0) as f32);
    let radius = radius.min(w / 2.0).min(h / 2.0).max(0.0);
    crate::toast::rounded_rect_coverage_local(
        (x - 0.5) as i32,
        (y - 0.5) as i32,
        x0,
        y0,
        x1 - x0,
        y1 - y0,
        radius,
    )
}

/// How far along a rounded outline (clockwise from the top edge's start)
/// the point nearest `(x, y)` lies, in physical pixels.
fn outline_position(x: f32, y: f32, (x0, y0, x1, y1): (f32, f32, f32, f32), r: f32) -> f32 {
    use std::f32::consts::FRAC_PI_2;
    let (top, side) = ((x1 - x0 - 2.0 * r).max(0.0), (y1 - y0 - 2.0 * r).max(0.0));
    let quarter = FRAC_PI_2 * r;
    let (ix0, iy0, ix1, iy1) = (x0 + r, y0 + r, x1 - r, y1 - r);
    let (px, py) = (x.clamp(ix0, ix1.max(ix0)), y.clamp(iy0, iy1.max(iy0)));
    let (dx, dy) = (x - px, y - py);
    let angle = dy.atan2(dx);
    if dx == 0.0 && dy < 0.0 {
        x - ix0
    } else if dx > 0.0 && dy < 0.0 {
        top + r * (angle + FRAC_PI_2)
    } else if dx > 0.0 && dy == 0.0 {
        top + quarter + (y - iy0)
    } else if dx > 0.0 {
        top + quarter + side + r * angle
    } else if dx == 0.0 && dy > 0.0 {
        top + 2.0 * quarter + side + (ix1 - x)
    } else if dx < 0.0 && dy > 0.0 {
        2.0 * top + 2.0 * quarter + side + r * (angle - FRAC_PI_2)
    } else if dx < 0.0 && dy == 0.0 {
        2.0 * top + 3.0 * quarter + side + (iy1 - y)
    } else {
        2.0 * top + 3.0 * quarter + 2.0 * side + r * (angle + std::f32::consts::PI)
    }
}

/// Width of `text` at a logical font size, in logical pixels.
pub(crate) fn measure(font: &Font, text: &str, size: f32) -> i32 {
    crate::text::line_width(font, text, size, 100_000)
}
