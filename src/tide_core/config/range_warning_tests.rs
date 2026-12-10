//! Numeric layout keys are clamped at the config boundary, and a value that
//! had to move says so through the config warning list instead of being
//! rewritten silently.

use super::*;

fn load(config: &str) -> (Config, Vec<String>) {
    let entries = wave::evaluate(config, std::path::Path::new("test.wave")).expect("evaluates");
    let ((config, lowered), mut warnings) =
        warnings::capture(|| Config::from_raw(lower_entries(&entries)));
    warnings.extend(lowered);
    (config, warnings)
}

fn mentions(warnings: &[String], key: &str) -> bool {
    warnings
        .iter()
        .any(|warning| warning.contains(key) && warning.contains("outside the supported range"))
}

#[test]
fn gaps_inside_the_range_do_not_warn() {
    let (config, warnings) = load("gaps = -64\n");
    assert_eq!(config.gaps, -64);
    let (config, warnings_max) = load("gaps = 256\n");
    assert_eq!(config.gaps, 256);
    assert!(warnings.is_empty() && warnings_max.is_empty());
}

#[test]
fn extreme_gaps_are_clamped_with_a_warning() {
    let (config, warnings) = load("gaps = -99999\n");
    assert_eq!(config.gaps, -64);
    assert!(mentions(&warnings, "gaps"), "{warnings:?}");

    let (config, warnings) = load("gaps = 999999999\n");
    assert_eq!(config.gaps, 256);
    assert!(mentions(&warnings, "gaps"), "{warnings:?}");
}

#[test]
fn workspace_and_output_gaps_are_clamped_with_a_warning() {
    let (config, warnings) = load("workspace_gaps = \"2 -400\"\nworkspace_gaps = \"3 5000\"\n");
    assert_eq!(config.workspace_gaps.get(&2), Some(&-64));
    assert_eq!(config.workspace_gaps.get(&3), Some(&256));
    assert!(mentions(&warnings, "workspace_gaps"), "{warnings:?}");

    let (config, warnings) = load("output DP-1 {\n gaps = -700\n}\n");
    assert_eq!(config.outputs[0].gaps, Some(-64));
    assert!(mentions(&warnings, "output.gaps"), "{warnings:?}");
}

#[test]
fn sibling_layout_keys_warn_when_clamped() {
    let (config, warnings) = load("border {\n width = 999999\n}\n");
    assert_eq!(config.border.width, 64.0);
    assert!(mentions(&warnings, "border.width"), "{warnings:?}");

    let (config, warnings) = load("border {\n width = -10\n}\n");
    assert_eq!(config.border.width, 0.0);
    assert!(mentions(&warnings, "border.width"), "{warnings:?}");

    let (_, warnings) = load("rounding {\n radius = 999999\n}\n");
    assert!(mentions(&warnings, "rounding.radius"), "{warnings:?}");

    let (_, warnings) = load("shadow {\n softness = 999999\n}\n");
    assert!(mentions(&warnings, "shadow.softness"), "{warnings:?}");

    let (config, warnings) = load("viscosity = -50\n");
    assert_eq!(config.viscosity, 0.0);
    assert!(mentions(&warnings, "viscosity"), "{warnings:?}");

    let (config, warnings) = load("backdrop_capture_scale = 0\n");
    assert_eq!(config.backdrop_capture_scale, 1);
    assert!(
        mentions(&warnings, "backdrop_capture_scale"),
        "{warnings:?}"
    );

    let (_, warnings) = load("overview {\n gap = 5000\n}\n");
    assert!(mentions(&warnings, "overview.gap"), "{warnings:?}");
}

#[test]
fn in_range_values_stay_quiet() {
    let (config, warnings) = load(
        "gaps = 12\nviscosity = 2\nbackdrop_capture_scale = 2\nborder {\n width = 3\n}\nrounding {\n radius = 12\n}\n",
    );
    assert_eq!(config.gaps, 12);
    assert!(warnings.is_empty(), "{warnings:?}");
}

/// The message names the key, the value that was given and the value used.
fn says(warnings: &[String], key: &str, given: &str, used: &str) -> bool {
    warnings.iter().any(|warning| {
        warning.contains("outside the supported range")
            && warning.contains(key)
            && warning.contains(given)
            && warning.contains(&format!("using {used}"))
    })
}

