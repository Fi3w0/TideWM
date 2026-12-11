//! CPU rasterizer that turns a client's add/subtract region into a coverage
//! mask for the frost shader (`FrostGlassElement::with_coverage_mask`).
//! Pure: no GL and no renderer types, so it is unit-testable.

use smithay::utils::{Logical, Point, Rectangle, Size};
use smithay::wayland::compositor::RectangleKind;

/// What a region covers inside the mask area.
#[derive(Debug, PartialEq, Eq)]
pub enum Coverage {
    /// Nothing is covered; no effect is drawn.
    Empty,
    /// Everything is covered; the effect needs no mask.
    Full,
    /// Tightly packed ARGB8888 pixels (little-endian: B, G, R, A; every byte
    /// is 255 where covered and 0 elsewhere), row-major, top row first.
    Partial(Vec<u8>),
}

/// Start (floor) and end (ceil) of the pixel span a logical interval maps
/// to, clamped to `0..=pixels`.
fn pixel_span(start: i64, end: i64, origin: i64, logical: i64, pixels: i64) -> (usize, usize) {
    let to_pixel = |value: i64, ceil: bool| {
        let scaled = (value - origin) * pixels;
        let pixel = if ceil {
            // `div_euclid` floors for negative numerators too.
            (scaled + logical - 1).div_euclid(logical)
        } else {
            scaled.div_euclid(logical)
        };
        pixel.clamp(0, pixels) as usize
    };
    (to_pixel(start, false), to_pixel(end, true))
}

