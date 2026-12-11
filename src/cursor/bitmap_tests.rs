use super::*;

fn gradient(width: u32, height: u32) -> Arc<CursorBitmap> {
    let mut bgra = Vec::new();
    for y in 0..height {
        for x in 0..width {
            bgra.extend_from_slice(&[x as u8, y as u8, 0, 255]);
        }
    }
    Arc::new(CursorBitmap::new(width, height, 2, 3, bgra).unwrap())
}

#[test]
fn new_rejects_bad_sizes_and_lengths() {
    assert!(CursorBitmap::new(0, 4, 0, 0, vec![]).is_none());
    assert!(CursorBitmap::new(4, 0, 0, 0, vec![]).is_none());
    assert!(CursorBitmap::new(2, 2, 0, 0, vec![0; 15]).is_none());
    assert!(CursorBitmap::new(2, 2, 0, 0, vec![0; 17]).is_none());
    assert!(CursorBitmap::new(2, 2, 0, 0, vec![0; 16]).is_some());
    let too_wide = (MAX_EDGE + 1) as usize;
    assert!(CursorBitmap::new(MAX_EDGE + 1, 1, 0, 0, vec![0; too_wide * 4]).is_none());
    let max = MAX_EDGE as usize;
    assert!(CursorBitmap::new(MAX_EDGE, 1, 0, 0, vec![0; max * 4]).is_some());
}

#[test]
fn transparent_is_one_clear_pixel() {
    let bitmap = CursorBitmap::transparent();
    assert_eq!((bitmap.width, bitmap.height), (1, 1));
    assert_eq!(bitmap.bgra, vec![0; 4]);
}

#[test]
fn fallback_glyph_matches_its_pixel_helper() {
    let glyph = CursorBitmap::fallback_glyph();
    assert_eq!(glyph.width, FALLBACK_SIZE as u32);
    assert_eq!((glyph.hot_x, glyph.hot_y), (0, 0));
    assert_eq!(glyph.bgra, fallback_glyph_pixels());
    // The centre is opaque white, the corner is empty.
    let centre = ((FALLBACK_SIZE / 2 * FALLBACK_SIZE + FALLBACK_SIZE / 2) * 4) as usize;
    assert_eq!(&glyph.bgra[centre..centre + 4], &[255, 255, 255, 255]);
    assert_eq!(&glyph.bgra[0..4], &[0, 0, 0, 0]);
}

#[test]
fn fitted_keeps_an_image_that_already_fits() {
    let bitmap = gradient(8, 8);
    let fitted = bitmap.fitted(8 * 8 * 4).unwrap();
    assert!(Arc::ptr_eq(&bitmap, &fitted));
}

#[test]
fn fitted_shrinks_within_budget_and_scales_the_hotspot() {
    let bitmap = gradient(16, 8);
    let fitted = bitmap.fitted(8 * 4 * 4).unwrap();
    assert!(fitted.width * fitted.height * 4 <= 8 * 4 * 4);
    assert_eq!(
        fitted.bgra.len(),
        (fitted.width * fitted.height * 4) as usize
    );
    // The aspect ratio survives and the hotspot stays inside the image.
    assert_eq!(fitted.width, 2 * fitted.height);
    assert!(fitted.hot_x >= 0 && (fitted.hot_x as u32) < fitted.width);
    assert!(fitted.hot_y >= 0 && (fitted.hot_y as u32) < fitted.height);
    // Nearest neighbour: the first pixel comes from the first source pixel.
    assert_eq!(&fitted.bgra[0..4], &bitmap.bgra[0..4]);
}

#[test]
fn fitted_degrades_to_one_pixel_and_then_to_none() {
    let bitmap = gradient(40, 40);
    let one = bitmap.fitted(4).unwrap();
    assert_eq!((one.width, one.height), (1, 1));
    assert_eq!((one.hot_x, one.hot_y), (0, 0));
    assert!(bitmap.fitted(3).is_none());
    assert!(bitmap.fitted(0).is_none());
}
