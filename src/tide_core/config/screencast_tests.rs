use super::*;

fn assign(key: &str, value: &str) -> Entry {
    Entry::Assign(key.into(), value.into())
}

#[test]
fn defaults_use_the_built_in_picker() {
    let config = ScreencastConfig::default();
    assert!(config.chooser_cmd.is_empty());
    assert!(!config.chooser_ipc);
    assert!(!config.chooser_regions);
    assert_eq!(config.chooser_timeout_ms, 120_000);
    assert!(config.restore);
    assert!(config.remember_default);
    assert_eq!(config.max_fps, None);
    assert!(config.dmabuf);
}

#[test]
fn block_sets_command_timeout_and_restore_flags() {
    let mut config = ScreencastConfig::default();
    apply_screencast_block(
        &mut config,
        &[
            assign("chooser_cmd", "  /usr/bin/my-chooser --flag  "),
            assign("chooser_ipc", "true"),
            assign("chooser_regions", "true"),
            assign("chooser_timeout", "30s"),
            assign("restore", "false"),
            assign("remember_default", "false"),
        ],
    );
    assert_eq!(config.chooser_cmd, "/usr/bin/my-chooser --flag");
    assert!(config.chooser_ipc);
    assert!(config.chooser_regions);
    assert_eq!(config.chooser_timeout_ms, 30_000);
    assert!(!config.restore);
    assert!(!config.remember_default);
}

#[test]
fn invalid_restore_booleans_keep_the_previous_values() {
    let mut config = ScreencastConfig::default();
    apply_screencast_block(
        &mut config,
        &[assign("restore", "yes"), assign("remember_default", "0")],
    );
    assert!(config.restore);
    assert!(config.remember_default);

    apply_screencast_block(
        &mut config,
        &[
            assign("restore", "false"),
            assign("remember_default", "false"),
        ],
    );
    apply_screencast_block(
        &mut config,
        &[
            assign("restore", "True"),
            assign("remember_default", "maybe"),
        ],
    );
    assert!(!config.restore);
    assert!(!config.remember_default);
}

#[test]
fn timeout_is_clamped_and_bad_values_keep_the_previous_one() {
    let mut config = ScreencastConfig::default();
    apply_screencast_block(&mut config, &[assign("chooser_timeout", "10ms")]);
    assert_eq!(config.chooser_timeout_ms, 1_000);
    apply_screencast_block(&mut config, &[assign("chooser_timeout", "20m")]);
    assert_eq!(config.chooser_timeout_ms, 600_000);
    apply_screencast_block(&mut config, &[assign("chooser_timeout", "soon")]);
    assert_eq!(config.chooser_timeout_ms, 600_000);
    apply_screencast_block(&mut config, &[assign("chooser_timeout", "0")]);
    assert_eq!(config.chooser_timeout_ms, 600_000);
}

#[test]
fn wave_block_lowers_into_the_config() {
    let entries = crate::wave::evaluate(
        "screencast {\n chooser_cmd = \"sh -c 'echo hi'\"\n chooser_ipc = true\n chooser_timeout = 5s\n restore = false\n remember_default = false\n}\n",
        std::path::Path::new("screencast.wave"),
    )
    .unwrap();
    let raw = super::super::lower_entries(&entries);
    let (config, warnings) = super::super::Config::from_raw(raw);
    assert_eq!(config.screencast.chooser_cmd, "sh -c 'echo hi'");
    assert!(config.screencast.chooser_ipc);
    assert_eq!(config.screencast.chooser_timeout_ms, 5_000);
    assert!(!config.screencast.restore);
    assert!(!config.screencast.remember_default);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn max_fps_accepts_one_to_a_thousand_and_keeps_the_previous_value_otherwise() {
    let mut config = ScreencastConfig::default();
    apply_screencast_block(&mut config, &[assign("max_fps", "60")]);
    assert_eq!(config.max_fps, Some(60));
    for bad in ["0", "1001", "-5", "fast", "59.9", ""] {
        apply_screencast_block(&mut config, &[assign("max_fps", bad)]);
        assert_eq!(config.max_fps, Some(60), "{bad:?} must be ignored");
    }
    apply_screencast_block(&mut config, &[assign("max_fps", "1")]);
    assert_eq!(config.max_fps, Some(1));
    apply_screencast_block(&mut config, &[assign("max_fps", "1000")]);
    assert_eq!(config.max_fps, Some(1_000));
}

#[test]
fn max_fps_lowers_from_a_wave_block() {
    let entries = crate::wave::evaluate(
        "screencast {\n max_fps = 120\n}\n",
        std::path::Path::new("screencast.wave"),
    )
    .unwrap();
    let raw = super::super::lower_entries(&entries);
    let (config, warnings) = super::super::Config::from_raw(raw);
    assert_eq!(config.screencast.max_fps, Some(120));
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn dmabuf_switch_parses_and_invalid_values_keep_the_previous_one() {
    let mut config = ScreencastConfig::default();
    apply_screencast_block(&mut config, &[assign("dmabuf", "false")]);
    assert!(!config.dmabuf);

    apply_screencast_block(&mut config, &[assign("dmabuf", "banana")]);
    assert!(!config.dmabuf);

    apply_screencast_block(&mut config, &[assign("dmabuf", "true")]);
    assert!(config.dmabuf);

    apply_screencast_block(&mut config, &[assign("dmabuf", "banana")]);
    assert!(config.dmabuf);
}
