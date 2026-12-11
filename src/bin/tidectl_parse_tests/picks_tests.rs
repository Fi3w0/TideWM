use super::{args, build_request};
use serde_json::json;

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
        json!({"request":"pick-region"})
    );
    assert_eq!(
        build_request(&args(&["pick-region", "--timeout", "60"])).unwrap(),
        json!({"request":"pick-region","timeout_ms":60000})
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
