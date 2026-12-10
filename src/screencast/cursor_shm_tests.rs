use super::*;

fn layout(width: usize, height: usize, stride: usize, offset: usize) -> ShmLayout {
    ShmLayout {
        offset,
        width,
        height,
        stride,
        opaque: false,
    }
}

#[test]
fn copies_rows_and_skips_stride_padding_and_the_offset() {
    // Offset 2, two rows of two pixels, stride 12 (4 bytes of padding).
    let mut pool = vec![0u8; 2 + 12 + 8];
    for (i, byte) in pool.iter_mut().enumerate().skip(2) {
        *byte = i as u8;
    }
    let bitmap = bitmap_from_shm(&pool, layout(2, 2, 12, 2), (1, 0)).unwrap();
    assert_eq!((bitmap.width, bitmap.height), (2, 2));
    assert_eq!((bitmap.hot_x, bitmap.hot_y), (1, 0));
    assert_eq!(&bitmap.bgra[..8], &pool[2..10]);
    assert_eq!(&bitmap.bgra[8..], &pool[14..22]);
}

#[test]
fn xrgb_pixels_become_opaque() {
    let pool = vec![1, 2, 3, 0, 4, 5, 6, 0];
    let mut xrgb = layout(2, 1, 8, 0);
    xrgb.opaque = true;
    let bitmap = bitmap_from_shm(&pool, xrgb, (0, 0)).unwrap();
    assert_eq!(bitmap.bgra, vec![1, 2, 3, 255, 4, 5, 6, 255]);
    // Argb keeps what the client wrote.
    let bitmap = bitmap_from_shm(&pool, layout(2, 1, 8, 0), (0, 0)).unwrap();
    assert_eq!(bitmap.bgra, pool);
}

#[test]
fn rejects_layouts_that_reach_outside_the_pool() {
    let pool = vec![0u8; 64];
    assert!(bitmap_from_shm(&pool, layout(4, 4, 16, 0), (0, 0)).is_some());
    // One byte short, offset past the end, stride too small.
    assert!(bitmap_from_shm(&pool, layout(4, 4, 16, 1), (0, 0)).is_none());
    assert!(bitmap_from_shm(&pool, layout(4, 4, 16, 65), (0, 0)).is_none());
    assert!(bitmap_from_shm(&pool, layout(4, 4, 15, 0), (0, 0)).is_none());
    assert!(bitmap_from_shm(&pool, layout(4, 5, 16, 0), (0, 0)).is_none());
}

#[test]
fn rejects_empty_oversized_and_overflowing_sizes() {
    let pool = vec![0u8; 64];
    assert!(bitmap_from_shm(&pool, layout(0, 4, 16, 0), (0, 0)).is_none());
    assert!(bitmap_from_shm(&pool, layout(4, 0, 16, 0), (0, 0)).is_none());
    assert!(bitmap_from_shm(&pool, layout(257, 1, 1028, 0), (0, 0)).is_none());
    assert!(bitmap_from_shm(&pool, layout(1, 257, 4, 0), (0, 0)).is_none());
    assert!(bitmap_from_shm(&pool, layout(2, 2, usize::MAX, 0), (0, 0)).is_none());
    assert!(bitmap_from_shm(&pool, layout(2, 2, 8, usize::MAX), (0, 0)).is_none());
}
