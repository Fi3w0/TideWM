use super::*;

fn request(input: &str) -> Request {
    serde_json::from_str::<Request>(input).unwrap_or_else(|error| panic!("parse {input}: {error}"))
}

#[test]
fn parameterless_requests_parse_to_their_variants() {
    let cases = [
        (r#"{"request":"outputs"}"#, "Outputs"),
        (r#"{"request":"workspaces"}"#, "Workspaces"),
        (r#"{"request":"windows"}"#, "Windows"),
        (r#"{"request":"focused-window"}"#, "FocusedWindow"),
        (r#"{"request":"focused-output"}"#, "FocusedOutput"),
        (r#"{"request":"pointer-output"}"#, "PointerOutput"),
        (r#"{"request":"layers"}"#, "Layers"),
        (r#"{"request":"hidden-layers"}"#, "HiddenLayers"),
        (r#"{"request":"active-mode"}"#, "ActiveMode"),
        (r#"{"request":"keyboard-layouts"}"#, "KeyboardLayouts"),
        (r#"{"request":"devices"}"#, "Devices"),
        (r#"{"request":"diagnostics"}"#, "Diagnostics"),
        (r#"{"request":"depth"}"#, "Depth"),
        (r#"{"request":"perf"}"#, "Perf"),
        (r#"{"request":"ebb-stats"}"#, "EbbStats"),
        (r#"{"request":"screencasts"}"#, "Screencasts"),
        (r#"{"request":"overview"}"#, "Overview"),
    ];
    for (input, expected) in cases {
        let parsed = request(input);
        assert_eq!(format!("{parsed:?}"), expected, "{input}");
    }
}

#[test]
fn ebb_run_parses_the_default_and_deep_flags() {
    assert!(matches!(
        request(r#"{"request":"ebb-run"}"#),
        Request::EbbRun { deep: false }
    ));
    assert!(matches!(
        request(r#"{"request":"ebb-run","deep":true}"#),
        Request::EbbRun { deep: true }
    ));
}

#[test]
fn focus_window_parses_an_unsigned_window_id() {
    assert!(matches!(
        request(r#"{"request":"focus-window","window_id":7}"#),
        Request::FocusWindow { window_id: 7 }
    ));
}

#[test]
fn focus_app_parses_an_app_id() {
    assert!(matches!(
        request(r#"{"request":"focus-app","app_id":"x"}"#),
        Request::FocusApp { app_id } if app_id == "x"
    ));
}

#[test]
fn action_and_batch_parse_their_string_lists() {
    assert!(matches!(
        request(r#"{"request":"action","action":"close-window"}"#),
        Request::Action { action } if action == "close-window"
    ));
    match request(r#"{"request":"batch","actions":["a","b"]}"#) {
        Request::Batch { actions } => assert_eq!(actions, vec!["a", "b"]),
        other => panic!("expected Batch, got {other:?}"),
    }
}

#[test]
fn eval_parses_its_expression() {
    assert!(matches!(
        request(r#"{"request":"eval","expression":"1+1"}"#),
        Request::Eval { expression } if expression == "1+1"
    ));
}

#[test]
fn resolve_window_parses_with_each_selector_absent_or_present() {
    match request(r#"{"request":"resolve-window"}"#) {
        Request::ResolveWindow {
            window_id,
            app_id,
            pid,
        } => {
            assert!(window_id.is_none());
            assert!(app_id.is_none());
            assert!(pid.is_none());
        }
        other => panic!("expected ResolveWindow, got {other:?}"),
    }
    assert!(matches!(
        request(r#"{"request":"resolve-window","pid":5}"#),
        Request::ResolveWindow { pid: Some(5), .. }
    ));
}

#[test]
fn malformed_requests_are_errors_not_panics() {
    for input in [
        r#"{"request":"focus-window"}"#,
        r#"{"request":"focus-window","window_id":"7"}"#,
        r#"{"request":"focus-window","window_id":-1}"#,
        r#"{"request":"focus-window","window_id":1.5}"#,
        r#"{"request":"batch","actions":"x"}"#,
        r#"{"request":"batch"}"#,
        r#"{"request":"action"}"#,
        r#"{"request":"nope"}"#,
        r#"{"request":"Outputs"}"#,
        "{}",
        "[]",
        "null",
        r#""outputs""#,
        "",
        r#"{"request":"outputs""#,
    ] {
        assert!(
            serde_json::from_str::<Request>(input).is_err(),
            "{input} should not parse"
        );
    }
}

#[test]
fn unknown_request_fields_are_ignored() {
    // serde ignores unknown fields by default, so extra keys are part of
    // the accepted contract rather than a parse error.
    assert!(matches!(
        request(r#"{"request":"outputs","extra":1}"#),
        Request::Outputs
    ));
}

#[test]
fn pick_window_takes_an_optional_timeout() {
    for input in [
        r#"{"request":"pick-window"}"#,
        r#"{"request":"pick-window","timeout_ms":null}"#,
    ] {
        assert!(matches!(
            request(input),
            Request::PickWindow { timeout_ms: None }
        ));
    }
    assert!(matches!(
        request(r#"{"request":"pick-window","timeout_ms":1000}"#),
        Request::PickWindow {
            timeout_ms: Some(1000)
        }
    ));
    for input in [
        r#"{"request":"pick-window","timeout_ms":-5}"#,
        r#"{"request":"pick-window","timeout_ms":"x"}"#,
    ] {
        assert!(
            serde_json::from_str::<Request>(input).is_err(),
            "{input} should not parse"
        );
    }
}

#[test]
fn pick_color_takes_the_same_optional_timeout() {
    assert!(matches!(
        request(r#"{"request":"pick-color","timeout_ms":null}"#),
        Request::PickColor { timeout_ms: None }
    ));
    assert!(matches!(
        request(r#"{"request":"pick-color","timeout_ms":1000}"#),
        Request::PickColor {
            timeout_ms: Some(1000)
        }
    ));
    assert!(
        serde_json::from_str::<Request>(r#"{"request":"pick-color","timeout_ms":-5}"#).is_err()
    );
}

#[test]
fn subscribe_parses_empty_explicit_and_duplicate_filters() {
    match request(r#"{"request":"subscribe","events":[]}"#) {
        Request::Subscribe {
            events: Some(events),
        } => assert!(events.is_empty()),
        other => panic!("expected Subscribe with an empty filter, got {other:?}"),
    }
    match request(r#"{"request":"subscribe","events":["window","ebb","screencast"]}"#) {
        Request::Subscribe {
            events: Some(events),
        } => {
            assert_eq!(
                events,
                vec![EventKind::Window, EventKind::Ebb, EventKind::Screencast]
            );
        }
        other => panic!("expected Subscribe with a filter, got {other:?}"),
    }
    match request(r#"{"request":"subscribe","events":["window","window"]}"#) {
        Request::Subscribe {
            events: Some(events),
        } => {
            assert_eq!(events, vec![EventKind::Window, EventKind::Window]);
        }
        other => panic!("expected Subscribe with duplicates, got {other:?}"),
    }
    for input in [
        r#"{"request":"subscribe","events":["bogus"]}"#,
        r#"{"request":"subscribe","events":["window",1]}"#,
    ] {
        assert!(
            serde_json::from_str::<Request>(input).is_err(),
            "{input} should not parse"
        );
    }
}

#[test]
fn set_depth_without_fields_parses_to_an_empty_update() {
    match request(r#"{"request":"set-depth"}"#) {
        Request::SetDepth { settings } => {
            assert!(settings.enabled.is_none());
            assert!(settings.sink_after_ms.is_none());
            assert!(settings.wake.is_none());
            assert!(settings.look.is_none());
            assert!(settings.color.is_none());
            assert!(settings.background.is_none());
            assert!(settings.background_fit.is_none());
        }
        other => panic!("expected SetDepth, got {other:?}"),
    }
}

#[test]
fn set_depth_rejects_wrong_types_and_negative_numbers() {
    for input in [
        r#"{"request":"set-depth","enabled":"yes"}"#,
        r#"{"request":"set-depth","sink_after_ms":-1}"#,
    ] {
        assert!(
            serde_json::from_str::<Request>(input).is_err(),
            "{input} should not parse"
        );
    }
}

#[test]
fn set_depth_accepts_the_compatibility_aliases() {
    match request(r#"{"request":"set-depth","after_ms":100}"#) {
        Request::SetDepth { settings } => assert_eq!(settings.sink_after_ms, Some(100)),
        other => panic!("expected SetDepth, got {other:?}"),
    }
    match request(r#"{"request":"set-depth","image":"x"}"#) {
        Request::SetDepth { settings } => assert_eq!(settings.background.as_deref(), Some("x")),
        other => panic!("expected SetDepth, got {other:?}"),
    }
    match request(r#"{"request":"set-depth","fit":"contain"}"#) {
        Request::SetDepth { settings } => {
            assert_eq!(
                settings.background_fit,
                Some(config::DepthBackgroundFit::Contain)
            );
        }
        other => panic!("expected SetDepth, got {other:?}"),
    }
}

#[test]
fn set_depth_rejects_a_field_that_names_both_aliases() {
    // serde treats the second spelling as a duplicate field rather than
    // letting one silently win.
    assert!(serde_json::from_str::<Request>(
        r#"{"request":"set-depth","background":"a","image":"b"}"#
    )
    .is_err());
}

#[test]
fn eval_accepts_a_64_kib_expression() {
    // MAX_REQUEST_BYTES is enforced by the connection reader, not serde, so
    // a large expression still deserializes without panicking.
    let expression = "x".repeat(64 * 1024);
    let input = serde_json::to_string(&json!({
        "request": "eval",
        "expression": expression,
    }))
    .unwrap_or_else(|error| panic!("serialize large eval request: {error}"));
    match serde_json::from_str::<Request>(&input) {
        Ok(Request::Eval { expression }) => assert_eq!(expression.len(), 64 * 1024),
        other => panic!("expected a 64 KiB Eval, got {other:?}"),
    }
}
