//! Config diagnostics that must reach the user, not only the log: unknown
//! top-level keys and blocks are collected during lowering into
//! `RawConfig::lowering_warnings`, so they show up in the compositor's
//! error panel and `tidectl diagnostics` like every other
//! `from_raw` diagnostic.

use super::*;

#[test]
fn closest_match_suggests_a_near_key() {
    assert_eq!(closest_match("gap", &["gaps", "gamma"]), Some("gaps"));
}

#[test]
fn closest_match_rejects_far_exact_and_empty_unknowns() {
    assert_eq!(closest_match("zzz", &["gaps"]), None);
    // An exact match ignoring case is a valid spelling, not a typo.
    assert_eq!(closest_match("GAPS", &["gaps"]), None);
    assert_eq!(closest_match("", &["gaps", "layout"]), None);
}

#[test]
fn unknown_top_level_key_warns_with_a_did_you_mean_hint() {
    let raw = lower_entries(&[waves::Entry::Assign("gapz".into(), "4".into())]);
    let (_, warnings) = Config::from_raw(raw);
    assert!(
        warnings
            .contains(&"Unknown config key \"gapz\" (did you mean \"gaps\"?); ignored".to_string()),
        "{warnings:?}"
    );
}

#[test]
fn far_unknown_top_level_key_warns_without_a_hint() {
    let raw = lower_entries(&[waves::Entry::Assign("qqqq".into(), "1".into())]);
    let (_, warnings) = Config::from_raw(raw);
    assert!(
        warnings.contains(&"Unknown config key \"qqqq\"; ignored".to_string()),
        "{warnings:?}"
    );
}

#[test]
fn renamed_block_header_warns_with_its_replacement() {
    let raw = lower_entries(&[waves::Entry::Block(
        "classic_depth".into(),
        String::new(),
        vec![waves::Entry::Assign("enabled".into(), "true".into())],
    )]);
    let (_, warnings) = Config::from_raw(raw);
    assert!(
        warnings.contains(
            &"Config block \"classic_depth\" is not accepted at the top level; use \"depth_deck\""
                .to_string()
        ),
        "{warnings:?}"
    );
}

#[test]
fn computation_block_with_unrelated_name_stays_silent() {
    let raw = lower_entries(&[waves::Entry::Block(
        "theme".into(),
        String::new(),
        vec![waves::Entry::Assign("primary".into(), "#fff".into())],
    )]);
    let (_, warnings) = Config::from_raw(raw);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn near_miss_block_warns_even_with_a_computation_body() {
    let raw = lower_entries(&[waves::Entry::Block(
        "sway2".into(),
        String::new(),
        Vec::new(),
    )]);
    let (_, warnings) = Config::from_raw(raw);
    assert!(
        warnings.contains(
            &"Unknown config block \"sway2\" (did you mean \"sway\"?); ignored".to_string()
        ),
        "{warnings:?}"
    );
}

fn rule_block(keyword: &str, body: Vec<waves::Entry>) -> waves::Entry {
    waves::Entry::Block(keyword.to_string(), String::new(), body)
}

#[test]
fn window_rule_unknown_key_warns_with_a_did_you_mean_hint() {
    let raw = lower_entries(&[rule_block(
        "rule",
        vec![waves::Entry::Assign("titel".into(), "x".into())],
    )]);
    let (_, warnings) = Config::from_raw(raw);
    assert!(
        warnings.contains(
            &"rule: unknown key \"titel\" (did you mean \"title\"?); ignored".to_string()
        ),
        "{warnings:?}"
    );
}

#[test]
fn window_rule_bad_value_warns_about_the_key_and_value() {
    let raw = lower_entries(&[rule_block(
        "rule",
        vec![waves::Entry::Assign("opacity".into(), "abc".into())],
    )]);
    let (_, warnings) = Config::from_raw(raw);
    assert!(
        warnings.contains(
            &"rule: opacity \"abc\" is not a number from 0.0 to 1.0; ignored".to_string()
        ),
        "{warnings:?}"
    );
}

#[test]
fn valid_window_rule_produces_no_warnings() {
    let raw = lower_entries(&[rule_block(
        "rule",
        vec![
            waves::Entry::Assign("app_id".into(), "firefox".into()),
            waves::Entry::Assign("title".into(), "Nightly".into()),
            waves::Entry::Assign("workspace".into(), "3".into()),
            waves::Entry::Assign("output".into(), "DP-1".into()),
            waves::Entry::Assign("pin_output".into(), "DP-1".into()),
            waves::Entry::Assign("float".into(), "true".into()),
            waves::Entry::Assign("opacity".into(), "0.9".into()),
            waves::Entry::Assign("viscosity".into(), "2.0".into()),
            waves::Entry::Assign("position".into(), "10x20".into()),
            waves::Entry::Assign("size".into(), "800x600".into()),
        ],
    )]);
    let (_, warnings) = Config::from_raw(raw);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn workspace_rule_unknown_key_warns_with_a_did_you_mean_hint() {
    let raw = lower_entries(&[rule_block(
        "workspace_rule",
        vec![waves::Entry::Assign("layuot".into(), "bsp".into())],
    )]);
    let (_, warnings) = Config::from_raw(raw);
    assert!(
        warnings.contains(
            &"workspace_rule: unknown key \"layuot\" (did you mean \"layout\"?); ignored"
                .to_string()
        ),
        "{warnings:?}"
    );
}

#[test]
fn layer_rule_unknown_key_warns_with_a_did_you_mean_hint() {
    let raw = lower_entries(&[rule_block(
        "layer_rule",
        vec![waves::Entry::Assign("namespce".into(), "waybar".into())],
    )]);
    let (_, warnings) = Config::from_raw(raw);
    assert!(
        warnings.contains(
            &"layer_rule: unknown key \"namespce\" (did you mean \"namespace\"?); ignored"
                .to_string()
        ),
        "{warnings:?}"
    );
}

/// The `RULE_KEYS` const must mirror the real match arms: a key listed
/// there can never lower into an "unknown key" warning.
#[test]
fn every_rule_key_const_name_is_a_real_rule_key() {
    for name in super::rules::RULE_KEYS {
        let mut warnings = Vec::new();
        let _ = lower_window_rule_block_with(
            &[waves::Entry::Assign((*name).into(), "x".into())],
            &mut warnings,
        );
        assert!(
            warnings
                .iter()
                .all(|warning| !warning.starts_with("rule: unknown key")),
            "{name}: {warnings:?}"
        );
    }
}
