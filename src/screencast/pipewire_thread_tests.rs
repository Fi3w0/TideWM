use super::*;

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
