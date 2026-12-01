use super::*;

fn parse(combo: &str, action: &str) -> (Option<Keybind>, Vec<String>) {
    let mut warnings = Vec::new();
    let bind = parse_keybind(combo, action, false, &mut warnings);
    (bind, warnings)
}

fn keysym(name: &str) -> Keysym {
    xkb::keysym_from_name(name, xkb::KEYSYM_CASE_INSENSITIVE)
}

fn mods(ctrl: bool, alt: bool, shift: bool, logo: bool) -> Mods {
    Mods {
        ctrl,
        alt,
        shift,
        logo,
    }
}

#[test]
fn parse_keybind_accepts_super_spellings_and_lowercases_the_key() {
    for combo in ["Super+Q", "super+q", "SUPER+Q", "Mod4+Q", "Logo+Q"] {
        let (bind, warnings) = parse(combo, "close-window");
        let bind = bind.unwrap_or_else(|| panic!("parse_keybind({combo:?})"));
        assert_eq!(bind.mods, mods(false, false, false, true), "{combo}");
        assert_eq!(bind.keysym, keysym("q"), "{combo}");
        assert!(bind.held_keysyms.is_empty(), "{combo}");
        assert_eq!(format!("{:?}", bind.action), "CloseWindow", "{combo}");
        assert!(warnings.is_empty(), "{combo}: {warnings:?}");
    }
}

#[test]
fn parse_keybind_accepts_every_modifier_name() {
    let (bind, warnings) = parse("Ctrl+Shift+Alt+Super+Return", "close-window");
    let bind = bind.unwrap_or_else(|| panic!("parse_keybind(\"Ctrl+Shift+Alt+Super+Return\")"));
    assert_eq!(bind.mods, mods(true, true, true, true));
    assert_eq!(bind.keysym, keysym("Return"));
    assert!(warnings.is_empty(), "{warnings:?}");

    let (bind, _) = parse("Control+X", "close-window");
    let bind = bind.unwrap_or_else(|| panic!("parse_keybind(\"Control+X\")"));
    assert_eq!(bind.mods, mods(true, false, false, false));

    let (bind, _) = parse("Alt+Tab", "close-window");
    let bind = bind.unwrap_or_else(|| panic!("parse_keybind(\"Alt+Tab\")"));
    assert_eq!(bind.mods, mods(false, true, false, false));
}

#[test]
fn parse_keybind_has_no_mod1_spelling() {
    // `parse_modifiers` accepts `mod1`, but `parse_keybind` has no arm for
    // it. The last ordinary part (`Tab`) becomes the trigger key, so
    // `mod1` is treated as an ordinary helper key and skipped. Pinned as
    // the current contract; see the batch report for the inconsistency.
    let (bind, warnings) = parse("Mod1+Tab", "close-window");
    assert!(bind.is_none());
    assert!(
        warnings.iter().any(|w| w.contains("helper key")),
        "{warnings:?}"
    );
}

#[test]
fn parse_keybind_accepts_bare_keys() {
    for combo in ["Escape", "F5"] {
        let (bind, warnings) = parse(combo, "close-window");
        let bind = bind.unwrap_or_else(|| panic!("parse_keybind({combo:?})"));
        assert_eq!(bind.mods, Mods::default(), "{combo}");
        assert_eq!(bind.keysym, keysym(combo), "{combo}");
        assert!(warnings.is_empty(), "{combo}: {warnings:?}");
    }
}

#[test]
fn parse_keybind_rejects_combos_without_a_key() {
    // `Super+` splits into a modifier and an empty ordinary key, and an
    // empty string is one empty ordinary key, so both reach the unknown-key
    // path rather than the no-key path.
    for combo in ["Super+", ""] {
        let (bind, warnings) = parse(combo, "close-window");
        assert!(bind.is_none(), "{combo:?}");
        assert!(
            warnings.iter().any(|w| w.contains("Unknown key")),
            "{combo:?}: {warnings:?}"
        );
    }
    // Only a combo that ends after a modifier has no ordinary part at all.
    let (bind, warnings) = parse("Super+Ctrl", "close-window");
    assert!(bind.is_none());
    assert!(
        warnings.iter().any(|w| w.contains("has no key")),
        "{warnings:?}"
    );
}

#[test]
fn parse_keybind_rejects_unknown_key_names() {
    let (bind, warnings) = parse("Super+Nonexistentkey", "close-window");
    assert!(bind.is_none());
    assert!(
        warnings.iter().any(|w| w.contains("Unknown key")),
        "{warnings:?}"
    );
}

