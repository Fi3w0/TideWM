//! The `config` check: whether the running config loaded cleanly.
use serde_json::Value;

use super::{Check, Diagnostics, Verdict};

/// One line for the last failed reload (`config_error`), `None` when the
/// active config loaded cleanly.
pub(super) fn error_line(data: &Value) -> Option<String> {
    let error = data.get("config_error").filter(|error| error.is_object())?;
    let message = error.get("message").and_then(Value::as_str).unwrap_or("?");
    Some(
        match (
            error.get("file").and_then(Value::as_str),
            error.get("line").and_then(Value::as_u64),
        ) {
            (Some(file), Some(line)) => format!("{file} line {line}: {message}"),
            _ => message.to_string(),
        },
    )
}

pub(super) fn check(diagnostics: Option<&Diagnostics>) -> Check {
    let Some(diag) = diagnostics else {
        return Check::new(
            "config",
            Verdict::Skip,
            "compositor not running; config state unknown",
        );
    };
    let data = &diag.json["data"];
    if let Some(error) = error_line(data) {
        return Check::new(
            "config",
            Verdict::Fail,
            format!("the last reload failed and the previous config is active: {error}"),
        );
    }
    let path = data
        .get("config_path")
        .and_then(Value::as_str)
        .unwrap_or("?");
    let warnings: Vec<&str> = data
        .get("config_warnings")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if warnings.is_empty() {
        Check::new("config", Verdict::Pass, format!("{path} parses cleanly"))
    } else {
        Check::new(
            "config",
            Verdict::Warn,
            format!(
                "{} warning(s) in {path}: {}",
                warnings.len(),
                warnings.join("; ")
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn diagnostics(data: Value) -> Diagnostics {
        Diagnostics {
            json: json!({ "ok": true, "data": data }),
            socket: "/nonexistent".into(),
        }
    }

    #[test]
    fn a_failed_reload_fails_the_check() {
        let diag = diagnostics(json!({
            "config_path": "/c.wave",
            "config_warnings": [],
            "config_error": { "message": "bad", "file": "/c.wave", "line": 7 },
        }));
        let result = check(Some(&diag));
        assert_eq!(result.verdict, Verdict::Fail);
        assert!(
            result.detail.ends_with("/c.wave line 7: bad"),
            "{}",
            result.detail
        );
    }

    #[test]
    fn a_null_error_is_clean() {
        let diag = diagnostics(json!({
            "config_path": "/c.wave",
            "config_warnings": [],
            "config_error": null,
        }));
        assert_eq!(check(Some(&diag)).verdict, Verdict::Pass);
    }
}
