use super::*;

use serde_json::json;
use std::path::PathBuf;

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| word.to_string()).collect()
}

fn action_of(words: &[&str]) -> String {
    let request = build_request(&args(words)).unwrap_or_else(|error| panic!("{words:?}: {error}"));
    request["action"]
        .as_str()
        .unwrap_or_else(|| panic!("{words:?} has no action: {request}"))
        .to_string()
}

#[test]
fn devices_accepts_a_trailing_json_flag_and_no_arguments() {
    let mut command = args(&["devices", "--json"]);
    assert!(take_trailing_json_flag(&mut command));
    assert_eq!(
        build_request(&command).unwrap(),
        json!({"request": "devices"})
    );
    assert!(build_request(&args(&["devices", "pointer"])).is_err());
}

#[test]
fn workspace_shorthands_build_action_strings() {
    for (words, expected) in [
        (&["workspace", "3"][..], "workspace:3"),
        (&["workspace", "my", "name"][..], "workspace:my name"),
        (&["workspace-on", "DP-1", "2"][..], "workspace-on:DP-1:2"),
        (&["move-to-workspace", "4"][..], "move-to-workspace:4"),
        (&["swap-workspaces", "DP-2"][..], "swap-workspaces:DP-2"),
        (&["mode", "nav"][..], "mode:nav"),
        (&["engine", "ocean"][..], "engine:ocean"),
        (
            &["set-workspace-name", "--workspace", "2", "web"][..],
            "set-workspace-name --workspace 2 web",
        ),
        (
            &["set-workspace-name", "my", "name"][..],
            "set-workspace-name my name",
        ),
        (&["unset-workspace-name"][..], "unset-workspace-name"),
        (&["move-workspace-up"][..], "move-workspace-up"),
        (
            &["move-workspace-to-index", "3"][..],
            "move-workspace-to-index 3",
        ),
        (
            &["hide-layer", "panel", "DP-1"][..],
            "hide-layer panel DP-1",
        ),
        (&["toggle-layer", "panel"][..], "toggle-layer panel"),
    ] {
        assert_eq!(action_of(words), expected, "{words:?}");
    }
}

#[test]
fn incomplete_shorthands_fall_through_to_a_passthrough_action() {
    for (words, expected) in [
        (&["workspace"][..], "workspace"),
        (&["workspace-on", "DP-1"][..], "workspace-on DP-1"),
        (&["engine"][..], "engine"),
        (&["engine", "a", "b"][..], "engine a b"),
        (&["reload", "x"][..], "reload x"),
        (&["batch"][..], "batch"),
        (&["eval"][..], "eval"),
    ] {
        assert_eq!(action_of(words), expected, "{words:?}");
    }
}

#[test]
fn reload_maps_to_the_reload_config_action() {
    assert_eq!(action_of(&["reload"]), "reload-config");
}

#[test]
fn screencasts_query_and_stop_shorthand_build_expected_requests() {
    assert_eq!(
        build_request(&args(&["screencasts"])).unwrap(),
        json!({ "request": "screencasts" })
    );
    assert!(build_request(&args(&["screencasts", "extra"])).is_err());
    let mut query = args(&["screencasts", "--json"]);
    assert!(take_trailing_json_flag(&mut query));
    assert_eq!(query, args(&["screencasts"]));
    assert_eq!(action_of(&["screencast", "stop", "5"]), "screencast-stop:5");
    assert_eq!(action_of(&["screencast-stop", "5"]), "screencast-stop 5");
    assert!(build_request(&args(&["screencast", "stop", "0"])).is_err());
    assert!(build_request(&args(&["screencast"])).is_err());
}

