//! `tidectl overview`: show the overview's state, or open, close or toggle it.

use serde_json::{json, Value};

/// `overview` with no word asks for the state. `open`, `close` and `toggle`
/// run the same actions a keybind does; `open` and `toggle` take `rows` or
/// `spread` to choose the mode.
pub fn build_overview_request(rest: &[String]) -> Result<Value, String> {
    let usage = || "usage: tidectl overview [open|toggle [rows|spread]|close] [--json]".to_string();
    let action = match rest {
        [] => return Ok(json!({ "request": "overview" })),
        [word] if word == "open" => "overview-open".to_string(),
        [word] if word == "close" => "overview-close".to_string(),
        [word] if word == "toggle" => "toggle-overview".to_string(),
        [word, mode]
            if (word == "open" || word == "toggle") && (mode == "rows" || mode == "spread") =>
        {
            let verb = if word == "open" {
                "overview-open"
            } else {
                "toggle-overview"
            };
            format!("{verb}:{mode}")
        }
        _ => return Err(usage()),
    };
    Ok(json!({ "request": "action", "action": action }))
}

pub fn print_overview(data: &Value) {
    // `overview open|close|toggle` answers like any action.
    if data.get("open").is_none() {
        println!("ok");
        return;
    }
    let live = data["live"].as_bool().unwrap_or(false);
    if !data["open"].as_bool().unwrap_or(false) {
        let note = if live {
            ""
        } else {
            " (overview { live = false }: the schematic overview is in use)"
        };
        let schematic = if data["schematic_open"].as_bool().unwrap_or(false) {
            "schematic overview open"
        } else {
            "closed"
        };
        println!("{schematic}{note}");
        return;
    }
    if data["mode"].as_str() == Some("ocean") {
        let matches = data["matches"].as_array().map_or(0, Vec::len);
        println!(
            "ocean open on {}, query \"{}\", {matches} matching",
            data["output"].as_str().unwrap_or("?"),
            data["query"].as_str().unwrap_or("")
        );
    } else {
        println!(
            "{} {} on {} (workspace {})",
            data["mode"].as_str().unwrap_or("rows"),
            data["phase"].as_str().unwrap_or("open"),
            data["output"].as_str().unwrap_or("?"),
            data["workspace"]
        );
    }
    match data["selected"].as_u64() {
        Some(id) => println!("selected window {id}"),
        None => println!("no window selected"),
    }
    for row in data["rows"].as_array().into_iter().flatten() {
        let windows: Vec<String> = row["windows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|id| id.as_u64().map_or_else(|| "?".into(), |id| id.to_string()))
            .collect();
        println!(
            "  workspace {}: {}",
            row["workspace"],
            if windows.is_empty() {
                "(empty)".to_string()
            } else {
                windows.join(" ")
            }
        );
    }
}
