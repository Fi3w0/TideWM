use super::*;

const NONE: Rate = Rate { num: 0, denom: 1 };

fn fps(num: u32) -> Rate {
    Rate { num, denom: 1 }
}

#[test]
fn offered_range_follows_the_output_refresh() {
    for (refresh_mhz, offered) in [
        (60_000, 60),
        (59_951, 60),
        (143_981, 144),
        (180_000, 180),
        (240_000, 240),
        (30_000, 30),
        (500, 1),
    ] {
        let rate = StreamRate::new(Some(refresh_mhz), None);
        assert_eq!(rate.offered_fps(), offered, "{refresh_mhz} mHz");
        // Pacing never exceeds what the output really repaints.
        assert_eq!(rate.initial_pace_mhz().get(), refresh_mhz);
    }
}

#[test]
fn unknown_refresh_keeps_the_old_thirty() {
    for refresh in [None, Some(0)] {
        let rate = StreamRate::new(refresh, None);
        assert_eq!(rate.offered_fps(), FALLBACK_FPS);
        assert_eq!(rate.initial_pace_mhz().get(), 30_000);
    }
}

#[test]
fn cap_lowers_the_offer_and_the_pacing_but_never_raises_them() {
    let capped = StreamRate::new(Some(180_000), Some(60));
    assert_eq!(capped.offered_fps(), 60);
    assert_eq!(capped.initial_pace_mhz().get(), 60_000);
    assert_eq!(capped.pace_mhz(fps(144), NONE).get(), 60_000);

    let loose = StreamRate::new(Some(60_000), Some(240));
    assert_eq!(loose.offered_fps(), 60);
    assert_eq!(loose.initial_pace_mhz().get(), 60_000);

    // A fractional refresh just under a whole cap keeps its real pacing.
    let near = StreamRate::new(Some(59_951), Some(60));
    assert_eq!(near.offered_fps(), 60);
    assert_eq!(near.initial_pace_mhz().get(), 59_951);

    // An unknown refresh with a cap below thirty obeys the cap.
    assert_eq!(StreamRate::new(None, Some(15)).offered_fps(), 15);
    // Zero is not a cap.
    assert_eq!(StreamRate::new(Some(75_000), Some(0)).offered_fps(), 75);
}

#[test]
fn a_client_asking_for_sixty_on_a_fast_output_gets_sixty() {
    let rate = StreamRate::new(Some(180_000), None);
    assert_eq!(rate.pace_mhz(fps(60), NONE).get(), 60_000);
    assert_eq!(
        rate.pace_mhz(
            Rate {
                num: 60_000,
                denom: 1_001
            },
            NONE
        )
        .get(),
        59_940
    );
}

#[test]
fn a_client_cannot_raise_the_pace_above_the_limit() {
    let rate = StreamRate::new(Some(60_000), None);
    assert_eq!(rate.pace_mhz(fps(144), NONE).get(), 60_000);
    assert_eq!(rate.pace_mhz(NONE, fps(240)).get(), 60_000);
    assert_eq!(rate.pace_mhz(fps(u32::MAX), NONE).get(), 60_000);
}

#[test]
fn variable_framerate_defers_to_the_ceiling_then_to_the_limit() {
    let rate = StreamRate::new(Some(144_000), None);
    assert_eq!(rate.pace_mhz(NONE, fps(90)).get(), 90_000);
    assert_eq!(rate.pace_mhz(NONE, NONE).get(), 144_000);
    assert_eq!(
        rate.pace_mhz(Rate { num: 5, denom: 0 }, NONE).get(),
        144_000
    );
}

#[test]
fn pacing_grid_holds_at_144_and_60() {
    for (refresh_mhz, frames) in [(144_000_u32, 1_440_u128), (60_000, 600)] {
        let pace = StreamRate::new(Some(refresh_mhz), None).initial_pace_mhz();
        let mut deadline = std::time::Duration::ZERO;
        for frame in 1..=frames {
            let completed = deadline + std::time::Duration::from_micros(300);
            deadline = completed + crate::frame_clock::next_frame_delay(completed, pace);
            assert_eq!(
                deadline.as_nanos(),
                (frame * 1_000_000_000_000).div_ceil(u128::from(refresh_mhz))
            );
        }
        assert_eq!(deadline, std::time::Duration::from_secs(10));
    }
}

#[test]
fn the_configured_cap_is_published_across_threads() {
    set_configured_max_fps(Some(90));
    assert_eq!(StreamRate::for_refresh(Some(240_000)).offered_fps(), 90);
    set_configured_max_fps(None);
    assert_eq!(StreamRate::for_refresh(Some(240_000)).offered_fps(), 240);
}
