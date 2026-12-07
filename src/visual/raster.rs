//! CPU raster helpers for compositor-drawn schematics: rectangle fills and
//! strokes plus a clipped single-line label. Shared by the schematic
//! overview and the minimap so both keep one visual language.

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
    let baseline = rect.loc.y + LABEL_PAD + FONT_SIZE as i32;
    let mut pen_x = rect.loc.x + LABEL_PAD;
    let clip_right = rect.loc.x + rect.size.w - LABEL_PAD;

    for ch in title.chars() {
        if pen_x >= clip_right {
            break;
        }
        let (metrics, bitmap) = font.rasterize(ch, FONT_SIZE);
        let glyph_x0 = pen_x + metrics.xmin;
        let glyph_y0 = baseline - metrics.ymin - metrics.height as i32;

        for gy in 0..metrics.height {
            for gx in 0..metrics.width {
                let coverage = bitmap[gy * metrics.width + gx];
                if coverage == 0 {
                    continue;
                }
                let x = glyph_x0 + gx as i32;
                let y = glyph_y0 + gy as i32;
                if x < rect.loc.x
                    || y < rect.loc.y
                    || x >= clip_right
                    || y >= rect.loc.y + rect.size.h
                    || x >= canvas_w
                    || y >= canvas_h
                    || x < 0
                    || y < 0
                {
                    continue;
                }
                blend_text_pixel(pixels, canvas_w, x, y, coverage);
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
    }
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

fn blend_text_pixel(pixels: &mut [u8], width: i32, x: i32, y: i32, coverage: u8) {
    let i = ((y * width + x) * 4) as usize;
    let t = coverage as f32 / 255.0;
    let (tr, tg, tb) = TEXT_RGB;
    pixels[i] = (pixels[i] as f32 + (tb as f32 - pixels[i] as f32) * t) as u8;
    pixels[i + 1] = (pixels[i + 1] as f32 + (tg as f32 - pixels[i + 1] as f32) * t) as u8;
    pixels[i + 2] = (pixels[i + 2] as f32 + (tr as f32 - pixels[i + 2] as f32) * t) as u8;
    pixels[i + 3] = pixels[i + 3].max(coverage);
}
