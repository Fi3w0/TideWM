use super::super::*;
use super::{button_name, BTN_MIDDLE};

fn parse(combo: &str, action: &str) -> (Option<PointerBind>, Vec<String>) {
    let mut warnings = Vec::new();
    let bind = parse_pointer_bind(combo, action, &mut warnings);
    (bind, warnings)
}

fn ok(combo: &str, action: &str) -> PointerBind {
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

#[test]
fn no_suffix_means_click_and_the_combo_keeps_its_spelling() {
    let bind = ok("SUPER+BTN_MIDDLE", "toggle-floating");
    assert_eq!(bind.trigger, PointerTrigger::Click);
    assert_eq!(bind.button, BTN_MIDDLE);
    assert_eq!(bind.combo, "SUPER+BTN_MIDDLE");
    assert_eq!(bind.action_text, "toggle-floating");
    assert!(bind.mods.logo && !bind.mods.ctrl && !bind.mods.alt && !bind.mods.shift);
    assert!(matches!(
        bind.action,
        PointerAction::Run(Action::ToggleFloating)
    ));
}

#[test]
fn every_suffix_parses_case_insensitively_and_is_stripped() {
    for (combo, trigger) in [
        ("Super+BTN_SIDE:click", PointerTrigger::Click),
        ("Super+BTN_SIDE:CLICK", PointerTrigger::Click),
        ("Super+BTN_SIDE:drag", PointerTrigger::Drag),
        ("Super+BTN_SIDE:Drag", PointerTrigger::Drag),
        ("Super+BTN_SIDE:release", PointerTrigger::Release),
        ("Super+BTN_SIDE:RELEASE", PointerTrigger::Release),
    ] {
        let bind = ok(combo, "close-window");
        assert_eq!(bind.trigger, trigger, "{combo}");
        assert_eq!(bind.combo, "Super+BTN_SIDE", "{combo}");
    }
    assert_eq!(PointerTrigger::Click.as_str(), "click");
    assert_eq!(PointerTrigger::Drag.as_str(), "drag");
    assert_eq!(PointerTrigger::Release.as_str(), "release");
}

#[test]
fn button_names_are_case_insensitive_and_cover_all_eight_codes() {
    for (name, code) in [
        ("btn_left", 0x110),
        ("BTN_RIGHT", 0x111),
        ("Btn_Middle", 0x112),
        ("BTN_SIDE", 0x113),
        ("BTN_EXTRA", 0x114),
        ("BTN_FORWARD", 0x115),
        ("BTN_BACK", 0x116),
        ("BTN_TASK", 0x117),
    ] {
        let bind = ok(&format!("Alt+{name}"), "close-window");
        assert_eq!(bind.button, code, "{name}");
        assert_eq!(button_name(code), Some(name.to_ascii_uppercase().as_str()));
    }
    assert_eq!(button_name(0x118), None);
    assert_eq!(button_name(0), None);
}

#[test]
fn modifiers_in_any_order_with_aliases() {
    let bind = ok("shift+Control+mod1+logo+BTN_EXTRA", "close-window");
    assert!(bind.mods.shift && bind.mods.ctrl && bind.mods.alt && bind.mods.logo);
    let bind = ok("BTN_EXTRA+mod4", "close-window");
    assert!(bind.mods.logo && !bind.mods.shift);
}

#[test]
fn a_bare_button_is_skipped() {
    skipped("BTN_MIDDLE", "close-window", "needs at least one modifier");
    skipped(
        "BTN_MIDDLE:drag",
        "begin-move",
        "needs at least one modifier",
    );
}

#[test]
fn unknown_suffix_including_hold_warns() {
    skipped(
        "Super+BTN_LEFT:hold",
        "close-window",
        "Unknown pointer bind suffix \":hold\"",
    );
    skipped(
        "Super+BTN_LEFT:hold=500",
        "close-window",
        "suffix \":hold=500\"",
    );
    skipped(
        "Super+BTN_LEFT:double",
        "close-window",
        "suffix \":double\"",
    );
}

#[test]
fn unknown_button_and_helper_keys_warn() {
    skipped(
        "Super+BTN_NOPE",
        "close-window",
        "Unknown pointer button \"BTN_NOPE\"",
    );
    skipped(
        "Super+P+BTN_LEFT",
        "close-window",
        "modifiers plus one button",
    );
    skipped(
        "Super+BTN_LEFT+BTN_RIGHT",
        "close-window",
        "modifiers plus one button",
    );
}

#[test]
fn begin_move_and_resize_need_the_drag_flag() {
    let bind = ok("Super+BTN_MIDDLE:drag", "begin-move");
    assert!(matches!(bind.action, PointerAction::BeginMove));
    let bind = ok("Super+BTN_SIDE:drag", "begin-resize");
    assert!(matches!(bind.action, PointerAction::BeginResize));
    for flag in ["", ":click", ":release"] {
        skipped(
            &format!("Super+BTN_MIDDLE{flag}"),
            "begin-move",
            "needs the :drag flag",
        );
        skipped(
            &format!("Super+BTN_MIDDLE{flag}"),
            "begin-resize",
            "needs the :drag flag",
        );
    }
}

#[test]
fn unknown_action_warns() {
    skipped(
        "Super+BTN_LEFT",
        "frobnicate",
        "Unknown action \"frobnicate\"",
    );
}

#[test]
fn is_pointer_combo_tells_buttons_from_keys() {
    assert!(is_pointer_combo("SUPER+btn_middle:drag"));
    assert!(is_pointer_combo("Super+BTN_LEFT"));
    assert!(is_pointer_combo("BTN_NOPE"));
    assert!(!is_pointer_combo("Super+Q"));
    assert!(!is_pointer_combo("Super+Q:hold"));
    assert!(!is_pointer_combo("Super+Q:hold=800"));
}

#[test]
fn drag_threshold_setting_validates_its_range() {
    let mut value = DEFAULT_BIND_DRAG_THRESHOLD;
    set_bind_drag_threshold(&mut value, "bind_drag_threshold", "20");
    assert_eq!(value, 20);
    for bad in ["0", "201", "-3", "far", ""] {
        set_bind_drag_threshold(&mut value, "bind_drag_threshold", bad);
        assert_eq!(value, 20, "{bad:?} must keep the previous value");
    }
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
fn wave_binds_land_in_the_pointer_table_not_the_keybind_table() {
    let (config, warnings) = eval_config(
        "@mod = SUPER\n\
         bind $mod+Q { close-window }\n\
         bind $mod+BTN_MIDDLE { toggle-floating }\n\
         bind $mod+BTN_MIDDLE:drag { begin-move }\n\
         bind $mod+Shift+BTN_RIGHT:release { toggle-fullscreen }\n",
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(config.keybinds.len(), 1);
    assert_eq!(config.pointer_binds.len(), 3);
    let triggers: Vec<_> = config
        .pointer_binds
        .iter()
        .map(|bind| (bind.combo.as_str(), bind.trigger))
        .collect();
    assert_eq!(
        triggers,
        [
            ("SUPER+BTN_MIDDLE", PointerTrigger::Click),
            ("SUPER+BTN_MIDDLE", PointerTrigger::Drag),
            ("SUPER+Shift+BTN_RIGHT", PointerTrigger::Release),
        ]
    );
}

#[test]
fn bad_pointer_binds_warn_and_do_not_reach_the_table() {
    let (config, warnings) = eval_config(
        "bind BTN_MIDDLE { toggle-floating }\n\
         bind Super+BTN_LEFT:hold { toggle-floating }\n\
         mode nav {\n  bind Super+BTN_LEFT { toggle-floating }\n}\n",
    );
    assert!(config.pointer_binds.is_empty());
    assert!(warnings
        .iter()
        .any(|w| w.contains("needs at least one modifier")));
    assert!(warnings
        .iter()
        .any(|w| w.contains("Unknown pointer bind suffix")));
    assert!(warnings
        .iter()
        .any(|w| w.contains("not supported") && w.contains("nav")));
}

#[test]
fn input_bind_drag_threshold_defaults_and_is_configurable() {
    let (config, _) = eval_config("");
    assert_eq!(config.input.bind_drag_threshold, 8);
    let (config, warnings) = eval_config("input {\n  bind_drag_threshold = 24\n}\n");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(config.input.bind_drag_threshold, 24);
}
