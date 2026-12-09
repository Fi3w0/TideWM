//! CPU raster helpers shared across compositor-drawn UI: rectangle fills and
//! strokes, alpha-blended pixel/text runs, and rounded-rectangle coverage and
//! distance fields.

use fontdue::Font;
use smithay::utils::{Logical, Rectangle};

const FONT_SIZE: f32 = 13.0;
const LABEL_PAD: i32 = 6;
const TEXT_RGB: (u8, u8, u8) = (225, 225, 225);

pub(crate) fn rgba((r, g, b): (u8, u8, u8)) -> (u8, u8, u8, u8) {
    (r, g, b, 255)
}

pub(crate) fn fill_rect(
    pixels: &mut [u8],
    canvas_w: i32,
    canvas_h: i32,
    rect: Rectangle<i32, Logical>,
    rgba: (u8, u8, u8, u8),
) {
    let x0 = rect.loc.x.clamp(0, canvas_w);
    let y0 = rect.loc.y.clamp(0, canvas_h);
    let x1 = (rect.loc.x + rect.size.w).clamp(0, canvas_w);
    let y1 = (rect.loc.y + rect.size.h).clamp(0, canvas_h);
    for y in y0..y1 {
        for x in x0..x1 {
            put_pixel(pixels, canvas_w, x, y, rgba);
        }
    }
}

pub(crate) fn stroke_rect(
    pixels: &mut [u8],
    canvas_w: i32,
    canvas_h: i32,
    rect: Rectangle<i32, Logical>,
    rgb: (u8, u8, u8),
    thickness: i32,
) {
    let edges = [
        Rectangle::new(rect.loc, (rect.size.w, thickness).into()),
        Rectangle::new(
            (rect.loc.x, rect.loc.y + rect.size.h - thickness).into(),
            (rect.size.w, thickness).into(),
        ),
        Rectangle::new(rect.loc, (thickness, rect.size.h).into()),
        Rectangle::new(
            (rect.loc.x + rect.size.w - thickness, rect.loc.y).into(),
            (thickness, rect.size.h).into(),
        ),
    ];
    for edge in edges {
        fill_rect(pixels, canvas_w, canvas_h, edge, rgba(rgb));
    }
}

/// When a text run stops advancing along its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextStop {
    Never,
    BeforeGlyph(i32),
    AfterAdvance(i32),
}

/// One line of glyphs for [`draw_text_run`].
pub(crate) struct TextRun<'a> {
    pub font: &'a Font,
    pub text: &'a str,
    pub size: f32,
    pub rgb: [u8; 3],
    pub pen_x: i32,
    pub baseline: i32,
    /// Pixel clip (x0, y0, x1, y1), half open, intersected with the canvas.
    pub clip: (i32, i32, i32, i32),
    pub stop: TextStop,
}

/// Draws one line of text, blending `run.rgb` by glyph coverage, clipped to
/// `run.clip` and the canvas. The callers differ only in clip and stop rule.
pub(crate) fn draw_text_run(pixels: &mut [u8], canvas: (i32, i32), run: TextRun<'_>) {
    let (canvas_w, canvas_h) = canvas;
    let (clip_x0, clip_y0, clip_x1, clip_y1) = run.clip;
    let mut pen_x = run.pen_x;

    for ch in run.text.chars() {
        if matches!(run.stop, TextStop::BeforeGlyph(limit) if pen_x >= limit) {
            break;
        }
        let (metrics, bitmap) = run.font.rasterize(ch, run.size);
        let glyph_x0 = pen_x + metrics.xmin;
        let glyph_y0 = run.baseline - metrics.ymin - metrics.height as i32;

        for gy in 0..metrics.height {
            for gx in 0..metrics.width {
                let coverage = bitmap[gy * metrics.width + gx];
                if coverage == 0 {
                    continue;
                }
                let x = glyph_x0 + gx as i32;
                let y = glyph_y0 + gy as i32;
                if x < clip_x0
                    || y < clip_y0
                    || x >= clip_x1
                    || y >= clip_y1
                    || x < 0
                    || y < 0
                    || x >= canvas_w
                    || y >= canvas_h
                {
                    continue;
                }
                blend_color_pixel(pixels, canvas_w, x, y, run.rgb, coverage);
            }
        }
        // `.max(1.0)`: a font can legitimately return 0 advance width for a
        // glyph it has no real width for (zero-width joiners, combining
        // marks, or any codepoint the font falls back to .notdef for -- a
        // window title is arbitrary client-supplied text, nothing stops one
        // from containing these). Without the floor, `pen_x` stalls near
        // the label's start x while `glyph_y0` keeps varying per character
        // (it depends on that character's own metrics, not on `pen_x`),
        // drawing every remaining character in a near-vertical column
        // instead of a horizontal line -- the exact shape of a real,
        // reproduced-once bug this guards against (see AGENT.md's
        // "Real-hardware verification pass" section).
        pen_x += metrics.advance_width.round().max(1.0) as i32;
        if matches!(run.stop, TextStop::AfterAdvance(limit) if pen_x >= limit) {
            break;
        }
    }
}

