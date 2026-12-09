use super::*;

#[test]
fn memfd_buffer_sizes_saturate_instead_of_overflowing() {
    assert_eq!(memfd_buffer_layout(1920, 1080), (1920 * 1080 * 4, 1920 * 4));
    assert_eq!(memfd_buffer_layout(0, 0), (0, 0));
    assert_eq!(memfd_buffer_layout(20_000, 30_000), (i32::MAX, 80_000));
    assert_eq!(
        memfd_buffer_layout(u32::MAX, u32::MAX),
        (i32::MAX, i32::MAX)
    );
}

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

const THIRTY: std::num::NonZeroU32 = std::num::NonZeroU32::new(30_000).unwrap();

#[test]
fn rational_frame_grid_does_not_accumulate_rounding_or_work_time() {
    for millihertz in [30_000_u32, 59_951, 60_000, 144_000, 180_000] {
        let rate = std::num::NonZeroU32::new(millihertz).unwrap();
        let mut deadline = Duration::ZERO;
        for frame in 1..=300 {
            // Simulate producer work after each deadline, without sleeping.
            let completed = deadline + Duration::from_millis(2);
            deadline = completed + next_frame_delay(completed, rate);
            assert_eq!(
                deadline.as_nanos(),
                (frame * 1_000_000_000_000_u128).div_ceil(u128::from(millihertz))
            );
        }
    }
}

#[test]
fn overdue_frames_skip_to_a_future_boundary_without_a_burst() {
    for elapsed in [
        Duration::ZERO,
        Duration::from_millis(534),
        Duration::from_secs(60 * 60 * 24 * 365),
        Duration::new(u64::MAX, 999_999_999),
    ] {
        let delay = next_frame_delay(elapsed, THIRTY);
        assert!(!delay.is_zero());
        assert!(delay <= Duration::from_nanos(1_000_000_000_u64.div_ceil(30)));
    }
    let elapsed = Duration::from_millis(534);
    assert_eq!(
        elapsed + next_frame_delay(elapsed, THIRTY),
        Duration::from_nanos(566_666_667)
    );
}
