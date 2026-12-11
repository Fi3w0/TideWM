use super::*;

fn bitmap(tag: u8) -> Arc<CursorBitmap> {
    Arc::new(CursorBitmap::new(1, 1, 0, 0, vec![tag; 4]).unwrap())
}

fn version(commit: usize, hotspot: (i32, i32)) -> SurfaceVersion {
    SurfaceVersion {
        commit: commit.into(),
        scale: 1,
        hotspot,
    }
}

#[test]
fn a_new_slot_has_no_data() {
    let snapshot = CursorSlot::new().snapshot();
    assert_eq!(snapshot.serial, 0);
    assert_eq!(snapshot.position, (-1, -1));
    assert_eq!(snapshot.bitmap.bgra, vec![0; 4]);
}

#[test]
fn the_serial_moves_only_when_the_image_changes() {
    let slot = CursorSlot::new();
    let frame = bitmap(7);
    slot.update(ImageKey::Frame(frame.clone()), Some(frame.clone()), (3, 4));
    let first = slot.snapshot();
    assert_eq!(first.serial, 1);
    assert_eq!(first.position, (3, 4));

    // Same image, new position: the serial and bitmap stay.
    assert!(slot.has_image(&ImageKey::Frame(frame.clone())));
    slot.update(ImageKey::Frame(frame.clone()), None, (5, 6));
    let moved = slot.snapshot();
    assert_eq!(moved.serial, 1);
    assert_eq!(moved.position, (5, 6));
    assert!(Arc::ptr_eq(&moved.bitmap, &frame));

    // A different image bumps it.
    slot.update(ImageKey::Fallback, Some(bitmap(9)), (5, 6));
    assert_eq!(slot.snapshot().serial, 2);
}

#[test]
fn frame_keys_compare_by_identity_not_content() {
    let a = bitmap(1);
    let b = bitmap(1);
    assert_eq!(ImageKey::Frame(a.clone()), ImageKey::Frame(a.clone()));
    assert_ne!(ImageKey::Frame(a), ImageKey::Frame(b));
}

#[test]
fn a_surface_image_changes_with_commit_scale_or_hotspot() {
    assert_eq!(version(1, (0, 0)), version(1, (0, 0)));
    assert_ne!(version(1, (0, 0)), version(2, (0, 0)));
    assert_ne!(version(1, (0, 0)), version(1, (1, 0)));
    let mut scaled = version(1, (0, 0));
    scaled.scale = 2;
    assert_ne!(version(1, (0, 0)), scaled);
}

#[test]
fn keys_of_different_kinds_never_match() {
    let surface = ImageKey::Surface {
        surface: ObjectId::null(),
        version: version(1, (0, 0)),
    };
    assert_ne!(surface, ImageKey::Empty);
    assert_ne!(ImageKey::Fallback, ImageKey::Empty);
    assert_eq!(ImageKey::Fallback, ImageKey::Fallback);
}

#[test]
fn a_changed_key_without_a_bitmap_is_ignored() {
    let slot = CursorSlot::new();
    slot.update(ImageKey::Fallback, None, (1, 1));
    let snapshot = slot.snapshot();
    assert_eq!(snapshot.serial, 0);
    assert_eq!(snapshot.position, (1, 1));
    assert!(!slot.has_image(&ImageKey::Fallback));
}

#[test]
fn serial_wraps_without_landing_on_zero() {
    assert_eq!(next_serial(0), 1);
    assert_eq!(next_serial(1), 2);
    assert_eq!(next_serial(u32::MAX), 1);
}
