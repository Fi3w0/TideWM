use super::super::*;

fn parse(combo: &str, action: &str) -> (Option<WheelBind>, Vec<String>) {
    let mut warnings = Vec::new();
    let bind = parse_wheel_bind(combo, action, &mut warnings);
    (bind, warnings)
}

fn ok(combo: &str, action: &str) -> WheelBind {
    let (bind, warnings) = parse(combo, action);
    assert!(warnings.is_empty(), "{combo}: {warnings:?}");
    bind.unwrap_or_else(|| panic!("{combo} should parse"))
}

fn skipped(combo: &str, action: &str, needle: &str) {
    let (bind, warnings) = parse(combo, action);
    assert!(bind.is_none(), "{combo} should be skipped");
    assert_eq!(warnings.len(), 1, "{combo}: {warnings:?}");
    assert!(warnings[0].contains(needle), "{combo}: {warnings:?}");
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
fn every_direction_parses_with_either_spelling() {
    for (name, direction) in [
        ("WheelUp", WheelDirection::Up),
        ("wheeldown", WheelDirection::Down),
        ("WHEELLEFT", WheelDirection::Left),
        ("WheelRight", WheelDirection::Right),
        ("WheelScrollUp", WheelDirection::Up),
        ("wheelscrollright", WheelDirection::Right),
    ] {
        let bind = ok(&format!("Super+{name}"), "close-window");
        assert_eq!(bind.direction, direction, "{name}");
        assert_eq!(bind.combo, format!("Super+{name}"));
        assert!(bind.mods.logo && !bind.mods.alt);
        assert_eq!(bind.flags, BindFlags::default());
    }
    assert_eq!(WheelDirection::Left.as_str(), "left");
}

#[test]
fn flags_land_on_the_bind_and_leave_the_combo_alone() {
    let bind = ok("Ctrl+Alt+WheelDown:locked:cooldown=150", "close-window");
    assert_eq!(bind.combo, "Ctrl+Alt+WheelDown");
    assert!(bind.flags.locked);
    assert_eq!(bind.flags.cooldown_ms, Some(150));
    assert!(bind.mods.ctrl && bind.mods.alt);
}

#[test]
fn a_bare_wheel_unknown_flags_and_bad_names_are_skipped() {
    skipped("WheelUp", "close-window", "needs at least one modifier");
    skipped(
        "Super+WheelUp:release",
        "close-window",
        "Unknown wheel bind suffix",
    );
    skipped(
        "Super+WheelUp:hold",
        "close-window",
        "Unknown wheel bind suffix",
    );
    skipped(
        "Super+WheelUp:cooldown=0",
        "close-window",
        "Invalid cooldown",
    );
    skipped(
        "Super+WheelSideways",
        "close-window",
        "Unknown wheel direction",
    );
    skipped(
        "Super+P+WheelUp",
        "close-window",
        "modifiers plus one wheel direction",
    );
    skipped("Super+WheelUp", "frobnicate", "Unknown action");
}

#[test]
fn is_wheel_combo_tells_wheels_from_keys_and_buttons() {
    assert!(is_wheel_combo("Super+WheelUp"));
    assert!(is_wheel_combo("Super+wheeldown:locked"));
    assert!(is_wheel_combo("Super+WheelNope"));
    assert!(!is_wheel_combo("Super+Q"));
    assert!(!is_wheel_combo("Super+BTN_LEFT"));
}

#[test]
fn wave_wheel_binds_land_in_their_own_table_and_not_in_modes() {
    let (config, warnings) = eval_config(
        "@mod = SUPER\n\
         bind $mod+Q { close-window }\n\
         bind $mod+WheelUp { workspace-up }\n\
         bind $mod+WheelDown:cooldown=200 { workspace-down }\n\
         mode nav {\n\
           bind $mod+WheelLeft { close-window }\n\
         }\n",
    );
    assert_eq!(config.keybinds.len(), 1);
    assert_eq!(config.wheel_binds.len(), 2);
    assert_eq!(config.wheel_binds[0].direction, WheelDirection::Down);
    assert_eq!(config.wheel_binds[0].flags.cooldown_ms, Some(200));
    assert_eq!(config.wheel_binds[1].direction, WheelDirection::Up);
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("wheel binds are top level only")),
        "{warnings:?}"
    );
    assert!(config.modes.get("nav").is_none_or(|binds| binds.is_empty()));
}
