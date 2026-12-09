//! One glyph from a font's outline into an 8-bit coverage bitmap.
//!
//! `fontdue` parses every glyph of a font when it loads it, which for a CJK
//! font costs hundreds of megabytes. The system-font fallback instead reads
//! just the glyph it needs with `ttf-parser` and draws it here: the outline is
//! flattened to line segments and each one adds its signed area to an
//! accumulation buffer, which a running sum turns into coverage (the method
//! of font-rs). Contours that overlap draw slightly heavier, which only shows
//! in the rare glyph built from overlapping strokes.

use fontdue::{Metrics, OutlineBounds};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

/// Largest bitmap side drawn, in pixels. Text sizes are far below this.
const MAX_SIDE: usize = 512;

struct Raster {
    width: usize,
    height: usize,
    /// Signed coverage change per pixel, row after row, with room for the
    /// one-pixel spill at the end of the last row.
    area: Vec<f32>,
}

impl Raster {
    fn new(width: usize, height: usize) -> Self {
        Raster {
            width,
            height,
            area: vec![0.0; width * height + 2],
        }
    }

    fn line(&mut self, from: (f32, f32), to: (f32, f32)) {
        if from.1 == to.1 {
            return;
        }
        let (dir, p0, p1) = if from.1 < to.1 {
            (1.0, from, to)
        } else {
            (-1.0, to, from)
        };
        let width = self.width as f32;
        let dxdy = (p1.0 - p0.0) / (p1.1 - p0.1);
        let mut x = p0.0;
        let mut top = p0.1;
        if top < 0.0 {
            x -= top * dxdy;
            top = 0.0;
        }
        let rows = self.height.min(p1.1.ceil().max(0.0) as usize);
        for y in (top as usize)..rows {
            let row = y * self.width;
            let dy = ((y + 1) as f32).min(p1.1) - (y as f32).max(top);
            let next = x + dxdy * dy;
            let d = dy * dir;
            let (a, b) = if x < next { (x, next) } else { (next, x) };
            let (a, b) = (a.clamp(0.0, width), b.clamp(0.0, width));
            let a_floor = a.floor();
            let ai = a_floor as usize;
            let b_ceil = b.ceil();
            let bi = b_ceil as usize;
            if bi <= ai + 1 {
                let mid = 0.5 * (a + b) - a_floor;
                self.area[row + ai] += d - d * mid;
                self.area[row + ai + 1] += d * mid;
            } else {
                let s = 1.0 / (b - a);
                let af = a - a_floor;
                let a0 = 0.5 * s * (1.0 - af) * (1.0 - af);
                let bf = b - b_ceil + 1.0;
                let am = 0.5 * s * bf * bf;
                self.area[row + ai] += d * a0;
                if bi == ai + 2 {
                    self.area[row + ai + 1] += d * (1.0 - a0 - am);
                } else {
                    let a1 = s * (1.5 - af);
                    self.area[row + ai + 1] += d * (a1 - a0);
                    for xi in ai + 2..bi - 1 {
                        self.area[row + xi] += d * s;
                    }
                    let a2 = a1 + (bi - ai - 3) as f32 * s;
                    self.area[row + bi - 1] += d * (1.0 - a2 - am);
                }
                self.area[row + bi] += d * am;
            }
            x = next;
        }
    }

    fn coverage(&self) -> Vec<u8> {
        let mut sum = 0.0_f32;
        self.area[..self.width * self.height]
            .iter()
            .map(|a| {
                sum += a;
                (sum.abs().min(1.0) * 255.0).round() as u8
            })
            .collect()
    }
}

/// Flattens an outline in font units into pixel space (y down, origin at the
/// bitmap's top left) and draws it.
struct Pen<'a> {
    raster: &'a mut Raster,
    scale: f32,
    left: f32,
    top: f32,
    at: (f32, f32),
    start: (f32, f32),
}

impl Pen<'_> {
    fn map(&self, x: f32, y: f32) -> (f32, f32) {
        (x * self.scale - self.left, self.top - y * self.scale)
    }

    /// Segments for a curve whose control polygon is `length` pixels long.
    fn steps(length: f32) -> usize {
        ((length / 1.5).ceil() as usize).clamp(2, 24)
    }

    fn curve(&mut self, points: &[(f32, f32)]) {
        let length: f32 = points
            .windows(2)
            .map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt())
            .sum();
        let steps = Self::steps(length);
        let mut previous = points[0];
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            let u = 1.0 - t;
            let next = match points {
                [p0, p1, p2] => (
                    u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0,
                    u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1,
                ),
                [p0, p1, p2, p3] => (
                    u * u * u * p0.0
                        + 3.0 * u * u * t * p1.0
                        + 3.0 * u * t * t * p2.0
                        + t * t * t * p3.0,
                    u * u * u * p0.1
                        + 3.0 * u * u * t * p1.1
                        + 3.0 * u * t * t * p2.1
                        + t * t * t * p3.1,
                ),
                _ => return,
            };
            self.raster.line(previous, next);
            previous = next;
        }
        self.at = previous;
    }
}

