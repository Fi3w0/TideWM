use super::*;

#[test]
fn set_workspace_name_parses_colon_space_and_target_forms() {
    assert!(matches!(
        parse_action("set-workspace-name:web"),
        Some(Action::SetWorkspaceName {
            workspace: None,
            ref name,
        }) if name == "web"
    ));
    assert!(matches!(
        parse_action("set-workspace-name my work"),
        Some(Action::SetWorkspaceName {
            workspace: None,
            ref name,
        }) if name == "my work"
    ));
    assert!(matches!(
        parse_action("set-workspace-name:1:web"),
        Some(Action::SetWorkspaceName {
            workspace: None,
            ref name,
        }) if name == "1:web"
    ));
    assert!(matches!(
        parse_action("set-workspace-name --workspace 2 dev"),
        Some(Action::SetWorkspaceName {
            workspace: Some(WorkspaceRef::Number(2)),
            ref name,
        }) if name == "dev"
    ));
    assert!(matches!(
        parse_action("set-workspace-name --workspace=web my dev"),
        Some(Action::SetWorkspaceName {
            workspace: Some(WorkspaceRef::Name(ref target)),
            ref name,
        }) if target == "web" && name == "my dev"
    ));
}

#[test]
fn set_workspace_name_validates_length_and_control_chars() {
    let max_ok = format!(
        "set-workspace-name:{}",
        "a".repeat(MAX_WORKSPACE_NAME_BYTES)
    );
    assert!(parse_action(&max_ok).is_some());

    let too_long = format!(
        "set-workspace-name:{}",
        "a".repeat(MAX_WORKSPACE_NAME_BYTES + 1)
    );
    assert!(parse_action(&too_long).is_none());

    let utf8_ok = format!("set-workspace-name:{}", "é".repeat(32));
    assert!(parse_action(&utf8_ok).is_some());
    let utf8_too_long = format!("set-workspace-name:{}", "é".repeat(33));
    assert!(parse_action(&utf8_too_long).is_none());

    for bad in [
        "set-workspace-name",
        "set-workspace-name:",
        "set-workspace-name:   ",
        "set-workspace-name ",
        "set-workspace-name --workspace",
        "set-workspace-name --workspace 2",
        "set-workspace-name --workspace=2",
        "set-workspace-name:bad\nname",
        "set-workspace-name:bad\n",
        "set-workspace-name:bad\tname",
        "set-workspace-name:bad\0name",
        "set-workspace-name --workspace 2 bad\rname",
    ] {
        assert!(
            parse_action(bad).is_none(),
            "expected rejection for {bad:?}"
        );
    }
}

#[test]
fn unset_workspace_name_parses_focused_and_targeted_forms() {
    assert!(matches!(
        parse_action("unset-workspace-name"),
        Some(Action::UnsetWorkspaceName { workspace: None })
    ));
    assert!(matches!(
        parse_action("unset-workspace-name:3"),
        Some(Action::UnsetWorkspaceName {
            workspace: Some(WorkspaceRef::Number(3))
        })
    ));
    assert!(matches!(
        parse_action("unset-workspace-name:web"),
        Some(Action::UnsetWorkspaceName {
            workspace: Some(WorkspaceRef::Name(ref n))
        }) if n == "web"
    ));
    assert!(matches!(
        parse_action("unset-workspace-name --workspace 4"),
        Some(Action::UnsetWorkspaceName {
            workspace: Some(WorkspaceRef::Number(4))
        })
    ));
    assert!(matches!(
        parse_action("unset-workspace-name --workspace=web"),
        Some(Action::UnsetWorkspaceName {
            workspace: Some(WorkspaceRef::Name(ref n))
        }) if n == "web"
    ));
    for bad in [
        "unset-workspace-name:",
        "unset-workspace-name:   ",
        "unset-workspace-name --workspace",
        "unset-workspace-name --workspace ",
        "unset-workspace-name --bogus 2",
        "unset-workspace-name:2\n",
    ] {
        assert!(
            parse_action(bad).is_none(),
            "expected rejection for {bad:?}"
        );
    }
}

#[test]
fn move_workspace_actions_parse_and_reject_invalid_indices() {
    assert!(matches!(
        parse_action("move-workspace-up"),
        Some(Action::MoveWorkspaceUp)
    ));
    assert!(matches!(
        parse_action("move-workspace-down"),
        Some(Action::MoveWorkspaceDown)
    ));
    assert!(matches!(
        parse_action("move-workspace-to-index:3"),
        Some(Action::MoveWorkspaceToIndex(3))
    ));
    assert!(matches!(
        parse_action("move-workspace-to-index 5"),
        Some(Action::MoveWorkspaceToIndex(5))
    ));
    for bad in [
        "move-workspace-to-index",
        "move-workspace-to-index:",
        "move-workspace-to-index:0",
        "move-workspace-to-index 0",
        "move-workspace-to-index:-1",
        "move-workspace-to-index:abc",
        "move-workspace-to-index:4294967295",
        "move-workspace-to-index:2\n",
    ] {
        assert!(
            parse_action(bad).is_none(),
            "expected rejection for {bad:?}"
        );
    }
}

#[test]
fn workspace_rule_output_parses_folds_and_matches_like_output_blocks() {
    let mut warnings = Vec::new();
    let rule = lower_workspace_rule_block_with(
        &[
            waves::Entry::Assign("workspace".into(), "3".into()),
            waves::Entry::Assign("output".into(), "DP-2".into()),
        ],
        &mut warnings,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(rule.workspace, Some(3));
    assert_eq!(rule.output.as_deref(), Some("DP-2"));

    let mut empty_warnings = Vec::new();
    let bad = lower_workspace_rule_block_with(
        &[
            waves::Entry::Assign("workspace".into(), "3".into()),
            waves::Entry::Assign("output".into(), "   ".into()),
        ],
        &mut empty_warnings,
    );
    assert_eq!(bad.output, None);
    assert!(!empty_warnings.is_empty());

    let mut config = Config::test_default();
    config.workspace_rules = vec![
        WorkspaceRule {
            workspace: Some(3),
            output: Some("DP-1".into()),
            ..WorkspaceRule::default()
        },
        WorkspaceRule {
            workspace: Some(3),
            output: Some("Acme Panel-X SN-99".into()),
            ..WorkspaceRule::default()
        },
    ];
    assert_eq!(
        config.resolve_workspace_rule(3).output.as_deref(),
        Some("Acme Panel-X SN-99")
    );
    assert_eq!(config.resolve_workspace_rule(4).output, None);

    assert!(output_selector_matches(
        "DP-2",
        "DP-2",
        "Acme",
        "Panel-X",
        Some("SN-99")
    ));
    assert!(output_selector_matches(
        "acme panel-x sn-99",
        "DP-2",
        "Acme",
        "Panel-X",
        Some("SN-99")
    ));
    assert!(output_selector_matches(
        "Acme Panel-X Unknown",
        "DP-2",
        "Acme",
        "Panel-X",
        None
    ));
    assert!(!output_selector_matches(
        "Other Panel-X SN-99",
        "DP-2",
        "Acme",
        "Panel-X",
        Some("SN-99")
    ));
}
