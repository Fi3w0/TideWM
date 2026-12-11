use super::*;

fn key(combo: &str) -> KeyCombo<'_> {
    split_key_flags(combo).unwrap_or_else(|err| panic!("{combo}: {err}"))
}

#[test]
fn a_plain_combo_has_default_flags() {
    let parsed = key("Super+Q");
    assert_eq!(parsed.base, "Super+Q");
    assert_eq!(parsed.hold, None);
    assert_eq!(parsed.flags, BindFlags::default());
}

#[test]
fn flags_stack_in_any_order_and_are_case_insensitive() {
    for combo in [
        "XF86AudioMute:locked:cooldown=250",
        "XF86AudioMute:COOLDOWN=250:Locked",
    ] {
        let parsed = key(combo);
        assert_eq!(parsed.base, "XF86AudioMute");
        assert!(parsed.flags.locked && !parsed.flags.release && !parsed.flags.repeat);
        assert_eq!(parsed.flags.cooldown_ms, Some(250));
    }
    let parsed = key("Alt_L:release");
    assert!(parsed.flags.release && parsed.hold.is_none());
    let parsed = key("Super+H:repeat:locked");
    assert!(parsed.flags.repeat && parsed.flags.locked);
    let parsed = key("Super+Q:hold=800");
    assert_eq!(
        parsed.hold,
        Some(BindHold {
            delay_ms: Some(800)
        })
    );
}

#[test]
fn bad_flags_name_the_combo_in_the_warning() {
    for combo in [
        "Super+Q:cooldown=0",
        "Super+Q:cooldown=10001",
        "Super+Q:cooldown=",
        "Super+Q:cooldown=-5",
        "Super+Q:cooldown=abc",
        "Super+Q:release:release",
        "Super+Q:locked:locked",
        "Super+Q:repeat:repeat",
        "Super+Q:cooldown=5:cooldown=6",
        "Super+Q:hold:hold",
        "Super+Q:hold:release",
        "Super+Q:hold:repeat",
        "Super+Q:hold:locked",
        "Super+Q:hold:cooldown=100",
        "Super+Q:release:repeat",
        "Super+Q:click",
        "Super+Q:",
        "Super+Q::locked",
    ] {
        let err = split_key_flags(combo).expect_err(combo);
        assert!(err.contains(combo), "{combo}: {err}");
    }
}

#[test]
fn wheel_flags_take_locked_and_cooldown_only() {
    let (base, flags) = split_wheel_flags("Super+WheelUp:locked:cooldown=120").unwrap();
    assert_eq!(base, "Super+WheelUp");
    assert!(flags.locked);
    assert_eq!(flags.cooldown_ms, Some(120));
    let (base, flags) = split_wheel_flags("Super+WheelUp").unwrap();
    assert_eq!((base, flags), ("Super+WheelUp", BindFlags::default()));
    for combo in [
        "Super+WheelUp:hold",
        "Super+WheelUp:release",
        "Super+WheelUp:repeat",
        "Super+WheelUp:cooldown=0",
        "Super+WheelUp:locked:locked",
    ] {
        assert!(split_wheel_flags(combo).is_err(), "{combo}");
    }
}

#[test]
fn a_parsed_keybind_carries_its_flags_and_keeps_the_combo() {
    let bind =
        crate::config::Config::test_keybind("Super+H:repeat:locked:cooldown=40", "close-window");
    assert_eq!(bind.combo, "Super+H");
    assert!(bind.flags.repeat && bind.flags.locked && !bind.flags.release);
    assert_eq!(bind.flags.cooldown_ms, Some(40));
    assert!(bind.hold.is_none());
    let release = crate::config::Config::test_keybind("Alt_L:release", "close-window");
    assert!(release.flags.release);
    assert_eq!(release.combo, "Alt_L");
    let plain = crate::config::Config::test_keybind("Super+H", "close-window");
    assert_eq!(plain.flags, BindFlags::default());
}

#[test]
fn wave_binds_with_stacked_flags_land_in_top_level_and_mode_tables() {
    let entries = crate::wave::evaluate(
        "bind XF86AudioMute:locked:cooldown=250 { spawn:true }\n\
         bind Alt_L:release { close-window }\n\
         bind Alt_L:hold:release { close-window }\n\
         mode nav {\n  bind H:repeat { exit-mode }\n}\n",
        std::path::Path::new("test.wave"),
    )
    .expect("evaluates");
    let (raw, mut warnings) =
        super::super::warnings::capture(|| super::super::lower_entries(&entries));
    let (config, from_raw) = super::super::Config::from_raw(raw);
    warnings.extend(from_raw);
    // The clashing hold+release bind is skipped with one warning.
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("cannot combine"), "{warnings:?}");
    assert_eq!(config.keybinds.len(), 2);
    let mute = config
        .keybinds
        .iter()
        .find(|bind| bind.combo == "XF86AudioMute")
        .unwrap();
    assert!(mute.flags.locked);
    assert_eq!(mute.flags.cooldown_ms, Some(250));
    assert!(config.keybinds.iter().any(|bind| bind.flags.release));
    assert!(config.modes["nav"][0].flags.repeat);
}

#[test]
fn repeat_beside_a_hold_on_the_same_chord_is_dropped_with_a_warning() {
    let entries = crate::wave::evaluate(
        "bind Super+H:repeat { workspace-down }\n\
         bind Super+H:hold { quit }\n\
         bind Super+J:repeat { workspace-down }\n\
         mode nav {\n  bind K:repeat { exit-mode }\n  bind K:hold { exit-mode }\n}\n",
        std::path::Path::new("test.wave"),
    )
    .expect("evaluates");
    let (raw, mut warnings) =
        super::super::warnings::capture(|| super::super::lower_entries(&entries));
    let (config, from_raw) = super::super::Config::from_raw(raw);
    warnings.extend(from_raw);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings.iter().all(|w| w.contains(":repeat is ignored")));
    let repeat_of = |combo: &str| {
        config
            .keybinds
            .iter()
            .find(|bind| bind.combo == combo && bind.hold.is_none())
            .unwrap()
            .flags
            .repeat
    };
    assert!(!repeat_of("Super+H"), "dropped beside the hold bind");
    assert!(repeat_of("Super+J"), "a lone repeat bind keeps it");
    assert!(!config.modes["nav"].iter().any(|bind| bind.flags.repeat));
}
