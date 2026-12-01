//! `output` block matching: by connector name, and by the monitor's
//! `make model serial` description, so a block follows a monitor to
//! whichever connector it is plugged into (niri's second addressing
//! form, Hyprland's `desc:`).

use super::*;

fn output_config(name: &str) -> OutputConfig {
    OutputConfig {
        name: name.to_string(),
        ..Default::default()
    }
}

#[test]
fn output_block_matches_its_connector_exactly() {
    let config = output_config("DP-1");
    assert!(config.matches("DP-1", "Dell Inc.", "DELL U2720Q", Some("8YJ0Q13")));
    assert!(!config.matches("DP-2", "Dell Inc.", "DELL U2720Q", Some("8YJ0Q13")));
}

#[test]
fn output_block_matches_the_description_case_insensitively() {
    let config = output_config("dell inc. dell u2720q 8yj0q13");
    assert!(config.matches("DP-1", "Dell Inc.", "DELL U2720Q", Some("8YJ0Q13")));
}

#[test]
fn output_block_matches_a_missing_serial_as_unknown() {
    let config = output_config("Dell Inc. DELL U2720Q Unknown");
    assert!(config.matches("DP-1", "Dell Inc.", "DELL U2720Q", None));
    // A different serial is a different monitor.
    assert!(!config.matches("DP-1", "Dell Inc.", "DELL U2720Q", Some("8YJ0Q13")));
}

#[test]
fn output_block_description_joins_with_single_spaces() {
    // Placeholders join like any other value: no collapsing, no trimming.
    let config = output_config("Unknown Foo Unknown");
    assert!(config.matches("DP-9", "Unknown", "Foo", None));
    let spaced = output_config(" Foo Unknown");
    assert!(spaced.matches("DP-9", "", "Foo", None));
}

#[test]
fn connector_name_block_does_not_match_a_monitor_description() {
    let config = output_config("DP-1");
    assert!(!config.matches("DP-2", "DP-1", "x", Some("y")));
}

#[test]
fn output_block_header_with_spaces_lowers_intact() {
    let raw = lower_entries(&[waves::Entry::Block(
        "output".into(),
        "Foo Bar 123".into(),
        vec![waves::Entry::Assign("scale".into(), "2".into())],
    )]);
    let config = &raw.outputs[0];
    assert_eq!(config.name, "Foo Bar 123");
    assert_eq!(config.scale, Some(2.0));
}