#[test]
fn screencast_answer_builds_the_action_with_the_json_intact() {
    let json = r#"{"version":1,"selections":[{"kind":"monitor","output":"DP-1"}]}"#;
    let expected = format!("screencast-answer 4 {json}");
    assert_eq!(action_of(&["screencast", "answer", "4", json]), expected);
    assert_eq!(action_of(&["screencast-answer", "4", json]), expected);
    // A shell that split the object into words still sends it whole.
    assert_eq!(
        action_of(&[
            "screencast",
            "answer",
            "4",
            r#"{"version":1,"#,
            r#""cancelled":true}"#
        ]),
        r#"screencast-answer 4 {"version":1, "cancelled":true}"#
    );
    for bad in [
        &["screencast", "answer"][..],
        &["screencast", "answer", "4"],
        &["screencast", "answer", "0", json],
        &["screencast", "answer", "x", json],
        &["screencast", "answer", "4", "not json"],
        &["screencast", "answer", "4", "[1]"],
        &["screencast-answer", "4"],
    ] {
        assert!(build_request(&args(bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn overview_queries_and_runs_the_overview_actions() {
    assert_eq!(
        build_request(&args(&["overview"])).unwrap(),
        json!({ "request": "overview" })
    );
    assert_eq!(action_of(&["overview", "open"]), "overview-open");
    assert_eq!(action_of(&["overview", "close"]), "overview-close");
    assert_eq!(action_of(&["overview", "toggle"]), "toggle-overview");
    assert_eq!(
        action_of(&["overview", "open", "spread"]),
        "overview-open:spread"
    );
    assert_eq!(
        action_of(&["overview", "open", "rows"]),
        "overview-open:rows"
    );
    assert_eq!(
        action_of(&["overview", "toggle", "spread"]),
        "toggle-overview:spread"
    );
    assert!(build_request(&args(&["overview", "close", "spread"])).is_err());
    assert!(build_request(&args(&["overview", "open", "grid"])).is_err());
    assert!(build_request(&args(&["overview", "sideways"])).is_err());
    assert!(build_request(&args(&["overview", "open", "now"])).is_err());
    let mut query = args(&["overview", "--json"]);
    assert!(take_trailing_json_flag(&mut query));
    assert_eq!(query, args(&["overview"]));
}

#[test]
fn load_config_requires_a_real_file() {
    let error = build_request(&args(&["load-config", "/nonexistent/file.wave"]))
        .expect_err("a missing config file must be rejected");
    assert!(error.contains("not a file"), "{error}");

    let path = std::env::temp_dir().join(format!("tidewm-tidectl-{}.wave", std::process::id()));
    std::fs::write(&path, "theme { }\n").unwrap_or_else(|error| panic!("write {path:?}: {error}"));
    let result = build_request(&args(&["load-config", &path.to_string_lossy()]));
    std::fs::remove_file(&path).unwrap_or_else(|error| panic!("remove {path:?}: {error}"));
    let request = result.unwrap_or_else(|error| panic!("load-config {path:?}: {error}"));
    let absolute =
        std::path::absolute(&path).unwrap_or_else(|error| panic!("absolute {path:?}: {error}"));
    assert_eq!(
        request["action"],
        json!(format!("load-config-file:{}", absolute.display()))
    );
}

#[test]
fn batch_eval_and_action_keep_their_arguments() {
    assert_eq!(
        build_request(&args(&["batch", "a", "b", "c"]))
            .unwrap_or_else(|error| panic!("batch: {error}")),
        json!({"request":"batch","actions":["a","b","c"]})
    );
    assert_eq!(
        build_request(&args(&["eval", "theme.primary"]))
            .unwrap_or_else(|error| panic!("eval: {error}")),
        json!({"request":"eval","expression":"theme.primary"})
    );
    assert_eq!(
        build_request(&args(&["eval", "a", "+", "b"]))
            .unwrap_or_else(|error| panic!("eval: {error}")),
        json!({"request":"eval","expression":"a + b"})
    );
    assert_eq!(action_of(&["action", "toggle-floating"]), "toggle-floating");
    assert_eq!(action_of(&["action", "spawn:a", "b"]), "spawn:a b");
}

#[test]
fn unknown_first_word_is_forwarded_as_an_action() {
    assert_eq!(action_of(&["frobnicate", "x"]), "frobnicate x");
}

#[test]
fn a_scope_reaches_the_compositor_as_one_action_string() {
    assert_eq!(
        action_of(&["on", "app=firefox:", "close-window"]),
        "on app=firefox: close-window"
    );
    assert_eq!(
        action_of(&["on title=\"Inbox: Mail\": focus-window"]),
        "on title=\"Inbox: Mail\": focus-window"
    );
    assert_eq!(
        action_of(&["action", "on id=4: toggle-floating"]),
        "on id=4: toggle-floating"
    );
}

#[test]
fn focus_window_requires_a_positive_number() {
    for words in [&["focus-window", "0"][..], &["focus-window", "abc"][..]] {
        assert!(
            build_request(&args(words)).is_err(),
            "{words:?} should be rejected"
        );
    }
    assert_eq!(
        build_request(&args(&["focus-window", "5"]))
            .unwrap_or_else(|error| panic!("focus-window 5: {error}")),
        json!({"request":"focus-window","window_id":5})
    );
}

#[test]
fn focus_app_with_an_empty_name_falls_through() {
    assert_eq!(action_of(&["focus-app", ""]), "focus-app ");
    assert_eq!(
        build_request(&args(&["focus-app", "firefox"]))
            .unwrap_or_else(|error| panic!("focus-app firefox: {error}")),
        json!({"request":"focus-app","app_id":"firefox"})
    );
}

#[test]
fn resolve_window_rejects_incomplete_and_invalid_selectors() {
    for words in [
        &["resolve-window"][..],
        &["resolve-window", "--pid"][..],
        &["resolve-window", "--pid", "0"][..],
        &["resolve-window", "--bogus", "1"][..],
        &["resolve-window", "--app-id", ""][..],
    ] {
        assert!(
            build_request(&args(words)).is_err(),
            "{words:?} should be rejected"
        );
    }
}

#[test]
fn resolve_window_rejects_duplicate_selectors() {
    let error = build_request(&args(&["resolve-window", "--pid", "5", "--pid", "6"]))
        .expect_err("a duplicate selector must be rejected");
    assert!(error.contains("duplicate selector"), "{error}");
}

#[test]
fn resolve_window_accepts_all_three_selectors_together() {
    assert_eq!(
        build_request(&args(&[
            "resolve-window",
            "--pid",
            "5",
            "--app-id",
            "firefox",
            "--window-id",
            "7",
        ]))
        .unwrap_or_else(|error| panic!("resolve-window with all selectors: {error}")),
        json!({"request":"resolve-window","pid":5,"app_id":"firefox","window_id":7})
    );
}

#[test]
fn pick_window_timeout_must_be_within_one_to_120_seconds() {
    assert_eq!(
        build_request(&args(&["pick-window", "--timeout", "1"]))
            .unwrap_or_else(|error| panic!("pick-window 1: {error}")),
        json!({"request":"pick-window","timeout_ms":1000})
    );
    assert_eq!(
        build_request(&args(&["pick-window", "--timeout", "120"]))
            .unwrap_or_else(|error| panic!("pick-window 120: {error}")),
        json!({"request":"pick-window","timeout_ms":120000})
    );
    for words in [
        &["pick-window", "--timeout", "121"][..],
        &["pick-window", "--timeout", "abc"][..],
    ] {
        let error = build_request(&args(words)).expect_err("out-of-range timeout");
        assert!(error.contains("1 to 120 seconds"), "{words:?}: {error}");
    }
}

#[test]
fn pick_window_rejects_a_missing_value_or_extra_words() {
    for words in [
        &["pick-window", "--timeout"][..],
        &["pick-window", "--timeout", "5", "x"][..],
    ] {
        let error = build_request(&args(words)).expect_err("bad pick-window invocation");
        assert!(error.contains("usage"), "{words:?}: {error}");
    }
}

#[test]
fn pick_region_takes_the_same_bounded_timeout() {
    assert_eq!(
        build_request(&args(&["pick-region"])).unwrap(),
        serde_json::json!({"request":"pick-region"})
    );
    assert_eq!(
        build_request(&args(&["pick-region", "--timeout", "60"])).unwrap(),
        serde_json::json!({"request":"pick-region","timeout_ms":60000})
    );
    for words in [
        &["pick-region", "--timeout", "0"][..],
        &["pick-region", "--timeout", "121"],
        &["pick-region", "now"],
    ] {
        assert!(build_request(&args(words)).is_err(), "{words:?}");
    }
}

#[test]
fn pick_color_rejects_a_non_numeric_timeout() {
    let error = build_request(&args(&["pick-color", "--timeout", "abc"]))
        .expect_err("a non-numeric timeout must be rejected");
    assert!(error.contains("1 to 120 seconds"), "{error}");
}

#[test]
fn trailing_json_flag_is_removed_from_every_query() {
    for query in QUERIES {
        for flag in ["--json", "-j"] {
            let mut query_args = args(&[query, flag]);
            assert!(
                take_trailing_json_flag(&mut query_args),
                "{query} {flag} should be taken"
            );
            assert_eq!(query_args, args(&[query]), "{query} {flag}");
        }
    }
}

#[test]
fn trailing_json_flag_must_be_last_and_after_a_query() {
    let mut not_last = args(&["outputs", "--json", "x"]);
    assert!(!take_trailing_json_flag(&mut not_last));
    assert_eq!(not_last, args(&["outputs", "--json", "x"]));

    let mut alone = args(&["--json"]);
    assert!(!take_trailing_json_flag(&mut alone));
    assert_eq!(alone, args(&["--json"]));
}

#[test]
fn join_quoted_quotes_only_arguments_that_need_it() {
    assert_eq!(join_quoted(&args(&["plain"])), "plain");
    assert_eq!(join_quoted(&args(&[""])), "''");
    assert_eq!(join_quoted(&args(&["it's"])), r"'it'\''s'");
    assert_eq!(join_quoted(&args(&[r#"say "hi""#])), r#"'say "hi"'"#);
    assert_eq!(join_quoted(&args(&[r"a\b"])), r"'a\b'");
    assert_eq!(join_quoted(&args(&["a\tb"])), "'a\tb'");
    assert_eq!(join_quoted(&args(&["a", "b c"])), "a 'b c'");
}

#[test]
fn doctor_accepts_repeated_json_flags_and_rejects_unknown_words() {
    assert_eq!(
        parse_doctor_args(&args(&["--json", "--json"]), false),
        Ok(true)
    );
    assert!(parse_doctor_args(&args(&["bogus"]), false).is_err());
}

#[test]
fn report_output_rejects_a_missing_value_and_keeps_the_last_duplicate() {
    assert!(parse_report_output(&args(&["--output"])).is_err());
    assert!(parse_report_output(&args(&["-o"])).is_err());
    assert_eq!(
        parse_report_output(&args(&["--output", "a", "--output", "b"])),
        Ok(PathBuf::from("b"))
    );
}

#[test]
fn cpu_percent_returns_zero_for_a_zero_length_window() {
    let snapshot = json!({ "cpu_user_us": 10u64, "cpu_system_us": 5u64 });
    assert_eq!(cpu_percent(&snapshot, &snapshot, Duration::ZERO), Some(0.0));
}

#[test]
fn cpu_percent_saturates_when_counters_go_backwards() {
    let first = json!({ "cpu_user_us": 100u64, "cpu_system_us": 50u64 });
    let second = json!({ "cpu_user_us": 90u64, "cpu_system_us": 40u64 });
    assert_eq!(
        cpu_percent(&first, &second, Duration::from_secs(1)),
        Some(0.0)
    );
}

mod binds_tests;
