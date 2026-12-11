use super::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn sample() -> Request {
    serde_json::from_str(SAMPLE_REQUEST).expect("the sample request parses")
}

fn keys(value: &Value) -> BTreeSet<String> {
    value.as_object().unwrap().keys().cloned().collect()
}

fn schema_keys(schema: &Value, field: &str) -> BTreeSet<String> {
    keys(&schema[field])
}

fn required(schema: &Value) -> BTreeSet<String> {
    schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn sample_request_round_trips() {
    let request = sample();
    assert_eq!(request.version, PROTOCOL_VERSION);
    assert_eq!(request.kind, REQUEST_TYPE);
    let again: Request = serde_json::from_slice(&serde_json::to_vec(&request).unwrap()).unwrap();
    assert_eq!(request, again);
}

#[test]
fn response_round_trips() {
    let response = Response {
        version: 1,
        cancelled: false,
        selections: vec![
            Selection::Monitor {
                output: "DP-1".into(),
            },
            Selection::Window { id: 12 },
            Selection::Virtual,
        ],
        remember: Some(true),
    };
    let text = serde_json::to_string(&response).unwrap();
    assert_eq!(parse_response(&text).unwrap(), response);
    assert!(text.contains(r#"{"kind":"window","id":12}"#), "{text}");
}

#[test]
fn request_schema_matches_the_structs() {
    let schema: Value = serde_json::from_str(REQUEST_SCHEMA).unwrap();
    let request = serde_json::to_value(sample()).unwrap();
    let props = &schema["properties"];

    assert_eq!(schema_keys(&schema, "properties"), keys(&request));
    let required_top = required(&schema);
    assert!(required_top.is_subset(&keys(&request)));
    // Fields the structs skip when empty are the optional ones.
    for optional in ["preselect", "virtual_display"] {
        assert!(!required_top.contains(optional), "{optional}");
    }

    for (name, value) in [
        ("remember", &request["remember"]),
        ("virtual_display", &request["virtual_display"]),
    ] {
        assert_eq!(
            schema_keys(&props[name], "properties"),
            keys(value),
            "{name}"
        );
        assert_eq!(required(&props[name]), keys(value), "{name}");
    }
    assert_eq!(
        schema_keys(&props["app"], "properties"),
        keys(&request["app"])
    );

    let output = &props["outputs"]["items"];
    assert_eq!(
        schema_keys(output, "properties"),
        keys(&request["outputs"][0])
    );
    // Everything but the refresh rate is always present.
    let mut output_required = keys(&request["outputs"][0]);
    output_required.remove("refresh_mhz");
    assert_eq!(required(output), output_required);

    let window = &props["windows"]["items"];
    let mut window_keys = BTreeSet::new();
    for entry in request["windows"].as_array().unwrap() {
        window_keys.extend(keys(entry));
    }
    assert_eq!(schema_keys(window, "properties"), window_keys);
    assert!(required(window).is_subset(&window_keys));
    // Every window key the sample sets beyond `required` is optional.
    for key in ["app_id", "output", "workspace"] {
        assert!(!required(window).contains(key), "{key}");
    }
}

#[test]
fn response_schema_matches_the_struct() {
    let schema: Value = serde_json::from_str(RESPONSE_SCHEMA).unwrap();
    let full = serde_json::to_value(Response {
        version: 1,
        cancelled: true,
        selections: vec![],
        remember: Some(false),
    })
    .unwrap();
    assert_eq!(schema_keys(&schema, "properties"), keys(&full));
    assert_eq!(required(&schema), BTreeSet::from(["version".to_string()]));
}

#[test]
fn schema_constants_track_the_code() {
    let request: Value = serde_json::from_str(REQUEST_SCHEMA).unwrap();
    let response: Value = serde_json::from_str(RESPONSE_SCHEMA).unwrap();
    for schema in [&request, &response] {
        assert_eq!(schema["properties"]["version"]["const"], PROTOCOL_VERSION);
    }
    assert_eq!(request["properties"]["type"]["const"], REQUEST_TYPE);
    assert_eq!(
        request["properties"]["outputs"]["maxItems"],
        MAX_OUTPUTS as u64
    );
    assert_eq!(
        request["properties"]["windows"]["maxItems"],
        MAX_WINDOWS as u64
    );
    assert_eq!(
        response["properties"]["selections"]["maxItems"],
        MAX_SELECTIONS as u64
    );
}

fn answer(request: &Request, line: &str) -> Result<Verdict, ResponseError> {
    validate(request, parse_response(line)?)
}

#[test]
fn valid_answers_become_selections() {
    let request = sample();
    assert_eq!(
        answer(
            &request,
            r#"{"version":1,"selections":[{"kind":"window","id":12}],"remember":true}"#
        ),
        Ok(Verdict::Selected {
            selections: vec![Selection::Window { id: 12 }],
            remember: Some(true),
        })
    );
    assert_eq!(
        answer(
            &request,
            r#"{"version":1,"selections":[{"kind":"monitor","output":"HDMI-A-1"}]}"#
        ),
        Ok(Verdict::Selected {
            selections: vec![Selection::Monitor {
                output: "HDMI-A-1".into()
            }],
            remember: None,
        })
    );
    assert_eq!(
        answer(
            &request,
            r#"{"version":1,"selections":[{"kind":"virtual"}]}"#
        ),
        Ok(Verdict::Selected {
            selections: vec![Selection::Virtual],
            remember: None,
        })
    );
    // Unknown fields are ignored so a newer chooser keeps working.
    assert_eq!(
        answer(
            &request,
            r#"{"version":1,"future":{"a":1},"selections":[{"kind":"window","id":14,"note":"x"}]}"#
        ),
        Ok(Verdict::Selected {
            selections: vec![Selection::Window { id: 14 }],
            remember: None,
        })
    );
}

#[test]
fn cancel_is_valid_whatever_else_it_carries() {
    let request = sample();
    for line in [
        r#"{"version":1,"cancelled":true}"#,
        r#"{"version":1,"cancelled":true,"selections":[{"kind":"window","id":999}]}"#,
    ] {
        assert_eq!(answer(&request, line), Ok(Verdict::Cancelled), "{line}");
    }
}

#[test]
fn hostile_answers_are_rejected() {
    let request = sample();
    let cases = [
        ("", "empty"),
        ("not json", "garbage"),
        (
            r#"{"version":1,"selections":[{"kind":"window""#,
            "truncated",
        ),
        (r#"[1,2,3]"#, "wrong top-level type"),
        (
            r#"{"selections":[{"kind":"window","id":12}]}"#,
            "no version",
        ),
        (
            r#"{"version":2,"selections":[{"kind":"window","id":12}]}"#,
            "future version",
        ),
        (r#"{"version":1}"#, "selects nothing"),
        (r#"{"version":1,"selections":[]}"#, "empty selections"),
        (
            r#"{"version":1,"selections":[{"kind":"window","id":999}]}"#,
            "invented window",
        ),
        (
            r#"{"version":1,"selections":[{"kind":"window","id":-1}]}"#,
            "negative id",
        ),
        (
            r#"{"version":1,"selections":[{"kind":"window","id":1.5}]}"#,
            "fractional id",
        ),
        (
            r#"{"version":1,"selections":[{"kind":"monitor","output":"nope"}]}"#,
            "invented output",
        ),
        (
            r#"{"version":1,"selections":[{"kind":"desktop"}]}"#,
            "unknown kind",
        ),
        (
            r#"{"version":1,"selections":[{"kind":"window"}]}"#,
            "window without id",
        ),
        (
            r#"{"version":1,"selections":[{"kind":"window","id":12},{"kind":"window","id":14}]}"#,
            "two selections when one is allowed",
        ),
    ];
    for (line, why) in cases {
        assert!(answer(&request, line).is_err(), "{why}: {line}");
    }
}

#[test]
fn unoffered_kinds_are_rejected_even_when_the_id_exists() {
    let mut request = sample();
    request.source_types = vec![SourceKind::Monitor];
    assert!(answer(
        &request,
        r#"{"version":1,"selections":[{"kind":"window","id":12}]}"#
    )
    .is_err());
    assert!(answer(
        &request,
        r#"{"version":1,"selections":[{"kind":"virtual"}]}"#
    )
    .is_err());
    request.source_types = vec![SourceKind::Window, SourceKind::Virtual];
    request.virtual_display = None;
    assert!(answer(
        &request,
        r#"{"version":1,"selections":[{"kind":"virtual"}]}"#
    )
    .is_err());
    assert!(answer(
        &request,
        r#"{"version":1,"selections":[{"kind":"monitor","output":"DP-1"}]}"#
    )
    .is_err());
}

#[test]
fn several_selections_need_the_request_to_allow_them() {
    let mut request = sample();
    request.multiple = true;
    let line = r#"{"version":1,"selections":[{"kind":"window","id":12},{"kind":"window","id":14},{"kind":"window","id":12}]}"#;
    assert_eq!(
        answer(&request, line),
        Ok(Verdict::Selected {
            selections: vec![Selection::Window { id: 12 }, Selection::Window { id: 14 }],
            remember: None,
        })
    );
    let many = format!(
        r#"{{"version":1,"selections":[{}]}}"#,
        vec![r#"{"kind":"window","id":12}"#; MAX_SELECTIONS + 1].join(",")
    );
    assert_eq!(
        answer(&request, &many),
        Err(ResponseError::TooMany(MAX_SELECTIONS + 1))
    );
}

#[test]
fn error_text_does_not_echo_unbounded_answers() {
    let request = sample();
    let long = "x".repeat(10_000);
    let line = json!({"version": 1, "selections": [{"kind": "monitor", "output": long}]});
    let err = answer(&request, &line.to_string()).unwrap_err().to_string();
    assert!(err.len() < 200, "{}", err.len());
}

fn window(id: u64, title: String) -> WindowInfo {
    WindowInfo {
        id,
        app_id: Some("app".into()),
        title,
        width: 100,
        height: 100,
        output: None,
        workspace: None,
        focused: false,
    }
}

#[test]
fn encode_cuts_text_and_caps_lists() {
    let mut request = sample();
    request.windows = (1..=(MAX_WINDOWS as u64 + 50))
        .map(|id| window(id, "t".into()))
        .collect();
    request.windows[0].title = "é".repeat(MAX_TEXT_CHARS * 3);
    request.windows[0].app_id = Some("a".repeat(5000));
    let bytes = request.encode();
    let parsed: Request = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(parsed.windows.len(), MAX_WINDOWS);
    assert_eq!(parsed.windows[0].title.chars().count(), MAX_TEXT_CHARS);
    assert_eq!(
        parsed.windows[0].app_id.as_ref().unwrap().chars().count(),
        MAX_TEXT_CHARS
    );
}

#[test]
fn an_output_without_a_refresh_rate_omits_it_and_still_parses() {
    let mut request = sample();
    request.outputs[0].refresh_mhz = None;
    let value = serde_json::to_value(&request).unwrap();
    assert!(value["outputs"][0].get("refresh_mhz").is_none());
    assert_eq!(value["outputs"][1]["refresh_mhz"], 60_000);
    let again: Request = serde_json::from_value(value).unwrap();
    assert_eq!(again, request);
    // A request from before the field existed still parses.
    let old = SAMPLE_REQUEST.replace(r#""refresh_mhz":143912,"#, "");
    let parsed: Request = serde_json::from_str(&old).unwrap();
    assert_eq!(parsed.outputs[0].refresh_mhz, None);
}

#[test]
fn encode_within_uses_the_smaller_budget() {
    let mut request = sample();
    for id in 100..140 {
        request.windows.push(window(id, "t".repeat(200)));
    }
    let limit = 4 * 1024;
    let bytes = request.encode_within(limit);
    assert!(bytes.len() <= limit);
    assert!(request.windows.len() < 42);
    // A window dropped for size is no longer offered.
    assert!(!request.offers(&Selection::Window { id: 139 }));
}

#[test]
fn encode_drops_windows_that_do_not_fit_and_stops_offering_them() {
    let mut request = sample();
    // 256 titles of 256 four-byte characters overflow the byte limit.
    request.windows = (1..=MAX_WINDOWS as u64)
        .map(|id| window(id, "\u{1F30A}".repeat(MAX_TEXT_CHARS)))
        .collect();
    let bytes = request.encode();
    assert!(bytes.len() <= MAX_REQUEST_BYTES, "{}", bytes.len());
    assert!(!request.windows.is_empty());
    assert!(request.windows.len() < MAX_WINDOWS);
    let last = request.windows.last().unwrap().id;
    assert!(request.offers(&Selection::Window { id: last }));
    assert!(!request.offers(&Selection::Window {
        id: MAX_WINDOWS as u64
    }));
    let parsed: Request = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(parsed.windows.len(), request.windows.len());
}

#[test]
fn a_region_of_an_offered_monitor_is_a_selection() {
    // DP-1 in the sample is 2560x1440 at 1.25: 2048x1152 logical.
    let request = sample();
    assert!(request.regions);
    let line = r#"{"version":1,"selections":[{"kind":"region","output":"DP-1","x":100,"y":50,"width":800,"height":600}]}"#;
    assert_eq!(
        answer(&request, line),
        Ok(Verdict::Selected {
            selections: vec![Selection::Region {
                output: "DP-1".into(),
                x: 100,
                y: 50,
                width: 800,
                height: 600,
            }],
            remember: None,
        })
    );
    // Hanging over an edge is fine; TideWM streams the part on the monitor.
    let over = r#"{"version":1,"selections":[{"kind":"region","output":"DP-1","x":-10,"y":1100,"width":100,"height":100}]}"#;
    assert!(answer(&request, over).is_ok());
}

#[test]
fn regions_off_the_monitor_or_not_offered_are_rejected() {
    let request = sample();
    let region = |output: &str, x: i64, y: i64, width: i64, height: i64| {
        json!({"version": 1, "selections": [{
            "kind": "region", "output": output,
            "x": x, "y": y, "width": width, "height": height,
        }]})
        .to_string()
    };
    for (line, why) in [
        (
            region("DP-1", 2048, 0, 10, 10),
            "right of the logical width",
        ),
        (region("DP-1", 0, 1152, 10, 10), "below the logical height"),
        (region("DP-1", -20, 0, 20, 10), "ends left of the monitor"),
        (region("DP-1", 0, 0, 0, 10), "empty"),
        (region("DP-1", 0, 0, 32_769, 10), "too wide"),
        (region("eDP-9", 0, 0, 10, 10), "unknown monitor"),
    ] {
        assert!(
            matches!(answer(&request, &line), Err(ResponseError::NotOffered(_))),
            "{why}"
        );
    }
    for line in [
        region("DP-1", 0, 0, -1, 10),
        region("DP-1", i64::from(i32::MAX) + 1, 0, 10, 10),
    ] {
        assert!(matches!(
            answer(&request, &line),
            Err(ResponseError::NotJson(_))
        ));
    }

    // No region unless the request offers them, and only with monitors.
    let inside = region("DP-1", 0, 0, 10, 10);
    let mut no_regions = sample();
    no_regions.regions = false;
    assert!(answer(&no_regions, &inside).is_err());
    let mut windows_only = sample();
    windows_only.source_types = vec![SourceKind::Window];
    assert!(answer(&windows_only, &inside).is_err());
}

#[test]
fn a_request_without_regions_still_parses() {
    let mut value: Value = serde_json::from_str(SAMPLE_REQUEST).unwrap();
    value.as_object_mut().unwrap().remove("regions");
    let request: Request = serde_json::from_value(value).unwrap();
    assert!(!request.regions);
}

#[test]
fn the_response_schema_bounds_region_edges() {
    let schema: Value = serde_json::from_str(RESPONSE_SCHEMA).unwrap();
    let region = schema["properties"]["selections"]["items"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["properties"]["kind"]["const"] == "region")
        .expect("the schema lists region selections");
    for edge in ["width", "height"] {
        assert_eq!(
            region["properties"][edge]["maximum"],
            u64::from(MAX_REGION_EDGE)
        );
    }
}
