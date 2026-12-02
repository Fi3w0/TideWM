use super::*;

#[test]
fn mouse_block_lowers_pointer_libinput_settings() {
    let raw = lower_entries(&[waves::Entry::Block(
        "input".into(),
        "".into(),
        vec![waves::Entry::Block(
            "mouse".into(),
            "".into(),
            vec![
                waves::Entry::Assign("accel_profile".into(), "flat".into()),
                waves::Entry::Assign("accel_speed".into(), "-0.5".into()),
                waves::Entry::Assign("natural_scroll".into(), "true".into()),
                waves::Entry::Assign("scroll_method".into(), "on-button-down".into()),
            ],
        )],
    )]);

    let config = Config::from_raw(raw).0;
    assert_eq!(config.input.mouse.accel_profile.as_deref(), Some("flat"));
    assert_eq!(config.input.mouse.accel_speed, Some(-0.5));
    assert_eq!(config.input.mouse.natural_scroll, Some(true));
    assert_eq!(
        config.input.mouse.scroll_method.as_deref(),
        Some("on-button-down")
    );
    assert!(config.input.touchpad.natural_scroll.is_none());
}

#[test]
fn mouse_block_rejects_out_of_range_and_non_finite_accel() {
    let mut input = InputConfig::default();
    apply_input_block(
        &mut input,
        &[waves::Entry::Block(
            "mouse".into(),
            "".into(),
            vec![
                waves::Entry::Assign("accel_speed".into(), "2".into()),
                waves::Entry::Assign("left_handed".into(), "true".into()),
                waves::Entry::Assign("accel_speed".into(), "NaN".into()),
                waves::Entry::Assign("middle_emulation".into(), "true".into()),
                waves::Entry::Assign("accel_speed".into(), "-1.5".into()),
                waves::Entry::Assign("unknown_key".into(), "1".into()),
            ],
        )],
    );

    assert!(input.mouse.accel_speed.is_none());
    assert_eq!(input.mouse.left_handed, Some(true));
    assert_eq!(input.mouse.middle_emulation, Some(true));
}

#[test]
fn numlock_lowers_to_true_and_defaults_off() {
    let enabled = lower_entries(&[waves::Entry::Block(
        "input".into(),
        "".into(),
        vec![waves::Entry::Assign("numlock".into(), "true".into())],
    )]);
    assert!(Config::from_raw(enabled).0.input.numlock);

    let absent = lower_entries(&[waves::Entry::Block("input".into(), "".into(), vec![])]);
    assert!(!Config::from_raw(absent).0.input.numlock);

    let invalid = lower_entries(&[waves::Entry::Block(
        "input".into(),
        "".into(),
        vec![waves::Entry::Assign("numlock".into(), "banana".into())],
    )]);
    assert!(!Config::from_raw(invalid).0.input.numlock);
}

#[test]
fn device_blocks_fold_libinput_overrides_in_order() {
    let device = |body| waves::Entry::Block("device".into(), "Mouse".into(), body);
    let assign = |key: &str, value: &str| waves::Entry::Assign(key.into(), value.into());
    let raw = lower_entries(&[waves::Entry::Block(
        "input".into(),
        "".into(),
        vec![
            device(vec![
                assign("accel_speed", "-0.25"),
                assign("accel_profile", "flat"),
                assign("natural_scroll", "false"),
                assign("left_handed", "false"),
                assign("middle_emulation", "false"),
                assign("enabled", "true"),
            ]),
            device(vec![
                assign("accel_speed", "0.5"),
                assign("accel_profile", "adaptive"),
                assign("natural_scroll", "true"),
                assign("left_handed", "true"),
                assign("middle_emulation", "true"),
                assign("enabled", "false"),
            ]),
            device(vec![assign("accel_speed", "0.75")]),
        ],
    )]);

    let mouse = raw.input.resolve_device("Mouse");
    assert_eq!(mouse.accel_speed, Some(0.75));
    assert_eq!(mouse.accel_profile.as_deref(), Some("adaptive"));
    assert_eq!(mouse.natural_scroll, Some(true));
    assert_eq!(mouse.left_handed, Some(true));
    assert_eq!(mouse.middle_emulation, Some(true));
    assert_eq!(mouse.enabled, Some(false));

    let unknown = raw.input.resolve_device("Other Mouse");
    assert_eq!(unknown.accel_speed, None);
    assert_eq!(unknown.accel_profile, None);
    assert_eq!(unknown.natural_scroll, None);
    assert_eq!(unknown.left_handed, None);
    assert_eq!(unknown.middle_emulation, None);
    assert_eq!(unknown.enabled, None);
}

#[test]
fn device_blocks_ignore_invalid_accel_speed() {
    let raw = lower_entries(&[waves::Entry::Block(
        "input".into(),
        "".into(),
        vec![waves::Entry::Block(
            "device".into(),
            "Mouse".into(),
            vec![
                waves::Entry::Assign("accel_speed".into(), "2".into()),
                waves::Entry::Assign("left_handed".into(), "true".into()),
                waves::Entry::Assign("accel_speed".into(), "NaN".into()),
                waves::Entry::Assign("middle_emulation".into(), "true".into()),
            ],
        )],
    )]);

    let mouse = raw.input.resolve_device("Mouse");
    assert_eq!(mouse.accel_speed, None);
    assert_eq!(mouse.left_handed, Some(true));
    assert_eq!(mouse.middle_emulation, Some(true));
}
