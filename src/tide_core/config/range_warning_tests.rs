//! Numeric layout keys are clamped at the config boundary, and a value that
//! had to move says so through the config warning list instead of being
//! rewritten silently.

use super::*;

fn load(config: &str) -> (Config, Vec<String>) {
    let entries = wave::evaluate(config, std::path::Path::new("test.wave")).expect("evaluates");
    let ((config, _), warnings) = warnings::capture(|| Config::from_raw(lower_entries(&entries)));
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
