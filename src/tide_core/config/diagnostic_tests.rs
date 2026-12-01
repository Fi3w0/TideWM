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