/// Draws `title` clipped to `rect`'s bounds -- overflowing glyphs are
/// simply cut off rather than measured and pre-truncated, same choice
/// `tab_strip::draw_label` makes for its own segments.
pub(crate) fn draw_label(
    pixels: &mut [u8],
    canvas_w: i32,
    canvas_h: i32,
    font: &Font,
    title: &str,
    rect: Rectangle<i32, Logical>,
) {
    let clip_right = rect.loc.x + rect.size.w - LABEL_PAD;
    draw_text_run(
        pixels,
        (canvas_w, canvas_h),
        TextRun {
            font,
            text: title,
            size: FONT_SIZE,
            rgb: [TEXT_RGB.0, TEXT_RGB.1, TEXT_RGB.2],
            pen_x: rect.loc.x + LABEL_PAD,
            baseline: rect.loc.y + LABEL_PAD + FONT_SIZE as i32,
            clip: (rect.loc.x, rect.loc.y, clip_right, rect.loc.y + rect.size.h),
            stop: TextStop::BeforeGlyph(clip_right),
        },
    );
}

pub(crate) fn put_pixel(
    pixels: &mut [u8],
    width: i32,
    x: i32,
    y: i32,
    (r, g, b, a): (u8, u8, u8, u8),
) {
    let i = ((y * width + x) * 4) as usize;
    // Fourcc::Argb8888 in memory (little-endian) is byte order B, G, R, A.
    pixels[i] = b;
    pixels[i + 1] = g;
    pixels[i + 2] = r;
    pixels[i + 3] = a;
}

pub(crate) fn blend_color_pixel(
    pixels: &mut [u8],
    width: i32,
    x: i32,
    y: i32,
    rgb: [u8; 3],
    coverage: u8,
) {
    let i = ((y * width + x) * 4) as usize;
    let t = coverage as f32 / 255.0;
    let [r, g, b] = rgb;
    for (channel, target) in [b, g, r].into_iter().enumerate() {
        let bg = pixels[i + channel] as f32;
        pixels[i + channel] = (bg + (target as f32 - bg) * t) as u8;
    }
    pixels[i + 3] = pixels[i + 3].max(coverage);
}

/// 1.0 fully inside, 0.0 fully outside, feathered over ~1px at the rounded
/// corners so the pill doesn't look jagged. `pub(crate)`: also reused by
/// `crate::minimap`'s decorated presets for rounded window/viewport boxes
/// and their soft glow/shadow rims.
pub(crate) fn rounded_rect_coverage(
    x: i32,
    y: i32,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    radius: f32,
) -> f32 {
    let (fx, fy) = ((x - left) as f32 + 0.5, (y - top) as f32 + 0.5);
    let (fw, fh) = (width as f32, height as f32);

    // See the identical fix in `rounded_rect_coverage_corner_only`'s own
    // comment: floor each axis's flat-region distance at zero instead
    // of short-circuiting to "fully inside" the moment either axis alone
    // is flat, or a point far outside on one axis read as fully covered as
    // long as the other axis was in its flat middle.
    let qx = (fx - fw / 2.0).abs() - (fw / 2.0 - radius);
    let qy = (fy - fh / 2.0).abs() - (fh / 2.0 - radius);
    let (dx, dy) = (qx.max(0.0), qy.max(0.0));

    // Signed distance to the rounded rectangle. The `min(max(qx, qy), 0)`
    // term is what keeps the interior fully covered when `radius` < 0.5:
    // without it a square card (`radius = 0`) rendered at half coverage.
    let signed = (dx * dx + dy * dy).sqrt() + qx.max(qy).min(0.0) - radius;
    (0.5 - signed).clamp(0.0, 1.0)
}

/// Corner-only rounded-rect coverage used by `error_overlay`. Differs from
/// `rounded_rect_coverage` when `radius < 0.5` because it omits the interior
/// signed-distance term (for example, returning 0.5 instead of 1.0 inside a
/// square rect with `radius == 0.0`), so it is kept as its own named variant.
pub(crate) fn rounded_rect_coverage_corner_only(
    x: i32,
    y: i32,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    radius: f32,
) -> f32 {
    let fx = (x - left) as f32 + 0.5;
    let fy = (y - top) as f32 + 0.5;
    let fw = width as f32;
    let fh = height as f32;
    // Clamp each axis's distance from its flat region independently, then
    // evaluate the corner distance; being inside one axis cannot hide an
    // out-of-bounds coordinate on the other.
    let dx = ((fx - fw / 2.0).abs() - (fw / 2.0 - radius)).max(0.0);
    let dy = ((fy - fh / 2.0).abs() - (fh / 2.0 - radius)).max(0.0);
    let distance = (dx * dx + dy * dy).sqrt();
    (radius - distance + 0.5).clamp(0.0, 1.0)
}

/// Distance in pixels from the pixel center to a rounded rectangle's edge,
/// 0 inside it.
pub(crate) fn rounded_rect_distance(
    x: i32,
    y: i32,
    left: i32,
    top: i32,
    w: i32,
    h: i32,
    radius: f32,
) -> f32 {
    let (fx, fy) = ((x - left) as f32 + 0.5, (y - top) as f32 + 0.5);
    let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
    let radius = radius.min(hw).min(hh).max(0.0);
    let qx = ((fx - hw).abs() - (hw - radius)).max(0.0);
    let qy = ((fy - hh).abs() - (hh - radius)).max(0.0);
    ((qx * qx + qy * qy).sqrt() - radius).max(0.0)
}

#[cfg(test)]
#[path = "raster_tests.rs"]
mod tests;
