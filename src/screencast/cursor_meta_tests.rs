use super::*;

fn bitmap(width: u32, height: u32, hot: (i32, i32)) -> Arc<CursorBitmap> {
    let bgra = (0..width * height * 4).map(|i| i as u8).collect();
    Arc::new(CursorBitmap::new(width, height, hot.0, hot.1, bgra).unwrap())
}

fn snapshot(serial: u32, position: (i32, i32), bitmap: Arc<CursorBitmap>) -> CursorSnapshot {
    CursorSnapshot {
        serial,
        position,
        bitmap,
    }
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn i32_at(bytes: &[u8], at: usize) -> i32 {
    i32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap())
}

#[test]
fn meta_size_counts_both_headers_and_the_pixels() {
    assert_eq!(meta_size(0, 0), 48);
    assert_eq!(meta_size(1, 1), 52);
    assert_eq!(meta_size(64, 64), 48 + 64 * 64 * 4);
    assert_eq!(meta_size(u32::MAX, u32::MAX), usize::MAX);
    let (default, min, max) = offered_sizes();
    assert!(min < default && default < max);
}

#[test]
fn a_bitmap_update_has_the_documented_layout() {
    let image = bitmap(3, 2, (1, 2));
    let mut dst = vec![0xee; meta_size(3, 2)];
    CursorWriter::default().write(&mut dst, &snapshot(7, (100, -5), image.clone()));

    assert_eq!(u32_at(&dst, 0), 7, "id");
    assert_eq!(u32_at(&dst, 4), 0, "flags");
    assert_eq!(i32_at(&dst, 8), 100);
    assert_eq!(i32_at(&dst, 12), -5);
    assert_eq!(i32_at(&dst, 16), 1, "hotspot x");
    assert_eq!(i32_at(&dst, 20), 2, "hotspot y");
    assert_eq!(
        u32_at(&dst, 24),
        28,
        "bitmap_offset is relative to the cursor"
    );
    assert_eq!(u32_at(&dst, 28), VideoFormat::BGRA.as_raw());
    assert_eq!(u32_at(&dst, 32), 3, "width");
    assert_eq!(u32_at(&dst, 36), 2, "height");
    assert_eq!(i32_at(&dst, 40), 12, "stride");
    assert_eq!(
        u32_at(&dst, 44),
        20,
        "pixel offset is relative to the bitmap"
    );
    assert_eq!(&dst[48..], &image.bgra[..]);
}

#[test]
fn an_unchanged_image_sends_the_position_only() {
    let image = bitmap(2, 2, (1, 1));
    let mut writer = CursorWriter::default();
    let mut dst = vec![0; meta_size(2, 2)];
    writer.write(&mut dst, &snapshot(3, (1, 1), image.clone()));
    assert_eq!(u32_at(&dst, 24), 28);

    let mut dst = vec![0xaa; meta_size(2, 2)];
    writer.write(&mut dst, &snapshot(3, (9, 8), image));
    assert_eq!(u32_at(&dst, 0), 3);
    assert_eq!(i32_at(&dst, 8), 9);
    assert_eq!(i32_at(&dst, 12), 8);
    assert_eq!(u32_at(&dst, 24), 0, "no new bitmap");
    // The bitmap area is left alone.
    assert!(dst[28..].iter().all(|&byte| byte == 0xaa));
}

#[test]
fn a_new_serial_and_the_refresh_interval_resend_the_bitmap() {
    let first = bitmap(2, 2, (0, 0));
    let second = bitmap(2, 2, (1, 1));
    let mut writer = CursorWriter::default();
    let mut dst = vec![0; meta_size(2, 2)];

    writer.write(&mut dst, &snapshot(1, (0, 0), first.clone()));
    assert_ne!(u32_at(&dst, 24), 0, "first frame");
    for _ in 0..REFRESH_FRAMES {
        writer.write(&mut dst, &snapshot(1, (0, 0), first.clone()));
        assert_eq!(u32_at(&dst, 24), 0);
    }
    writer.write(&mut dst, &snapshot(1, (0, 0), first));
    assert_ne!(u32_at(&dst, 24), 0, "refresh");
    writer.write(&mut dst, &snapshot(2, (0, 0), second));
    assert_ne!(u32_at(&dst, 24), 0, "new serial");
    assert_eq!(u32_at(&dst, 0), 2);
}

#[test]
fn a_big_bitmap_is_shrunk_to_the_negotiated_size() {
    let image = bitmap(8, 8, (4, 4));
    let mut writer = CursorWriter::default();
    let mut dst = vec![0; meta_size(4, 4)];
    writer.write(&mut dst, &snapshot(1, (0, 0), image));

    let (width, height) = (u32_at(&dst, 32), u32_at(&dst, 36));
    assert!(width >= 1 && width <= 4 && height >= 1 && height <= 4);
    assert_eq!(i32_at(&dst, 40), (width * 4) as i32);
    assert!(i32_at(&dst, 16) < width as i32);
    assert!(i32_at(&dst, 20) < height as i32);
    // Every pixel byte written stays inside the slice that was given.
    assert!(HEADER_SIZE + (width * height * 4) as usize <= dst.len());
}

#[test]
fn a_meta_too_small_for_any_bitmap_still_gets_the_position() {
    let image = bitmap(2, 2, (0, 0));
    let mut dst = vec![0; 48];
    CursorWriter::default().write(&mut dst, &snapshot(5, (6, 7), image));
    assert_eq!(u32_at(&dst, 0), 5);
    assert_eq!(i32_at(&dst, 8), 6);
    assert_eq!(u32_at(&dst, 24), 0);
}

#[test]
fn truncated_destinations_are_never_overrun() {
    let image = bitmap(2, 2, (0, 0));
    for len in [0, 1, 27, 28, 47, 48, 51, 52, 63] {
        let mut dst = vec![0xcc; len];
        CursorWriter::default().write(&mut dst, &snapshot(1, (1, 2), image.clone()));
        clear_cursor(&mut dst);
        assert_eq!(dst.len(), len);
    }
    // Below the fixed header nothing is written at all.
    let mut tiny = vec![0xcc; 27];
    CursorWriter::default().write(&mut tiny, &snapshot(1, (1, 2), image));
    assert!(tiny.iter().all(|&byte| byte == 0xcc));
}

#[test]
fn a_slot_without_data_clears_the_meta() {
    let mut dst = vec![0xff; meta_size(1, 1)];
    CursorWriter::default().write(&mut dst, &snapshot(0, (4, 4), CursorBitmap::transparent()));
    assert_eq!(u32_at(&dst, 0), 0);
    assert_eq!(u32_at(&dst, 24), 0);
}

#[test]
fn clear_only_touches_the_id_and_bitmap_offset() {
    let mut dst = vec![0xff; 28];
    clear_cursor(&mut dst);
    assert_eq!(u32_at(&dst, 0), 0);
    assert_eq!(u32_at(&dst, 24), 0);
    assert_eq!(u32_at(&dst, 8), u32::MAX);
}

#[test]
fn the_hidden_image_packs_as_one_transparent_pixel() {
    let mut dst = vec![0; meta_size(1, 1)];
    CursorWriter::default().write(
        &mut dst,
        &snapshot(4, (-1, -1), CursorBitmap::transparent()),
    );
    assert_eq!(u32_at(&dst, 0), 4);
    assert_eq!(i32_at(&dst, 8), -1);
    assert_eq!(u32_at(&dst, 32), 1);
    assert_eq!(&dst[48..52], &[0, 0, 0, 0]);
}
