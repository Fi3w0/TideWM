use super::*;

#[test]
fn refresh_retry_period_comes_from_the_live_mode() {
    let output = Output::new(
        "test".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "test".to_string(),
            model: "test".to_string(),
            serial_number: "test".to_string(),
        },
    );
    for refresh in [59_940, 60_000, 119_880, 165_000] {
        output.change_current_state(
            Some(Mode {
                // Deliberately arbitrary: scheduling must not depend on a
                // familiar monitor resolution.
                size: (37, 23).into(),
                refresh,
            }),
            None,
            None,
            None,
        );

        assert_eq!(
            output_refresh_period(&output),
            Duration::from_nanos(1_000_000_000_000 / refresh as u64)
        );
    }
    for invalid in [0, -1] {
        output.change_current_state(
            Some(Mode {
                size: (37, 23).into(),
                refresh: invalid,
            }),
            None,
            None,
            None,
        );
        assert_eq!(live_output_refresh_period(&output), None);
    }
}

#[test]
fn idle_estimated_vblank_does_not_render_another_empty_frame() {
    // Damage requested while the timer waited, or an animation left
    // running by the previous frame, renders once at the estimate.
    assert!(estimated_vblank_renders(true, false));
    // Nothing queued: the empty frame that armed the timer was the last
    // one until something requests a redraw.
    assert!(!estimated_vblank_renders(false, false));
    assert!(!estimated_vblank_renders(true, true));
    assert!(!estimated_vblank_renders(false, true));
}

#[test]
fn estimated_vblank_wait_blocks_immediate_redraw() {
    assert!(surface_redraw_ready(true, false, false));
    assert!(!surface_redraw_ready(true, true, false));
    assert!(!surface_redraw_ready(true, false, true));
    assert!(!surface_redraw_ready(false, false, false));
}
