use super::*;

#[test]
fn put_pixel_writes_bgra_at_offset_and_leaves_neighbours_alone() {
    let mut pixels = vec![0xAAu8; 3 * 2 * 4];
    put_pixel(&mut pixels, 3, 1, 1, (10, 20, 30, 40));

    let offset = (3 + 1) * 4;
    assert_eq!(&pixels[offset..offset + 4], &[30, 20, 10, 40]);
    assert!(pixels[..offset].iter().all(|&byte| byte == 0xAA));
    assert!(pixels[offset + 4..].iter().all(|&byte| byte == 0xAA));
}

#[test]
fn blend_color_pixel_pins_zero_full_and_half_coverage() {
    let mut pixels = vec![10, 20, 30, 40];

    // Coverage 0 leaves every channel and alpha untouched.
    blend_color_pixel(&mut pixels, 1, 0, 0, [200, 150, 100], 0);
    assert_eq!(pixels, [10, 20, 30, 40]);

    // Coverage 255 replaces rgb with target (in B, G, R order) and sets alpha to 255.
    blend_color_pixel(&mut pixels, 1, 0, 0, [200, 150, 100], 255);
    assert_eq!(pixels, [100, 150, 200, 255]);

    // Coverage 128 on a known background: truncates `as u8` and keeps max(old_alpha, coverage).
    // t = 128.0 / 255.0 ~= 0.501960814
    // B: 20 + (100 - 20) * t = 60.156865 -> 60
    // G: 100 + (255 - 100) * t = 177.803926 -> 177 (truncated, not rounded to 178)
    // R: 200 + (0 - 200) * t = 99.607837 -> 99 (truncated, not rounded to 100)
    let mut high_alpha = vec![20, 100, 200, 200];
    blend_color_pixel(&mut high_alpha, 1, 0, 0, [0, 255, 100], 128);
    assert_eq!(high_alpha, [60, 177, 99, 200]);

    let mut low_alpha = vec![20, 100, 200, 50];
    blend_color_pixel(&mut low_alpha, 1, 0, 0, [0, 255, 100], 128);
    assert_eq!(low_alpha, [60, 177, 99, 128]);
}

#[test]
fn rounded_rect_coverage_covers_square_corners_and_feathers_rounded_corners() {
    let (left, top, width, height) = (6, 6, 300, 46);
    for (x, y) in [(6, 6), (305, 6), (6, 51), (305, 51), (150, 28)] {
        assert_eq!(
            rounded_rect_coverage(x, y, left, top, width, height, 0.0),
            1.0,
            "({x}, {y})"
        );
    }
    assert_eq!(
        rounded_rect_coverage(5, 6, left, top, width, height, 0.0),
        0.0
    );
    assert_eq!(
        rounded_rect_coverage(6, 52, left, top, width, height, 0.0),
        0.0
    );

    // Far-outside point in the horizontal flat region stays 0.0.
    assert_eq!(
        rounded_rect_coverage(left + width / 2, 0, left, top, width, height, 12.0),
        0.0
    );

    // Corner pixel (3, 3) of a 100x60 rect at (0, 0) with radius 12:
    // dx = 8.5, dy = 8.5, signed = sqrt(144.5) - 12.0 ~= 0.0208149,
    // coverage = 0.5 - signed ~= 0.4791851.
    let corner = rounded_rect_coverage(3, 3, 0, 0, 100, 60, 12.0);
    assert!(
        (corner - 0.479_185_1).abs() < 1e-5,
        "expected corner coverage ~0.4791851, got {corner}"
    );
}

#[test]
fn rounded_rect_coverage_corner_only_matches_flat_and_differs_at_radius_zero() {
    let (left, top, width, height, radius) = (18, 9, 200, 98, 12.0);
    let x_mid = left + width / 2;

    assert_eq!(
        rounded_rect_coverage_corner_only(x_mid, 0, left, top, width, height, radius),
        0.0
    );
    assert_eq!(
        rounded_rect_coverage_corner_only(
            x_mid,
            top + height / 2,
            left,
            top,
            width,
            height,
            radius
        ),
        1.0
    );

    // At radius 0.0 the corner-only variant omits the negative interior SDF term,
    // so an interior pixel evaluates to (0.0 - 0.0 + 0.5) = 0.5 instead of 1.0.
    let signed = rounded_rect_coverage(50, 30, 6, 6, 100, 50, 0.0);
    let corner_only = rounded_rect_coverage_corner_only(50, 30, 6, 6, 100, 50, 0.0);
    assert_eq!(signed, 1.0);
    assert_eq!(corner_only, 0.5);
}

