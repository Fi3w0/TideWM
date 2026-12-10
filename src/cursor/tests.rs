use super::*;

fn icon(size: u32, width: u32, delay: u32) -> Image {
    Image {
        size,
        width,
        height: width,
        xhot: 0,
        yhot: 0,
        delay,
        pixels_rgba: vec![0; (width * width * 4) as usize],
        pixels_argb: vec![],
    }
}

#[test]
fn frame_picks_nearest_size_and_animates_with_wraparound() {
    let frames = vec![
        icon(48, 48, 1),   // wrong size group, never picked at scale 1
        icon(24, 24, 100), // frame 0: [0, 100)
        icon(24, 24, 200), // frame 1: [100, 300)
    ];

    let cursor = PreparedCursor::new(&frames, 24, 1).unwrap();
    assert_eq!(cursor.frame(Duration::from_millis(0)).delay, 100);
    assert_eq!(cursor.frame(Duration::from_millis(50)).delay, 100);
    assert_eq!(cursor.frame(Duration::from_millis(150)).delay, 200);
    // Wraps past the 300ms total back to frame 0.
    assert_eq!(cursor.frame(Duration::from_millis(350)).delay, 100);
    // Nearest to size*scale = 48 picks the other size group entirely.
    let scaled = PreparedCursor::new(&frames, 24, 2).unwrap();
    assert_eq!(scaled.frames.len(), 1);
    assert_eq!(scaled.asset_scale, 2);
}

#[test]
fn fractional_output_uses_integer_asset_scale_and_fractional_hotspot() {
    let scale = OutputScale::Fractional(1.5);
    assert_eq!(scale.integer_scale(), 2);
    let mut image = icon(48, 48, 1);
    image.xhot = 8;
    image.yhot = 4;
    let cursor = PreparedCursor::new(&[image], 24, scale.integer_scale()).unwrap();
    let frame = cursor.frame(Duration::ZERO);
    let hotspot_scale = scale.fractional_scale() / f64::from(cursor.asset_scale);

    assert_eq!(f64::from(frame.xhot) * hotspot_scale, 6.0);
    assert_eq!(f64::from(frame.yhot) * hotspot_scale, 3.0);
    assert_eq!(OutputScale::Fractional(1.25).integer_scale(), 2);
    assert_eq!(OutputScale::Fractional(2.0).integer_scale(), 2);
    assert_eq!(
        OutputScale::Custom {
            advertised_integer: 3,
            fractional: 1.5,
        }
        .integer_scale(),
        3
    );
}

#[test]
fn prepared_cache_reuses_entries_and_prunes_non_live_scales() {
    let frames = [icon(24, 24, 1), icon(48, 48, 1)];
    let mut cache = PreparedCache::default();
    let mut builds = 0;
    let key = (CursorIcon::Default.name(), 2);
    let first = cache
        .get_or_insert_with(key, || {
            builds += 1;
            PreparedCursor::new(&frames, 24, 2)
        })
        .unwrap() as *const PreparedCursor;
    let second = cache
        .get_or_insert_with(key, || {
            builds += 1;
            PreparedCursor::new(&frames, 24, 2)
        })
        .unwrap() as *const PreparedCursor;

    assert_eq!(first, second);
    assert_eq!(builds, 1);
    cache
        .get_or_insert_with((CursorIcon::Default.name(), 1), || {
            PreparedCursor::new(&frames, 24, 1)
        })
        .unwrap();
    cache.retain_scales(|scale| scale == 1);
    assert_eq!(cache.0.len(), 1);
    assert!(cache.0.contains_key(&(CursorIcon::Default.name(), 1)));
}

#[test]
fn fallback_buffer_is_stable() {
    assert!(std::ptr::eq(
        fallback_glyph_buffer(),
        fallback_glyph_buffer()
    ));
}