/// Rasterizes `ops` (surface-local logical coordinates, applied in order)
/// over the area starting at `origin` with `logical_size`, into a mask of
/// `tex` pixels. Operations cost their pixel area, never a per-pixel loop
/// over all operations. A non-positive `logical_size` or `tex` is `Empty`.
pub fn rasterize(
    ops: &[(RectangleKind, Rectangle<i32, Logical>)],
    origin: Point<i32, Logical>,
    logical_size: Size<i32, Logical>,
    tex: (u32, u32),
) -> Coverage {
    let (tex_w, tex_h) = (tex.0 as usize, tex.1 as usize);
    if logical_size.w <= 0 || logical_size.h <= 0 || tex_w == 0 || tex_h == 0 {
        return Coverage::Empty;
    }
    let mut cover = vec![0_u8; tex_w * tex_h];
    for (kind, rect) in ops {
        let (x0, x1) = pixel_span(
            i64::from(rect.loc.x),
            i64::from(rect.loc.x) + i64::from(rect.size.w),
            i64::from(origin.x),
            i64::from(logical_size.w),
            tex_w as i64,
        );
        let (y0, y1) = pixel_span(
            i64::from(rect.loc.y),
            i64::from(rect.loc.y) + i64::from(rect.size.h),
            i64::from(origin.y),
            i64::from(logical_size.h),
            tex_h as i64,
        );
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        let value = match kind {
            RectangleKind::Add => 255,
            RectangleKind::Subtract => 0,
        };
        for row in y0..y1 {
            cover[row * tex_w + x0..row * tex_w + x1].fill(value);
        }
    }
    if cover.iter().all(|&byte| byte == 0) {
        return Coverage::Empty;
    }
    if cover.iter().all(|&byte| byte == 255) {
        return Coverage::Full;
    }
    let mut pixels = Vec::with_capacity(cover.len() * 4);
    for byte in cover {
        pixels.extend_from_slice(&[byte; 4]);
    }
    Coverage::Partial(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(x: i32, y: i32, w: i32, h: i32) -> (RectangleKind, Rectangle<i32, Logical>) {
        (
            RectangleKind::Add,
            Rectangle::new((x, y).into(), (w, h).into()),
        )
    }

    fn sub(x: i32, y: i32, w: i32, h: i32) -> (RectangleKind, Rectangle<i32, Logical>) {
        (
            RectangleKind::Subtract,
            Rectangle::new((x, y).into(), (w, h).into()),
        )
    }

    /// Covered columns of row `row` in a Partial mask.
    fn row(pixels: &[u8], width: usize, row: usize) -> Vec<bool> {
        (0..width)
            .map(|x| pixels[(row * width + x) * 4 + 3] == 255)
            .collect()
    }

    fn partial(coverage: Coverage) -> Vec<u8> {
        match coverage {
            Coverage::Partial(pixels) => pixels,
            other => panic!("expected a partial mask, got {other:?}"),
        }
    }

    #[test]
    fn a_rect_over_the_whole_area_is_full() {
        let ops = [add(-5, -5, 100, 100)];
        assert_eq!(
            rasterize(&ops, (0, 0).into(), (10, 10).into(), (10, 10)),
            Coverage::Full
        );
    }

    #[test]
    fn a_rect_outside_the_area_is_empty() {
        let ops = [add(50, 50, 10, 10)];
        assert_eq!(
            rasterize(&ops, (0, 0).into(), (10, 10).into(), (10, 10)),
            Coverage::Empty
        );
        assert_eq!(
            rasterize(&[], (0, 0).into(), (10, 10).into(), (10, 10)),
            Coverage::Empty
        );
    }

    #[test]
    fn the_left_half_covers_the_left_pixels() {
        let ops = [add(0, 0, 4, 8)];
        let pixels = partial(rasterize(&ops, (0, 0).into(), (8, 8).into(), (8, 8)));
        assert_eq!(pixels.len(), 8 * 8 * 4);
        for y in 0..8 {
            assert_eq!(
                row(&pixels, 8, y),
                [true, true, true, true, false, false, false, false]
            );
        }
        // Covered bytes are fully set so the mask is premultiplied-safe.
        assert_eq!(&pixels[..4], &[255; 4]);
        assert_eq!(&pixels[16..20], &[0; 4]);
    }

    #[test]
    fn a_subtract_cuts_a_hole_in_order() {
        let ops = [add(0, 0, 6, 6), sub(2, 2, 2, 2)];
        let pixels = partial(rasterize(&ops, (0, 0).into(), (6, 6).into(), (6, 6)));
        assert_eq!(row(&pixels, 6, 1), [true; 6]);
        assert_eq!(row(&pixels, 6, 2), [true, true, false, false, true, true]);
        // A later add fills the hole again.
        let ops = [add(0, 0, 6, 6), sub(2, 2, 2, 2), add(0, 0, 6, 6)];
        assert_eq!(
            rasterize(&ops, (0, 0).into(), (6, 6).into(), (6, 6)),
            Coverage::Full
        );
    }

    #[test]
    fn the_origin_offsets_the_region() {
        // An xdg geometry offset of (10, 20): surface-local x 10..14 is the
        // left half of an 8 wide window.
        let ops = [add(10, 20, 4, 8)];
        let pixels = partial(rasterize(&ops, (10, 20).into(), (8, 8).into(), (8, 8)));
        assert_eq!(
            row(&pixels, 8, 0),
            [true, true, true, true, false, false, false, false]
        );
        // The same region without the offset lands outside the area.
        assert_eq!(
            rasterize(&ops, (0, 0).into(), (8, 8).into(), (8, 8)),
            Coverage::Empty
        );
    }

    #[test]
    fn a_smaller_texture_samples_the_logical_area() {
        // 8x8 logical into a 4x4 mask: one pixel per 2x2 logical block.
        let ops = [add(0, 0, 4, 8)];
        let pixels = partial(rasterize(&ops, (0, 0).into(), (8, 8).into(), (4, 4)));
        assert_eq!(row(&pixels, 4, 3), [true, true, false, false]);
        // An odd edge rounds outward so a thin rect never vanishes.
        let ops = [add(3, 0, 1, 8)];
        let pixels = partial(rasterize(&ops, (0, 0).into(), (8, 8).into(), (4, 4)));
        assert_eq!(row(&pixels, 4, 0), [false, true, false, false]);
    }

    #[test]
    fn a_larger_texture_scales_the_region_up() {
        let ops = [add(0, 0, 2, 4)];
        let pixels = partial(rasterize(&ops, (0, 0).into(), (4, 4).into(), (8, 8)));
        assert_eq!(
            row(&pixels, 8, 7),
            [true, true, true, true, false, false, false, false]
        );
    }

    #[test]
    fn degenerate_areas_are_empty() {
        let ops = [add(0, 0, 4, 4)];
        assert_eq!(
            rasterize(&ops, (0, 0).into(), (0, 4).into(), (4, 4)),
            Coverage::Empty
        );
        assert_eq!(
            rasterize(&ops, (0, 0).into(), (4, 4).into(), (0, 4)),
            Coverage::Empty
        );
    }

    #[test]
    fn extreme_coordinates_do_not_overflow() {
        let limit = 1 << 20;
        let ops = [add(-limit, -limit, 2 * limit, 2 * limit)];
        assert_eq!(
            rasterize(&ops, (0, 0).into(), (16, 16).into(), (16, 16)),
            Coverage::Full
        );
    }
}
