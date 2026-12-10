//! Parser coverage for window scopes, `on <criteria>: <action>`.

use super::window_scope::{MAX_SCOPE_CRITERIA, MAX_SCOPE_VALUE_BYTES};
use super::*;

fn scoped(text: &str) -> ScopedAction {
    match parse_action(text) {
        Some(Action::Scoped(scoped)) => *scoped,
        other => panic!("{text}: expected a scoped action, got {other:?}"),
    }
}

/// The parse error IPC reports for `text`; `parse_action` must reject it.
fn error(text: &str) -> String {
    assert!(parse_action(text).is_none(), "{text} should not parse");
    unparsed_action_error(text)
}

#[test]
fn criteria_fill_the_scope_and_the_rest_is_an_ordinary_action() {
    let parsed = scoped("on id=42 app=firefox title=Mail tag=work pid=7: close-window");
    assert!(matches!(parsed.action, Action::CloseWindow));
    assert_eq!(parsed.kind, ScopeKind::Every);
    let scope = parsed.scope;
    assert_eq!(scope.id, Some(42));
    assert_eq!(scope.rule.app_id.as_deref(), Some("firefox"));
    assert_eq!(scope.rule.title.as_deref(), Some("Mail"));
    assert_eq!(scope.rule.tag, vec!["work".to_string()]);
    assert_eq!(scope.rule.pid, Some(7));
    assert_eq!(scope.text, "id=42 app=firefox title=Mail tag=work pid=7");

    let parsed = scoped("on workspace=3 floating focused=no urgent xwayland=false: center-window");
    assert!(matches!(
        parsed.scope.workspace,
        Some(WorkspaceRef::Number(3))
    ));
    assert_eq!(parsed.scope.floating, Some(true));
    assert_eq!(parsed.scope.focused, Some(false));
    assert_eq!(parsed.scope.rule.urgent, Some(true));
    assert_eq!(parsed.scope.rule.is_xwayland, Some(false));

    let parsed = scoped(r#"on output="Dell Inc. DELL U2720Q 8YJ0Q13" pick=recent: close-window"#);
    assert_eq!(
        parsed.scope.output.as_deref(),
        Some("Dell Inc. DELL U2720Q 8YJ0Q13")
    );
    assert!(parsed.scope.pick_recent);
    assert!(
        !scoped("on output=DP-1 pick=all: close-window")
            .scope
            .pick_recent
    );

    let parsed = scoped("on tiled workspace=web: toggle-floating");
    assert_eq!(parsed.scope.floating, Some(false));
    assert!(matches!(&parsed.scope.workspace, Some(WorkspaceRef::Name(name)) if name == "web"));
}

#[test]
fn the_colon_may_touch_the_action_and_inner_arguments_keep_their_syntax() {
    for text in [
        "on app=kitty:close-window",
        "on app=kitty: close-window",
        "on  app=kitty  :  close-window ",
        "on\tapp=kitty: close-window",
    ] {
        assert!(matches!(scoped(text).action, Action::CloseWindow), "{text}");
    }
    assert!(matches!(
        scoped("on app=kitty: move-to-workspace:3").action,
        Action::MoveToWorkspace(WorkspaceRef::Number(3))
    ));
    assert_eq!(
        match scoped("on app=kitty: move-window-to 100 50").action {
            Action::Window(action) => action,
            other => panic!("{other:?}"),
        },
        WindowAction::MoveTo { x: 100, y: 50 }
    );
    assert!(matches!(
        scoped("on app_id=kitty: tag-window:work").action,
        Action::TagWindow(tag) if tag == "work"
    ));
}

#[test]
fn quoted_values_keep_spaces_colons_and_escapes() {
    let parsed = scoped(r#"on title="Inbox: Mail" app='org.gnome.Nautilus': close-window"#);
    assert_eq!(parsed.scope.rule.title.as_deref(), Some("Inbox: Mail"));
    assert_eq!(
        parsed.scope.rule.app_id.as_deref(),
        Some("org.gnome.Nautilus")
    );

    let parsed = scoped(r#"on title="say \"hi\" \\ there": close-window"#);
    assert_eq!(
        parsed.scope.rule.title.as_deref(),
        Some(r#"say "hi" \ there"#)
    );

    let parsed = scoped(r#"on title='it\'s': close-window"#);
    assert_eq!(parsed.scope.rule.title.as_deref(), Some("it's"));

    // Other backslashes stay, so regex classes need no doubling.
    let parsed =
        scoped(r#"on title_regex="^\d+ unread$" app_regex='^(org\.)?kitty$': close-window"#);
    let title = parsed.scope.rule.title_regex.as_ref().unwrap();
    assert!(title.is_match("12 unread"));
    assert!(!title.is_match("x unread"));
    let app = parsed.scope.rule.app_id_regex.as_ref().unwrap();
    assert!(app.is_match("org.kitty") && app.is_match("kitty") && !app.is_match("orgxkitty"));
}

#[test]
fn focus_and_follow_pick_one_window() {
    let parsed = scoped("on app=mpv: focus-window");
    assert!(matches!(parsed.action, Action::FocusSubject));
    assert_eq!(parsed.kind, ScopeKind::One);
    assert_eq!(
        scoped("on app=mpv: move-to-workspace-follow:2").kind,
        ScopeKind::One
    );
    // Without a scope, `focus-window` still needs an id.
    assert!(parse_action("focus-window").is_none());
}

#[test]
fn every_window_action_takes_a_scope() {
    for action in [
        "close-window",
        "toggle-floating",
        "toggle-fullscreen",
        "toggle-windowed-fullscreen",
        "toggle-maximize",
        "toggle-border-fullscreen",
        "toggle-pin",
        "toggle-output-pin",
        "toggle-pseudo-tile",
        "toggle-float-ambient",
        "raise-window",
        "lower-window",
        "tag-window:a",
        "untag-window:a",
        "move-to-scratchpad",
        "move-to-scratchpad:notes",
        "ungroup",
        "center-window",
        "move-to-workspace:2",
        "move-window-to:10,10",
        "resize-window-to:300x200",
        "kill-window",
        "signal-window:HUP",
        "set-urgent",
        "unset-urgent",
        "toggle-urgent",
    ] {
        assert_eq!(
            scoped(&format!("on id=1: {action}")).kind,
            ScopeKind::Every,
            "{action}"
        );
    }
}

#[test]
fn workspace_global_and_relative_actions_refuse_a_scope() {
    for action in [
        "workspace:2",
        "focus-left",
        "swap-right",
        "resize-left",
        "quit",
        "spawn:kitty",
        "engine:ocean",
        "toggle-overview",
        "focus-monitor-next",
        "maximize-column",
        "move-window-to-monitor-left",
        "close-app:kitty",
    ] {
        let text = format!("on app=kitty: {action}");
        let reason = error(&text);
        assert!(reason.contains("takes no scope"), "{text}: {reason}");
    }
}

#[test]
fn malformed_scopes_explain_what_is_wrong() {
    let cases = [
        ("on : close-window", "at least one criterion"),
        ("on app=kitty close-window", "missing `:`"),
        ("on app=kitty:", "no action after the scope"),
        ("on app=kitty: ", "no action after the scope"),
        (
            "on bogus=1: close-window",
            "unknown scope criterion `bogus`",
        ),
        ("on app=a app=b: close-window", "`app` appears twice"),
        ("on app=a app_id=b: close-window", "`app` appears twice"),
        (
            "on floating tiled: close-window",
            "`floating` appears twice",
        ),
        (r#"on title="open: close-window"#, "unclosed quote"),
        ("on app=: close-window", "`app` needs a value"),
        ("on app: close-window", "`app` needs a value: app=<value>"),
        ("on id=0: close-window", "positive window id"),
        ("on id=x: close-window", "positive window id"),
        ("on pid=-3: close-window", "positive process id"),
        ("on focused=maybe: close-window", "yes or no"),
        ("on title_regex='(': close-window", "invalid `title_regex`"),
        (r#"on title=a"b": close-window"#, "unexpected `\"`"),
        ("on =x: close-window", "expected a criterion name"),
        ("on app=kitty: frobnicate", "unknown action: frobnicate"),
        ("on app=kitty: on id=2: close-window", "another scope"),
        ("on app=kitty: set-urgent:4", "already names its window"),
        ("on app=kitty\n: close-window", "control characters"),
        ("on output=: close-window", "`output` needs a value"),
        (
            "on pick=first app=a: close-window",
            "`pick` takes recent or all",
        ),
        ("on pick: close-window", "`pick` needs a value"),
    ];
    for (text, want) in cases {
        let reason = error(text);
        assert!(reason.contains(want), "{text:?}: {reason}");
    }
}

#[test]
fn scopes_are_bounded() {
    let many = (0..=MAX_SCOPE_CRITERIA)
        .map(|n| format!("k{n}=v"))
        .collect::<Vec<_>>()
        .join(" ");
    let reason = error(&format!("on {many}: close-window"));
    assert!(reason.contains("at most"), "{reason}");

    let long = "x".repeat(MAX_SCOPE_VALUE_BYTES + 1);
    for text in [
        format!("on title={long}: close-window"),
        format!("on title=\"{long}\": close-window"),
    ] {
        let reason = error(&text);
        assert!(reason.contains("longer than"), "{reason}");
    }
    // An unknown key is not echoed back whole.
    let key = "k".repeat(64 * 1024);
    let reason = error(&format!("on {key}=1: close-window"));
    assert!(
        reason.contains("criterion name is longer than"),
        "{}",
        reason.len()
    );
    assert!(reason.len() < 200, "{}", reason.len());

    let fits = "x".repeat(MAX_SCOPE_VALUE_BYTES);
    assert!(parse_action(&format!("on title={fits}: close-window")).is_some());
}

#[test]
fn only_the_on_prefix_with_whitespace_starts_a_scope() {
    // Plain actions are untouched, including ones that start with "on".
    assert!(matches!(
        parse_action("close-window"),
        Some(Action::CloseWindow)
    ));
    assert!(parse_action("on").is_none());
    assert!(parse_action("onapp=kitty: close-window").is_none());
    assert_eq!(
        unparsed_action_error("onapp=kitty: close-window"),
        "unknown action: onapp=kitty: close-window"
    );
}

#[test]
fn wave_binds_carry_a_quoted_scope() {
    let entries = crate::wave::evaluate(
        "bind Super+X { \"on title='Inbox: Mail' app=thunderbird: close-window\" }\n",
        std::path::Path::new("test.wave"),
    )
    .expect("evaluates");
    let (raw, mut warnings) = super::warnings::capture(|| super::lower_entries(&entries));
    let (config, from_raw) = Config::from_raw(raw);
    warnings.extend(from_raw);
    assert!(warnings.is_empty(), "{warnings:?}");
    let bind = config
        .keybinds
        .iter()
        .find(|bind| bind.combo == "Super+X")
        .expect("the scoped bind");
    let Action::Scoped(scoped) = &bind.action else {
        panic!("{:?}", bind.action);
    };
    assert_eq!(scoped.scope.rule.title.as_deref(), Some("Inbox: Mail"));
    assert_eq!(scoped.scope.rule.app_id.as_deref(), Some("thunderbird"));
}

#[test]
fn a_bind_with_an_invalid_scope_reports_the_reason() {
    let entries = crate::wave::evaluate(
        "bind Super+X { \"on bogus=1: close-window\" }\n\
         bind Super+Y { \"on app=kitty: workspace:2\" }\n\
         bind Super+Z { frobnicate }\n",
        std::path::Path::new("test.wave"),
    )
    .expect("evaluates");
    let (raw, mut warnings) = super::warnings::capture(|| super::lower_entries(&entries));
    let (config, from_raw) = Config::from_raw(raw);
    warnings.extend(from_raw);
    assert!(config
        .keybinds
        .iter()
        .all(|bind| !matches!(bind.action, Action::Scoped(_))));
    let find = |combo: &str| {
        warnings
            .iter()
            .find(|warning| warning.contains(combo))
            .unwrap_or_else(|| panic!("no warning for {combo}: {warnings:?}"))
            .clone()
    };
    let x = find("Super+X");
    assert!(
        x.contains("Invalid window scope") && x.contains("unknown scope criterion `bogus`"),
        "{x}"
    );
    let y = find("Super+Y");
    assert!(y.contains("takes no scope"), "{y}");
    assert!(find("Super+Z").contains("Unknown action"));
}
