//! `rule { max_fps = off }`: lowering, rule ordering and the warnings for
//! values that are neither a frame rate nor `off`.

use super::*;

fn assign(key: &str, value: &str) -> waves::Entry {
    waves::Entry::Assign(key.into(), value.into())
}

fn max_fps_rule(app_id: &str, value: &str) -> WindowRule {
    lower_window_rule_block(&[assign("app_id", app_id), assign("max_fps", value)])
}

fn resolved(rules: Vec<WindowRule>, app_id: &str) -> Option<MaxFps> {
    let mut config = Config::test_default();
    config.window_rules = rules;
    let facts = WindowMatchFacts {
        app_id: Some(app_id),
        ..Default::default()
    };
    config.resolve_window_rules(facts).max_fps
}

#[test]
fn max_fps_off_lowers_in_any_case() {
    for value in ["off", "OFF", "Off", " off "] {
        assert_eq!(
            max_fps_rule("x", value).max_fps,
            Some(MaxFps::Off),
            "{value:?}"
        );
    }
}

#[test]
fn max_fps_off_cancels_an_earlier_cap() {
    let rules = vec![
        max_fps_rule("spotify", "30"),
        max_fps_rule("spotify", "off"),
    ];
    assert_eq!(resolved(rules, "spotify"), Some(MaxFps::Off));
}

#[test]
fn max_fps_rules_combine_in_config_order() {
    let rules = vec![
        max_fps_rule("spotify", "30"),
        max_fps_rule("spotify", "off"),
        max_fps_rule("spotify", "15"),
    ];
    assert_eq!(resolved(rules, "spotify"), Some(MaxFps::Fps(15)));

    // A later rule that does not mention max_fps leaves the earlier one.
    let quiet = lower_window_rule_block(&[assign("app_id", "spotify")]);
    let rules = vec![
        max_fps_rule("spotify", "30"),
        max_fps_rule("spotify", "off"),
        quiet.clone(),
    ];
    assert_eq!(resolved(rules, "spotify"), Some(MaxFps::Off));
    let rules = vec![max_fps_rule("spotify", "30"), quiet];
    assert_eq!(resolved(rules, "spotify"), Some(MaxFps::Fps(30)));
}

#[test]
fn max_fps_off_for_one_app_leaves_other_caps_alone() {
    let rules = vec![max_fps_rule("kitty", "10"), max_fps_rule("spotify", "off")];
    assert_eq!(resolved(rules, "kitty"), Some(MaxFps::Fps(10)));
}

fn warnings_for(value: &str) -> Vec<String> {
    let mut warnings = Vec::new();
    let rule = lower_window_rule_block_with(
        &[assign("app_id", "x"), assign("max_fps", value)],
        &mut warnings,
    );
    assert_eq!(rule.max_fps, None, "{value:?} must be ignored");
    warnings
}

#[test]
fn max_fps_near_misses_of_off_get_a_did_you_mean() {
    for typo in ["of", "offf", "oof"] {
        let warnings = warnings_for(typo);
        assert_eq!(warnings.len(), 1, "{typo:?}: {warnings:?}");
        assert!(
            warnings[0].contains("(did you mean \"off\"?)") && warnings[0].contains("1 to 1000"),
            "{typo:?}: {warnings:?}"
        );
    }
}

#[test]
fn max_fps_other_bad_values_warn_without_a_hint() {
    for bad in ["fast", "5000", "0", "30.5", "", "-1"] {
        let warnings = warnings_for(bad);
        assert_eq!(warnings.len(), 1, "{bad:?}: {warnings:?}");
        assert!(
            warnings[0].contains("max_fps")
                && warnings[0].contains("\"off\"")
                && !warnings[0].contains("did you mean"),
            "{bad:?}: {warnings:?}"
        );
    }
}