#[test]
fn parse_keybind_parses_helper_keys() {
    let (bind, warnings) = parse("P+Ctrl+H", "close-window");
    let bind = bind.unwrap_or_else(|| panic!("parse_keybind(\"P+Ctrl+H\")"));
    assert_eq!(bind.mods, mods(true, false, false, false));
    assert_eq!(bind.keysym, keysym("h"));
    assert_eq!(bind.held_keysyms, vec![keysym("p")]);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn parse_keybind_reports_unknown_helper_keys() {
    let (bind, warnings) = parse("P+Nonexistent+H", "close-window");
    assert!(bind.is_none());
    assert!(
        warnings.iter().any(|w| w.contains("helper key")),
        "{warnings:?}"
    );
}

#[test]
fn parse_keybind_treats_letter_case_as_the_same_keysym() {
    let (lower, _) = parse("Super+a", "close-window");
    let (upper, _) = parse("Super+A", "close-window");
    let lower = lower.unwrap_or_else(|| panic!("parse_keybind(\"Super+a\")"));
    let upper = upper.unwrap_or_else(|| panic!("parse_keybind(\"Super+A\")"));
    assert_eq!(lower.keysym, upper.keysym);
}

#[test]
fn parse_keybind_reports_unknown_actions() {
    let (bind, warnings) = parse("Super+Q", "not-an-action");
    assert!(bind.is_none());
    assert!(
        warnings.iter().any(|w| w.contains("Unknown action")),
        "{warnings:?}"
    );

    let (bind, warnings) = parse("Super+Q", "close-window");
    let bind = bind.unwrap_or_else(|| panic!("parse_keybind(\"Super+Q\", \"close-window\")"));
    assert_eq!(format!("{:?}", bind.action), "CloseWindow");
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn parse_keybind_lint_footguns_only_logs() {
    let mut warnings = Vec::new();
    let bind = parse_keybind("a", "close-window", true, &mut warnings);
    assert!(bind.is_some(), "{warnings:?}");
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn parse_modifiers_accepts_each_modifier_and_combination() {
    for (input, expected) in [
        ("super", mods(false, false, false, true)),
        ("Super+Shift", mods(false, false, true, true)),
        ("alt", mods(false, true, false, false)),
        ("mod1", mods(false, true, false, false)),
        ("ctrl+alt", mods(true, true, false, false)),
        ("  super  ", mods(false, false, false, true)),
    ] {
        assert_eq!(
            parse_modifiers(input),
            Some(expected),
            "parse_modifiers({input:?})"
        );
    }
}

#[test]
fn parse_modifiers_rejects_empty_keys_and_unknown_names() {
    for input in ["", "super+q", "super+", "hyper"] {
        assert_eq!(parse_modifiers(input), None, "parse_modifiers({input:?})");
    }
}

#[test]
fn parse_simple_chord_accepts_modifiers_plus_one_key() {
    let (parsed_mods, keysym) =
        parse_simple_chord("Super+M").unwrap_or_else(|| panic!("parse_simple_chord(\"Super+M\")"));
    assert_eq!(parsed_mods, mods(false, false, false, true));
    assert_eq!(keysym, keysym_from("m"));

    let (parsed_mods, keysym) = parse_simple_chord("Super+Shift+M")
        .unwrap_or_else(|| panic!("parse_simple_chord(\"Super+Shift+M\")"));
    assert_eq!(parsed_mods, mods(false, false, true, true));
    assert_eq!(keysym, keysym_from("m"));
}

#[test]
fn parse_simple_chord_allows_a_bare_key() {
    // A bare key is a valid hold chord: no modifiers, just the trigger.
    let (parsed_mods, keysym) =
        parse_simple_chord("M").unwrap_or_else(|| panic!("parse_simple_chord(\"M\")"));
    assert_eq!(parsed_mods, Mods::default());
    assert_eq!(keysym, keysym_from("m"));
}

#[test]
fn parse_simple_chord_rejects_two_ordinary_keys_and_empty_input() {
    for input in ["Super+A+B", ""] {
        assert_eq!(
            parse_simple_chord(input),
            None,
            "parse_simple_chord({input:?})"
        );
    }
}

fn keysym_from(name: &str) -> Keysym {
    xkb::keysym_from_name(name, xkb::KEYSYM_CASE_INSENSITIVE)
}

#[test]
fn valid_scratchpad_name_bounds_length_and_rejects_control_characters() {
    assert!(!valid_scratchpad_name(""));
    assert!(valid_scratchpad_name("a"));
    assert!(valid_scratchpad_name(&"a".repeat(64)));
    assert!(!valid_scratchpad_name(&"a".repeat(65)));
    assert!(!valid_scratchpad_name("bad\nname"));
    assert!(!valid_scratchpad_name("bad\tname"));
    assert!(valid_scratchpad_name("héllo wörld"));
    // The bound is on bytes: 33 two-byte characters are 66 bytes.
    assert!(!valid_scratchpad_name(&"é".repeat(33)));
    assert!(valid_scratchpad_name(&"é".repeat(32)));
}
