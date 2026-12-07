//! `border { animation_fps }`: `0` follows the refresh rate, `1` to `1000`
//! caps it, anything else warns and keeps the default.

use super::*;

fn load(config: &str) -> (Config, Vec<String>) {
    let entries =
        crate::wave::evaluate(config, std::path::Path::new("test.wave")).expect("config evaluates");
    let ((config, _), warnings) = warnings::capture(|| Config::from_raw(lower_entries(&entries)));
    (config, warnings)
}

fn fps_warnings(warnings: &[String]) -> usize {
    warnings
        .iter()
        .filter(|warning| warning.contains("animation_fps"))
        .count()
}

#[test]
fn the_cap_defaults_to_sixty() {
    let (config, warnings) = load("border {\n animate = true\n}\n");
    assert_eq!(config.border.animation_fps, 60);
    assert_eq!(BorderConfig::default().animation_fps, 60);
    assert_eq!(fps_warnings(&warnings), 0, "{warnings:?}");
}

#[test]
fn zero_and_values_up_to_the_limit_are_accepted() {
    for (value, expected) in [("0", 0), ("1", 1), ("30", 30), ("144", 144), ("1000", 1000)] {
        let (config, warnings) = load(&format!("border {{\n animation_fps = {value}\n}}\n"));
        assert_eq!(config.border.animation_fps, expected, "{value}");
        assert_eq!(fps_warnings(&warnings), 0, "{value}: {warnings:?}");
    }
}

#[test]
fn bad_values_warn_and_keep_the_default() {
    for value in ["1001", "-5", "fast", "30.5", "99999999999"] {
        let (config, warnings) = load(&format!("border {{\n animation_fps = {value}\n}}\n"));
        assert_eq!(config.border.animation_fps, 60, "{value}");
        assert_eq!(fps_warnings(&warnings), 1, "{value}: {warnings:?}");
    }
}

#[test]
fn a_rule_can_override_the_cap_for_its_windows() {
    let entries = crate::wave::evaluate(
        "border {\n animation_fps = 30\n}\nrule {\n app_id = kitty\n border {\n animation_fps = 0\n }\n}\n",
        std::path::Path::new("test.wave"),
    )
    .expect("config evaluates");
    let (config, _) = Config::from_raw(lower_entries(&entries));
    assert_eq!(config.border.animation_fps, 30);
    let rule_border = config
        .window_rules
        .iter()
        .find_map(|rule| rule.border.as_ref())
        .expect("rule border");
    assert_eq!(rule_border.animation_fps, Some(0));
    assert_eq!(rule_border.apply_to(&config.border).animation_fps, 0);
}
