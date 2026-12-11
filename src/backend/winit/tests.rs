use super::*;

fn output() -> Output {
    let output = Output::new(
        "test".into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "test".into(),
            model: "test".into(),
            serial_number: "test".into(),
        },
    );
    replace_nested_mode(
        &output,
        Mode {
            size: (1280, 800).into(),
            refresh: 60_000,
        },
        Some(smithay::output::Scale::Fractional(1.25)),
    );
    output
}

#[test]
fn same_size_same_scale_monitor_move_updates_current_and_preferred_rate() {
    let output = output();
    let size = output.current_mode().unwrap().size;
    for refresh in [144_000, 59_940, 500_000, 60_000] {
        assert!(update_host_refresh(&output, valid_refresh(Some(refresh))));
        let mode = output.current_mode().unwrap();
        assert_eq!(mode.refresh, refresh as i32);
        assert_eq!(mode.size, size);
        assert_eq!(output.current_scale().fractional_scale(), 1.25);
        assert_eq!(output.preferred_mode(), Some(mode));
        assert_eq!(output.modes(), [mode]);
        assert!(!update_host_refresh(&output, valid_refresh(Some(refresh))));
    }
}

#[test]
fn missing_or_invalid_monitor_data_retains_last_known_refresh() {
    let output = output();
    assert!(update_host_refresh(&output, valid_refresh(Some(75_437))));
    let mode = output.current_mode().unwrap();
    for reported in [None, Some(0), Some(u32::MAX)] {
        assert!(!update_host_refresh(&output, valid_refresh(reported)));
        assert_eq!(output.current_mode(), Some(mode));
        assert_eq!(output.preferred_mode(), Some(mode));
        assert_eq!(output.modes(), [mode]);
    }
    assert_eq!(valid_refresh(Some(24_000)), Some(24_000));
    assert_eq!(valid_refresh(Some(500_000)), Some(500_000));
}
