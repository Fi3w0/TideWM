//! Parser coverage for the small bindable actions added together in this
//! batch: `center-window`, the explicit monitor power actions, and the two
//! previous-target focus actions.

use super::*;

#[test]
fn center_window_parses_only_without_arguments() {
    assert!(matches!(
        parse_action("center-window"),
        Some(Action::CenterWindow)
    ));
    assert!(parse_action("center-window:1").is_none());
    assert!(parse_action("center-window:").is_none());
}

#[test]
fn monitor_power_actions_parse_exactly() {
    assert!(matches!(
        parse_action("power-off-monitors"),
        Some(Action::PowerOffMonitors)
    ));
    assert!(matches!(
        parse_action("power-on-monitors"),
        Some(Action::PowerOnMonitors)
    ));
    assert!(parse_action("power-off-monitors:1").is_none());
    assert!(parse_action("power-on-monitors:").is_none());
}

#[test]
fn focus_workspace_previous_parses_with_both_names() {
    assert!(matches!(
        parse_action("focus-workspace-previous"),
        Some(Action::FocusWorkspacePrevious)
    ));
    assert!(matches!(
        parse_action("workspace-previous"),
        Some(Action::FocusWorkspacePrevious)
    ));
    assert!(parse_action("workspace-previous:1").is_none());
    assert!(parse_action("focus-workspace-previous:").is_none());
}

#[test]
fn focus_window_previous_parses_only_without_arguments() {
    assert!(matches!(
        parse_action("focus-window-previous"),
        Some(Action::FocusWindowPrevious)
    ));
    assert!(parse_action("focus-window-previous:1").is_none());
    assert!(parse_action("focus-window-previous:").is_none());
}

#[test]
fn screencast_stop_parses_positive_ids_with_colon_or_space() {
    assert!(matches!(
        parse_action("screencast-stop:4"),
        Some(Action::ScreencastStop(4))
    ));
    assert!(matches!(
        parse_action("screencast-stop 12"),
        Some(Action::ScreencastStop(12))
    ));
    for bad in [
        "screencast-stop",
        "screencast-stop:",
        "screencast-stop:0",
        "screencast-stop:-1",
        "screencast-stop:abc",
        "screencast-stop 0",
    ] {
        assert!(parse_action(bad).is_none(), "{bad}");
    }
}

#[test]
fn screencast_answer_carries_a_positive_id_and_the_json_untouched() {
    let json = r#"{"version":1,"selections":[{"kind":"monitor","output":"DP-1"}]}"#;
    let Some(Action::ScreencastAnswer(answer)) =
        parse_action(&format!("screencast-answer 7 {json}"))
    else {
        panic!("a valid answer parses");
    };
    assert_eq!(answer.id, 7);
    assert_eq!(answer.response, json);
    // Case and inner spacing survive: only the outer whitespace is trimmed.
    let Some(Action::ScreencastAnswer(answer)) =
        parse_action("screencast-answer   9   {\"version\": 1, \"cancelled\": true}  ")
    else {
        panic!("extra spaces are tolerated");
    };
    assert_eq!(answer.id, 9);
    assert_eq!(answer.response, r#"{"version": 1, "cancelled": true}"#);
    for bad in [
        "screencast-answer",
        "screencast-answer ",
        "screencast-answer 7",
        "screencast-answer 7 ",
        "screencast-answer 0 {}",
        "screencast-answer -1 {}",
        "screencast-answer abc {}",
        "screencast-answer:7 {}",
    ] {
        assert!(parse_action(bad).is_none(), "{bad}");
    }
}
