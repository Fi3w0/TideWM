//! `tidectl screencasts` formatting, `tidectl screencast stop <id>` and
//! `tidectl screencast answer <id> <response-json>` parsing.

use serde_json::{json, Value};

pub fn build_screencast_request(rest: &[String]) -> Result<Value, String> {
    match rest {
        [sub, id] if sub == "stop" => {
            let parsed = id
                .parse::<u64>()
                .ok()
                .filter(|value| *value > 0)
                .ok_or("screencast stop requires a positive screencast ID")?;
            Ok(json!({
                "request": "action",
                "action": format!("screencast-stop:{parsed}"),
            }))
        }
        [sub, id, response @ ..] if sub == "answer" && !response.is_empty() => {
            build_answer(id, &response.join(" "))
        }
        _ => Err(
            "usage: tidectl screencast stop <ID> | tidectl screencast answer <ID> <RESPONSE-JSON>"
                .into(),
        ),
    }
}

/// `screencast-answer <id> <json>`: the id from a `screencast-choose` event
/// and the chooser response object. The compositor does the real checking;
/// this only catches a mangled argument before it is sent.
pub fn build_answer(id: &str, response: &str) -> Result<Value, String> {
    let id = id
        .parse::<u64>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or("screencast answer requires a positive request ID")?;
    let response = response.trim();
    if !serde_json::from_str::<Value>(response).is_ok_and(|value| value.is_object()) {
        return Err("screencast answer needs the response as one JSON object".into());
    }
    Ok(json!({
        "request": "action",
        "action": format!("screencast-answer {id} {response}"),
    }))
}

pub fn print_screencasts(data: &Value) {
    let Some(casts) = data.as_array() else {
        return;
    };
    if casts.is_empty() {
        println!("(no active screencasts)");
        return;
    }
    for cast in casts {
        println!("{}", screencast_line(cast));
    }
}

pub fn screencast_line(cast: &Value) -> String {
    let id = cast.get("id").and_then(Value::as_u64).unwrap_or(0);
    let kind = cast.get("kind").and_then(Value::as_str).unwrap_or("?");
    let target = match kind {
        "output" => cast["target"]["output"].as_str().unwrap_or("?").to_string(),
        "window" => {
            let window_id = cast["target"]["window_id"]
                .as_u64()
                .map(|n| n.to_string())
                .unwrap_or_else(|| "?".to_string());
            match cast["target"]["app_id"]
                .as_str()
                .filter(|app| !app.is_empty())
            {
                Some(app) => format!("{window_id} ({app})"),
                None => window_id,
            }
        }
        _ => "?".to_string(),
    };
    let size = cast.get("size").and_then(Value::as_array);
    let (w, h) = size
        .and_then(|s| Some((s.first()?.as_u64()?, s.get(1)?.as_u64()?)))
        .unwrap_or((0, 0));
    let rate = match cast.get("fps").and_then(Value::as_u64) {
        Some(fps) => format!("{w}x{h}@{fps}fps"),
        None => format!("{w}x{h}"),
    };
    let cursor = cast
        .get("cursor_mode")
        .and_then(Value::as_str)
        .unwrap_or("?");
    let client = match (
        cast["client"]["app"].as_str().filter(|s| !s.is_empty()),
        cast["client"]["pid"].as_u64(),
    ) {
        (Some(app), Some(pid)) => format!("{app} (pid {pid})"),
        (Some(app), None) => app.to_string(),
        (None, Some(pid)) => format!("pid {pid}"),
        (None, None) => "unknown".to_string(),
    };
    let started = cast
        .get("started_at")
        .and_then(Value::as_u64)
        .map(|s| s.to_string())
        .unwrap_or_else(|| "?".to_string());
    format!("#{id}  {kind}  {target}  {rate}  cursor={cursor}  client={client}  started={started}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screencast_stop_validates_positive_id_and_rejects_bad_usage() {
        let args = |words: &[&str]| words.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            build_screencast_request(&args(&["stop", "3"])).unwrap(),
            json!({ "request": "action", "action": "screencast-stop:3" })
        );
        for bad in [
            &[][..],
            &["stop"],
            &["stop", "0"],
            &["stop", "-1"],
            &["stop", "abc"],
            &["stop", "1", "2"],
            &["list"],
        ] {
            assert!(build_screencast_request(&args(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn screencast_line_formats_output_and_window_entries() {
        let output = json!({
            "id": 1,
            "kind": "output",
            "target": { "output": "HDMI-A-1" },
            "client": { "pid": 4321, "app": "obs" },
            "started_at": 1700000000u64,
            "size": [1920, 1080],
            "fps": 30,
            "cursor_mode": "embedded",
            "node_id": 55,
        });
        assert_eq!(
            screencast_line(&output),
            "#1  output  HDMI-A-1  1920x1080@30fps  cursor=embedded  client=obs (pid 4321)  started=1700000000"
        );
        let window = json!({
            "id": 2,
            "kind": "window",
            "target": { "window_id": 42, "app_id": "firefox" },
            "client": { "pid": null, "app": "com.discordapp.Discord" },
            "started_at": 1700000010u64,
            "size": [1280, 720],
            "fps": null,
            "cursor_mode": "metadata",
            "node_id": null,
        });
        assert_eq!(
            screencast_line(&window),
            "#2  window  42 (firefox)  1280x720  cursor=metadata  client=com.discordapp.Discord  started=1700000010"
        );
    }
}
