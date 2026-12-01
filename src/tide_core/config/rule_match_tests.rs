use super::*;

/// A one-rule config built from raw rule assignments, for the
/// `resolve_window_rules` tests below.
fn config_with_rule(assignments: &[(&str, &str)]) -> Config {
    let body = assignments
        .iter()
        .map(|(key, value)| waves::Entry::Assign((*key).into(), (*value).into()))
        .collect();
    let entries = [waves::Entry::Block("rule".into(), String::new(), body)];
    Config::from_raw(lower_entries(&entries)).0
}

#[test]
fn window_rule_app_id_not_excludes_exact_ids_case_insensitively() {
    let rule = lower_window_rule_block(&[waves::Entry::Assign(
        "app_id_not".into(),
        "[\"Firefox\", \"kitty\"]".into(),
    )]);
    assert!(!rule.matches(Some("firefox"), None, None, false, false));
    assert!(!rule.matches(Some("KITTY"), None, None, false, false));
    assert!(rule.matches(Some("mpv"), None, None, false, false));
    // No app id is "not any of them".
    assert!(rule.matches(None, None, None, false, false));
    // Exact, not a partial match.
    assert!(rule.matches(Some("firefox-nightly"), None, None, false, false));
}

#[test]
fn window_rule_negative_and_positive_criteria_both_hold() {
    let rule = lower_window_rule_block(&[
        waves::Entry::Assign("app_id_regex".into(), "^org\\.".into()),
        waves::Entry::Assign("app_id_not".into(), "org.gnome.Nautilus".into()),
    ]);
    assert!(rule.matches(Some("org.gnome.Calculator"), None, None, false, false));
    assert!(!rule.matches(Some("org.gnome.Nautilus"), None, None, false, false));
    // The positive criterion still has to hold.
    assert!(!rule.matches(Some("mpv"), None, None, false, false));
}

#[test]
fn window_rule_title_not_matches_substrings_case_insensitively() {
    let rule = lower_window_rule_block(&[waves::Entry::Assign(
        "title_not".into(),
        "[\"Picture-in-Picture\", \"private browsing\"]".into(),
    )]);
    assert!(!rule.matches(None, Some("Video - picture-in-picture"), None, false, false));
    assert!(!rule.matches(None, Some("A Private Browsing window"), None, false, false));
    assert!(rule.matches(None, Some("Normal tab"), None, false, false));
    assert!(rule.matches(None, None, None, false, false));
}

#[test]
fn window_rule_with_only_an_empty_negative_matcher_stays_blank() {
    let rule = lower_window_rule_block(&[
        waves::Entry::Assign("title_not".into(), "".into()),
        waves::Entry::Assign("float".into(), "true".into()),
    ]);
    assert!(rule.title_not.is_empty());
    assert!(!rule.has_live_criteria());
    assert!(!rule.matches(Some("mpv"), Some("anything"), None, false, false));
}

#[test]
fn negative_only_rule_floats_everything_except_the_excluded_apps() {
    let config = config_with_rule(&[("app_id_not", "kitty"), ("float", "true")]);
    let mpv = config.resolve_window_rules(WindowMatchFacts {
        app_id: Some("mpv"),
        ..Default::default()
    });
    assert!(mpv.float);
    let kitty = config.resolve_window_rules(WindowMatchFacts {
        app_id: Some("kitty"),
        ..Default::default()
    });
    assert!(!kitty.float);
}

#[test]
fn window_rule_app_id_regex_not_blocks_unanchored_matches() {
    let rule = lower_window_rule_block(&[waves::Entry::Assign(
        "app_id_regex_not".into(),
        "^steam_app_".into(),
    )]);
    assert!(!rule.matches(Some("steam_app_570"), None, None, false, false));
    assert!(rule.matches(Some("mpv"), None, None, false, false));
    assert!(rule.matches(None, None, None, false, false));

    // Unanchored, exactly like `app_id_regex`.
    let unanchored = lower_window_rule_block(&[waves::Entry::Assign(
        "app_id_regex_not".into(),
        "steam".into(),
    )]);
    assert!(!unanchored.matches(Some("steam_app_570"), None, None, false, false));
}

#[test]
fn window_rule_negative_regex_list_drops_only_the_invalid_pattern() {
    let rule = lower_window_rule_block(&[waves::Entry::Assign(
        "app_id_regex_not".into(),
        "[\"[\", \"^steam_app_\", \"^wine\"]".into(),
    )]);
    assert_eq!(rule.app_id_regex_not.len(), 2);
    assert!(!rule.matches(Some("steam_app_570"), None, None, false, false));
    assert!(!rule.matches(Some("wine-preloader"), None, None, false, false));
    assert!(rule.matches(Some("mpv"), None, None, false, false));
}

#[test]
fn window_rule_title_regex_not_and_string_exclusion_combine() {
    let rule = lower_window_rule_block(&[
        waves::Entry::Assign("title_regex_not".into(), "(?i)private browsing".into()),
        waves::Entry::Assign("title_not".into(), "splash".into()),
    ]);
    assert!(!rule.matches(None, Some("A Private Browsing window"), None, false, false));
    assert!(!rule.matches(None, Some("Splash screen"), None, false, false));
    assert!(rule.matches(None, Some("Normal tab"), None, false, false));
    assert!(rule.matches(None, None, None, false, false));
}

#[test]
fn matching_window_rules_reports_indexes_in_config_order() {
    let entries = [
        waves::Entry::Block(
            "rule".into(),
            String::new(),
            vec![
                waves::Entry::Assign("app_id".into(), "kitty".into()),
                waves::Entry::Assign("float".into(), "true".into()),
            ],
        ),
        waves::Entry::Block(
            "rule".into(),
            String::new(),
            vec![waves::Entry::Assign("app_id".into(), "firefox".into())],
        ),
        waves::Entry::Block(
            "rule".into(),
            String::new(),
            vec![waves::Entry::Assign("tag".into(), "work".into())],
        ),
    ];
    let config = Config::from_raw(lower_entries(&entries)).0;
    let tags: HashSet<String> = ["work".to_string()].into_iter().collect();
    let facts = WindowMatchFacts {
        app_id: Some("kitty"),
        tags: Some(&tags),
        ..Default::default()
    };
    assert_eq!(config.matching_window_rules(facts), vec![0, 2]);

    let facts = WindowMatchFacts {
        app_id: Some("mpv"),
        ..Default::default()
    };
    assert_eq!(config.matching_window_rules(facts), Vec::<usize>::new());
}

#[test]
fn window_rule_toplevel_tag_matches_exactly_and_never_without_one() {
    let rule = lower_window_rule_block(&[waves::Entry::Assign(
        "toplevel_tag".into(),
        "main-window".into(),
    )]);
    let matching = WindowMatchFacts {
        toplevel_tag: Some("main-window"),
        ..Default::default()
    };
    assert!(rule.applies(&matching));

    let different_case = WindowMatchFacts {
        toplevel_tag: Some("Main-Window"),
        ..Default::default()
    };
    assert!(!rule.applies(&different_case));

    // A window that never set a tag has no tag to compare.
    assert!(!rule.applies(&WindowMatchFacts::default()));
}
