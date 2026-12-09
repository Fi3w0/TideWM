use super::super::*;

fn parse(combo: &str, action: &str) -> (Option<Keybind>, Vec<String>) {
    let mut warnings = Vec::new();
    let bind = parse_keybind(combo, action, false, &mut warnings);
    (bind, warnings)
}

fn eval_config(source: &str) -> (Config, Vec<String>) {
    let entries =
        crate::wave::evaluate(source, std::path::Path::new("test.wave")).expect("evaluates");
    let (raw, mut warnings) = warnings::capture(|| lower_entries(&entries));
    let (config, from_raw_warnings) = Config::from_raw(raw);
    warnings.extend(from_raw_warnings);
    (config, warnings)
}

#[test]
fn parse_keybind_accepts_hold_suffix_and_strips_it_from_combo() {
    let (bind, warnings) = parse("Super+Q:hold", "quit");
    let bind = bind.expect("Super+Q:hold should parse");
    assert_eq!(bind.combo, "Super+Q");
    assert_eq!(bind.hold, Some(BindHold { delay_ms: None }));
    assert_eq!(bind.effective_hold_ms(400), Some(400));
    assert_eq!(bind.effective_hold_ms(650), Some(650));
    assert!(warnings.is_empty(), "{warnings:?}");

    let (custom, warnings) = parse("Super+Q:hold=800", "quit");
    let custom = custom.expect("Super+Q:hold=800 should parse");
    assert_eq!(custom.combo, "Super+Q");
    assert_eq!(
        custom.hold,
        Some(BindHold {
            delay_ms: Some(800)
        })
    );
    assert_eq!(custom.effective_hold_ms(400), Some(800));
    assert!(warnings.is_empty(), "{warnings:?}");

    for (combo, expected) in [
        ("Super+Q:HOLD", None),
        ("Super+Q:HoLd=100", Some(100)),
        ("Super+Q:HOLD=5000", Some(5000)),
    ] {
        let (bind, warnings) = parse(combo, "quit");
        let bind = bind.unwrap_or_else(|| panic!("{combo} should parse"));
        assert_eq!(bind.combo, "Super+Q", "{combo}");
        assert_eq!(bind.hold, Some(BindHold { delay_ms: expected }), "{combo}");
        assert!(warnings.is_empty(), "{combo}: {warnings:?}");
    }

    let (tap, warnings) = parse("Super+Q", "close-window");
    let tap = tap.expect("Super+Q should parse");
    assert_eq!(tap.combo, "Super+Q");
    assert_eq!(tap.hold, None);
    assert_eq!(tap.effective_hold_ms(400), None);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn parse_keybind_rejects_invalid_hold_suffixes_with_warning() {
    for combo in [
        "Super+Q:hold=50",
        "Super+Q:hold=9000",
        "Super+Q:hold=abc",
        "Super+Q:hold=",
        "Super+Q:hold= 400",
        "Super+Q:hold=+400",
        "Super+Q:foo",
        "Super+Q:",
        "Super+Q:hold:extra",
    ] {
        let (bind, warnings) = parse(combo, "quit");
        assert!(bind.is_none(), "{combo} should be rejected");
        assert!(
            !warnings.is_empty(),
            "{combo} should push a warning when rejected"
        );
    }
}

#[test]
fn wave_keeps_tap_and_hold_binds_together_and_supports_modes() {
    let (config, warnings) = eval_config(
        "bind Super+Q { close-window }\n\
         bind Super+Q:hold { quit }\n\
         mode nav {\n\
           bind Q:hold=500 { exit-mode }\n\
         }\n",
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(config.keybinds.len(), 2);

    let tap = config
        .keybinds
        .iter()
        .find(|b| b.hold.is_none())
        .expect("tap bind");
    let hold = config
        .keybinds
        .iter()
        .find(|b| b.hold.is_some())
        .expect("hold bind");
    assert_eq!(tap.combo, "Super+Q");
    assert_eq!(tap.action_text, "close-window");
    assert_eq!(hold.combo, "Super+Q");
    assert_eq!(hold.action_text, "quit");
    assert_eq!(hold.hold, Some(BindHold { delay_ms: None }));

    let nav = config.modes.get("nav").expect("nav mode");
    assert_eq!(nav.len(), 1);
    assert_eq!(nav[0].combo, "Q");
    assert_eq!(
        nav[0].hold,
        Some(BindHold {
            delay_ms: Some(500)
        })
    );
    assert_eq!(nav[0].effective_hold_ms(config.input.hold_delay), Some(500));
}

#[test]
fn input_hold_delay_parses_defaults_and_warns_on_invalid() {
    assert_eq!(InputConfig::default().hold_delay, DEFAULT_HOLD_DELAY_MS);
    assert_eq!(DEFAULT_HOLD_DELAY_MS, 400);

    let (config, warnings) = eval_config("input {\n  hold_delay = 600\n}\n");
    assert_eq!(config.input.hold_delay, 600);
    assert!(warnings.is_empty(), "{warnings:?}");

    for bad in ["50", "5001", "abc"] {
        let (config, warnings) = eval_config(&format!("input {{\n  hold_delay = {bad}\n}}\n"));
        assert_eq!(config.input.hold_delay, 400, "hold_delay={bad}");
        assert!(
            warnings.iter().any(|w| w.contains("hold_delay")),
            "hold_delay={bad}: {warnings:?}"
        );
    }
}