#[test]
fn rounded_rect_distance_is_zero_inside_and_pinned_outside_a_corner() {
    assert_eq!(rounded_rect_distance(20, 20, 0, 0, 40, 40, 4.5), 0.0);
    assert_eq!(rounded_rect_distance(2, 2, 0, 0, 40, 40, 4.5), 0.0);
    // At (-2, -4) for (0, 0, 40, 40) with radius 4.5:
    // fx = -1.5, fy = -3.5, hw = hh = 20.0, hw - r = 15.5,
    // qx = 6.0, qy = 8.0, sqrt(36 + 64) - 4.5 = 5.5.
    assert_eq!(rounded_rect_distance(-2, -4, 0, 0, 40, 40, 4.5), 5.5);
}

#[test]
fn draw_text_run_respects_clip_stop_modes_and_canvas_edges() {
    let font = crate::toast::font();

    // Clip bounds: nothing may be written outside (16, 4, 48, 28).
    let (w, h) = (80, 32);
    let clip = (16, 4, 48, 28);
    let mut clipped = vec![0u8; (w * h * 4) as usize];
    draw_text_run(
        &mut clipped,
        (w, h),
        TextRun {
            font,
            text: "MMMMMMMMMM",
            size: 16.0,
            rgb: [255, 200, 100],
            pen_x: 4,
            baseline: 22,
            clip,
            stop: TextStop::Never,
        },
    );
    let mut inside_drawn = 0usize;
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let px = &clipped[i..i + 4];
            let inside = x >= clip.0 && x < clip.2 && y >= clip.1 && y < clip.3;
            if inside {
                if px[3] > 0 {
                    inside_drawn += 1;
                }
            } else {
                assert_eq!(
                    px,
                    &[0, 0, 0, 0],
                    "pixel outside clip touched at ({x}, {y})"
                );
            }
        }
    }
    assert!(inside_drawn > 0, "clipped text run should draw inside clip");

    // BeforeGlyph vs AfterAdvance when pen_x is already past the limit:
    // BeforeGlyph draws nothing, AfterAdvance draws the first glyph then stops.
    let (sw, sh) = (64, 32);
    let mut buf_before = vec![0u8; (sw * sh * 4) as usize];
    draw_text_run(
        &mut buf_before,
        (sw, sh),
        TextRun {
            font,
            text: "HH",
            size: 16.0,
            rgb: [255, 255, 255],
            pen_x: 20,
            baseline: 22,
            clip: (0, 0, sw, sh),
            stop: TextStop::BeforeGlyph(10),
        },
    );
    assert!(
        buf_before.iter().all(|&byte| byte == 0),
        "BeforeGlyph must stop before rasterizing when pen_x >= limit"
    );

    let mut buf_after = vec![0u8; (sw * sh * 4) as usize];
    draw_text_run(
        &mut buf_after,
        (sw, sh),
        TextRun {
            font,
            text: "HH",
            size: 16.0,
            rgb: [255, 255, 255],
            pen_x: 20,
            baseline: 22,
            clip: (0, 0, sw, sh),
            stop: TextStop::AfterAdvance(10),
        },
    );
    assert!(
        buf_after.iter().any(|&byte| byte != 0),
        "AfterAdvance must draw the first glyph before checking the limit"
    );

    let mut buf_single = vec![0u8; (sw * sh * 4) as usize];
    draw_text_run(
        &mut buf_single,
        (sw, sh),
        TextRun {
            font,
            text: "H",
            size: 16.0,
            rgb: [255, 255, 255],
            pen_x: 20,
            baseline: 22,
            clip: (0, 0, sw, sh),
            stop: TextStop::Never,
        },
    );
    assert_eq!(buf_after, buf_single);

    // Canvas edge safety: glyphs overhanging every edge must never panic.
    let mut tiny = vec![0u8; 8 * 8 * 4];
    draw_text_run(
        &mut tiny,
        (8, 8),
        TextRun {
            font,
            text: "WgyQ",
            size: 20.0,
            rgb: [120, 220, 255],
            pen_x: -4,
            baseline: 2,
            clip: (-10, -10, 50, 50),
            stop: TextStop::Never,
        },
    );
    draw_text_run(
        &mut tiny,
        (8, 8),
        TextRun {
            font,
            text: "WgyQ",
            size: 20.0,
            rgb: [120, 220, 255],
            pen_x: 6,
            baseline: 10,
            clip: (0, 0, i32::MAX, i32::MAX),
            stop: TextStop::Never,
        },
    );
    assert_eq!(tiny.len(), 8 * 8 * 4);
}