impl OutlineBuilder for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = self.map(x, y);
        self.start = self.at;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.map(x, y);
        self.raster.line(self.at, to);
        self.at = to;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let points = [self.at, self.map(x1, y1), self.map(x, y)];
        self.curve(&points);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let points = [self.at, self.map(x1, y1), self.map(x2, y2), self.map(x, y)];
        self.curve(&points);
    }

    fn close(&mut self) {
        self.raster.line(self.at, self.start);
        self.at = self.start;
    }
}

/// `glyph` of `face` at `px` pixels per em, as fontdue-shaped metrics and an
/// 8-bit coverage bitmap (rows top to bottom). A glyph with no outline (a
/// space) has an empty bitmap and its advance. `None` for a glyph too large
/// to draw.
pub(super) fn rasterize(face: &Face, glyph: GlyphId, px: f32) -> Option<(Metrics, Vec<u8>)> {
    let units = f32::from(face.units_per_em());
    if !(px.is_finite() && px > 0.0 && units > 0.0) {
        return None;
    }
    let scale = px / units;
    let advance = face
        .glyph_hor_advance(glyph)
        .map_or(px, |advance| f32::from(advance) * scale);
    let mut metrics = Metrics {
        advance_width: advance,
        ..Metrics::default()
    };
    let Some(bbox) = face.glyph_bounding_box(glyph) else {
        return Some((metrics, Vec::new()));
    };
    let x_min = (f32::from(bbox.x_min) * scale).floor();
    let x_max = (f32::from(bbox.x_max) * scale).ceil();
    let y_min = (f32::from(bbox.y_min) * scale).floor();
    let y_max = (f32::from(bbox.y_max) * scale).ceil();
    let (width, height) = ((x_max - x_min) as usize, (y_max - y_min) as usize);
    if width == 0 || height == 0 {
        return Some((metrics, Vec::new()));
    }
    if width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    let mut raster = Raster::new(width, height);
    let mut pen = Pen {
        raster: &mut raster,
        scale,
        left: x_min,
        top: y_max,
        at: (0.0, 0.0),
        start: (0.0, 0.0),
    };
    face.outline_glyph(glyph, &mut pen)?;
    metrics.xmin = x_min as i32;
    metrics.ymin = y_min as i32;
    metrics.width = width;
    metrics.height = height;
    metrics.bounds = OutlineBounds {
        xmin: f32::from(bbox.x_min) * scale,
        ymin: f32::from(bbox.y_min) * scale,
        width: f32::from(bbox.x_max - bbox.x_min) * scale,
        height: f32::from(bbox.y_max - bbox.y_min) * scale,
    };
    Some((metrics, raster.coverage()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT: &[u8] = include_bytes!("../../assets/fonts/AdwaitaSans-Regular.ttf");

    fn ink(bitmap: &[u8]) -> f32 {
        bitmap.iter().map(|&c| f32::from(c)).sum::<f32>() / 255.0
    }

    /// The bundled font through fontdue and through this rasterizer: same
    /// placement, and about the same amount of ink.
    #[test]
    fn matches_fontdue_for_ordinary_glyphs() {
        let face = Face::parse(FONT, 0).unwrap();
        let reference = crate::toast::font();
        for ch in ['A', 'o', 'g', 'W', 'i', '8', '%'] {
            let id = face.glyph_index(ch).unwrap();
            let (mine, bitmap) = rasterize(&face, id, 13.0).unwrap();
            let (theirs, expected) = reference.rasterize(ch, 13.0);
            assert_eq!(bitmap.len(), mine.width * mine.height);
            assert!((mine.xmin - theirs.xmin).abs() <= 1, "{ch}: xmin");
            assert!((mine.ymin - theirs.ymin).abs() <= 1, "{ch}: ymin");
            assert!(
                (mine.advance_width - theirs.advance_width).abs() < 0.5,
                "{ch}: advance"
            );
            let (a, b) = (ink(&bitmap), ink(&expected));
            assert!((a - b).abs() <= b * 0.15 + 0.5, "{ch}: ink {a} vs {b}");
        }
    }

    #[test]
    fn a_glyph_without_an_outline_keeps_its_advance() {
        let face = Face::parse(FONT, 0).unwrap();
        let space = face.glyph_index(' ').unwrap();
        let (metrics, bitmap) = rasterize(&face, space, 13.0).unwrap();
        assert!(bitmap.is_empty());
        assert!(metrics.advance_width > 1.0);
    }

    #[test]
    fn unusable_sizes_draw_nothing() {
        let face = Face::parse(FONT, 0).unwrap();
        let id = face.glyph_index('A').unwrap();
        assert!(rasterize(&face, id, 0.0).is_none());
        assert!(rasterize(&face, id, f32::NAN).is_none());
        assert!(rasterize(&face, id, 100_000.0).is_none());
    }
}
