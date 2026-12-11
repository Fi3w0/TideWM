use super::*;

#[test]
fn missing_or_incomplete_capture_never_publishes_video_or_changes_pixels() {
    let mut destination = [0xa5; 16];
    assert_eq!(copy_shm_frame(None, 2, 2, &mut destination), 0);
    for (width, height, stride, len) in [
        (3, 2, 12, 24),
        (2, 3, 8, 24),
        (2, 2, 7, 16),
        (2, 2, 8, 15),
        (u32::MAX, u32::MAX, u32::MAX, 0),
    ] {
        let frame = ScreencastFrame {
            pixels: vec![1; len],
            width,
            height,
            stride,
        };
        assert_eq!(copy_shm_frame(Some(&frame), 2, 2, &mut destination), 0);
        assert_eq!(destination, [0xa5; 16]);
    }
    let frame = ScreencastFrame {
        pixels: vec![1; 16],
        width: 2,
        height: 2,
        stride: 8,
    };
    assert_eq!(
        copy_shm_frame(Some(&frame), 2, 2, &mut destination[..15]),
        0
    );
    assert_eq!(destination, [0xa5; 16]);
    assert_eq!(copy_shm_frame(Some(&frame), 0, 2, &mut destination), 0);
}

#[test]
fn complete_capture_copies_padded_rows_and_accepts_real_black_images() {
    let frame = ScreencastFrame {
        pixels: vec![
            1, 2, 3, 4, 5, 6, 7, 8, 99, 99, 99, 99, 9, 10, 11, 12, 13, 14, 15, 16,
        ],
        width: 2,
        height: 2,
        stride: 12,
    };
    let mut destination = [0xa5; 20];
    assert_eq!(copy_shm_frame(Some(&frame), 2, 2, &mut destination), 16);
    assert_eq!(
        destination[..16],
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
    );
    assert_eq!(destination[16..], [0xa5; 4]);
    let black = ScreencastFrame {
        pixels: vec![0; 16],
        width: 2,
        height: 2,
        stride: 8,
    };
    assert_eq!(copy_shm_frame(Some(&black), 2, 2, &mut destination), 16);
    assert_eq!(destination[..16], [0; 16]);
}
