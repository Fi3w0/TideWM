use super::*;

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

#[test]
fn schema_prints_both_documents_and_rejects_others() {
    for which in ["request", "response"] {
        let text = schema(&args(&[which])).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(text).unwrap();
        assert!(parsed["title"].as_str().unwrap().contains(which));
    }
    assert!(schema(&args(&[])).is_err());
    assert!(schema(&args(&["nope"])).is_err());
    assert!(schema(&args(&["request", "response"])).is_err());
}

#[test]
fn test_arguments_split_options_from_the_program() {
    let parsed =
        parse_test_args(&args(&["--timeout", "5", "--", "sh", "-c", "--request"])).unwrap();
    assert_eq!(parsed.timeout, Duration::from_secs(5));
    assert_eq!(parsed.argv, ["sh", "-c", "--request"]);
    let parsed =
        parse_test_args(&args(&["--request", "r.json", "./chooser", "--timeout"])).unwrap();
    assert_eq!(parsed.request_file.as_deref(), Some("r.json"));
    assert_eq!(parsed.argv, ["./chooser", "--timeout"]);
    for bad in [
        &[][..],
        &["--timeout"],
        &["--timeout", "0", "x"],
        &["--timeout", "x", "y"],
        &["--request"],
    ] {
        assert!(parse_test_args(&args(bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn a_scripted_chooser_is_judged_like_the_compositor_does() {
    let ok = run_test(&args(&[
        "sh",
        "-c",
        r#"cat >/dev/null; echo '{"version":1,"selections":[{"kind":"window","id":12}]}'"#,
    ]));
    assert_eq!(ok.unwrap(), "ok: TideWM would share window 12");
    let cancel = run_test(&args(&[
        "sh",
        "-c",
        r#"echo '{"version":1,"cancelled":true}'"#,
    ]));
    assert!(cancel.unwrap().contains("cancelled"));
    for script in [
        "exit 2",
        "echo nonsense",
        r#"echo '{"version":1,"selections":[{"kind":"window","id":999}]}'"#,
    ] {
        let err = run_test(&args(&["sh", "-c", script])).unwrap_err();
        assert!(err.contains("built-in picker"), "{script}: {err}");
    }
}

#[test]
fn the_timeout_option_applies() {
    let started = std::time::Instant::now();
    let err = run_test(&args(&["--timeout", "1", "sleep", "30"])).unwrap_err();
    assert!(err.contains("timed out"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(10));
}