#[test]
fn clamp_warn_returns_in_range_values_without_a_warning() {
    let (value, warnings) = warnings::capture(|| values::clamp_warn(3, 1, 4, "k"));
    assert_eq!(value, 3);
    assert!(warnings.is_empty(), "{warnings:?}");

    let (value, warnings) = warnings::capture(|| values::clamp_warn(0.5f32, 0.0, 1.0, "k"));
    assert_eq!(value, 0.5);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn clamp_warn_names_the_key_the_value_given_and_the_value_used() {
    let (value, warnings) = warnings::capture(|| values::clamp_warn(9u32, 1, 4, "swim.neighbors"));
    assert_eq!(value, 4);
    assert!(says(&warnings, "swim.neighbors", "9", "4"), "{warnings:?}");

    let (value, warnings) = warnings::capture(|| values::clamp_warn(-3i32, -2, 4, "k"));
    assert_eq!(value, -2);
    assert!(says(&warnings, "k", "-3", "-2"), "{warnings:?}");
}

#[test]
fn gap_warning_names_value_given_and_value_used() {
    let (config, warnings) = load("gaps = -99999\n");
    assert_eq!(config.gaps, -64);
    assert!(says(&warnings, "gaps", "-99999", "-64"), "{warnings:?}");
}

#[test]
fn animation_duration_is_clamped_with_a_warning() {
    let (config, warnings) = load("ripple {\n urgent_repeat_interval_ms = 20\n}\n");
    assert_eq!(config.ripple.urgent_repeat_interval_ms, Some(100));
    assert!(
        says(&warnings, "ripple.urgent_repeat_interval_ms", "20", "100"),
        "{warnings:?}"
    );

    let (config, warnings) = load("ripple {\n urgent_repeat_interval_ms = 500\n}\n");
    assert_eq!(config.ripple.urgent_repeat_interval_ms, Some(500));
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn decoration_values_are_clamped_with_a_warning() {
    let (config, warnings) = load("glass {\n speed = 99\n}\n");
    assert_eq!(config.water_glass.speed, 8.0);
    assert!(
        says(&warnings, "water_glass.speed", "99", "8"),
        "{warnings:?}"
    );

    let (config, warnings) = load("glass {\n speed = 2.5\n}\n");
    assert_eq!(config.water_glass.speed, 2.5);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn negative_values_below_the_range_are_clamped_with_a_warning() {
    let (config, warnings) = load("sway {\n frequency = -3\n}\n");
    assert_eq!(config.sway.frequency, 0.1);
    assert!(
        says(&warnings, "sway.frequency", "-3", "0.1"),
        "{warnings:?}"
    );

    let (config, warnings) = load("pseudo_tile_scale = -2\n");
    assert_eq!(config.pseudo_tile_scale, 0.05);
    assert!(
        says(&warnings, "pseudo_tile_scale", "-2", "0.05"),
        "{warnings:?}"
    );
}

#[test]
fn rule_numbers_are_clamped_with_a_warning_in_the_panel_list() {
    let (config, warnings) = load("rule {\n app_id = \"x\"\n opacity = 2\n viscosity = 9\n}\n");
    assert_eq!(config.window_rules[0].opacity, Some(1.0));
    assert_eq!(config.window_rules[0].viscosity, Some(4.0));
    assert!(says(&warnings, "opacity", "2", "1"), "{warnings:?}");
    assert!(says(&warnings, "viscosity", "9", "4"), "{warnings:?}");

    let (_, warnings) = load("rule {\n app_id = \"x\"\n opacity = 0.5\n}\n");
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn counts_and_frame_rates_warn_when_clamped() {
    let (config, warnings) = load("overview {\n live_fps = 1000\n max_live_cards = 0\n}\n");
    assert_eq!(config.overview.live_fps, 240);
    assert_eq!(config.overview.max_live_cards, 1);
    assert!(
        says(&warnings, "overview.live_fps", "1000", "240"),
        "{warnings:?}"
    );
    assert!(
        says(&warnings, "overview.max_live_cards", "0", "1"),
        "{warnings:?}"
    );
}
