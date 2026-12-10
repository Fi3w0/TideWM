//! `tidectl binds` text output.

use serde_json::Value;

pub(crate) fn format_bind_line(bind: &Value) -> String {
    let combo = bind["combo"].as_str().unwrap_or("?");
    let action = bind["action"].as_str().unwrap_or("?");
    let hold = match (bind["hold"].as_bool(), bind["hold_ms"].as_u64()) {
        (Some(true), Some(ms)) => format!(" (hold {ms}ms)"),
        (Some(true), None) => " (hold)".into(),
        _ => String::new(),
    };
    // Pointer-button binds: `Super+BTN_MIDDLE:drag -> begin-move`. A wheel
    // bind's trigger is part of its combo already (`Super+WheelUp`).
    let trigger = bind["trigger"]
        .as_str()
        .filter(|trigger| *trigger != "wheel")
        .map(|trigger| format!(":{trigger}"))
        .unwrap_or_default();
    // Key flags, spelled as in the config. A pointer bind's `release` is its
    // trigger, already shown.
    let mut flags = String::new();
    if bind["release"].as_bool() == Some(true) && trigger.is_empty() {
        flags.push_str(":release");
    }
    if bind["locked"].as_bool() == Some(true) {
        flags.push_str(":locked");
    }
    if bind["repeat"].as_bool() == Some(true) {
        flags.push_str(":repeat");
    }
    if let Some(ms) = bind["cooldown_ms"].as_u64() {
        flags.push_str(&format!(":cooldown={ms}"));
    }
    let combo = format!("{combo}{trigger}{flags}");
    match bind["mode"].as_str() {
        Some(mode) => format!("[{mode}] {combo}{hold} -> {action}"),
        None => format!("{combo}{hold} -> {action}"),
    }
}

pub(crate) fn print_binds(data: &Value) {
    for bind in data.as_array().into_iter().flatten() {
        println!("{}", format_bind_line(bind));
    }
}
