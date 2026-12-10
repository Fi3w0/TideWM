use super::super::*;

fn assign(key: &str, value: &str) -> waves::Entry {
    waves::Entry::Assign(key.into(), value.into())
}

fn cast_facts() -> WindowMatchFacts<'static> {
    WindowMatchFacts {
        cast_target: true,
        ..Default::default()
    }
}

#[test]
fn is_cast_target_matches_live_cast_state_on_its_own() {
    let rule = lower_window_rule_block(&[assign("is_cast_target", "true")]);
    assert_eq!(rule.is_cast_target, Some(true));
    assert!(rule.applies(&cast_facts()));
    assert!(!rule.applies(&WindowMatchFacts::default()));

    let not_cast = lower_window_rule_block(&[assign("is_cast_target", "false")]);
    assert!(not_cast.applies(&WindowMatchFacts::default()));
    assert!(!not_cast.applies(&cast_facts()));
}

#[test]
fn is_cast_target_combines_with_the_other_criteria() {
    let rule =
        lower_window_rule_block(&[assign("app_id", "kitty"), assign("is_cast_target", "true")]);
    let facts = |app_id, cast_target| WindowMatchFacts {
        app_id,
        cast_target,
        ..Default::default()
    };
    assert!(rule.applies(&facts(Some("kitty"), true)));
    assert!(!rule.applies(&facts(Some("kitty"), false)));
    assert!(!rule.applies(&facts(Some("mpv"), true)));
}

#[test]
fn is_cast_target_restyles_through_the_resolved_rules() {
    let entries = vec![waves::Entry::Block(
        "rule".into(),
        String::new(),
        vec![assign("is_cast_target", "true"), assign("opacity", "0.5")],
    )];
    let config = Config::from_raw(lower_entries(&entries)).0;
    assert_eq!(config.resolve_window_rules(cast_facts()).opacity, Some(0.5));
    assert_eq!(
        config
            .resolve_window_rules(WindowMatchFacts::default())
            .opacity,
        None
    );
    assert_eq!(config.matching_window_rules(cast_facts()), vec![0]);
}

#[test]
fn is_cast_target_rejects_a_non_boolean() {
    let rule = lower_window_rule_block(&[assign("is_cast_target", "maybe")]);
    assert_eq!(rule.is_cast_target, None);
}
