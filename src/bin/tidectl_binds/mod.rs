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
    // Pointer-button binds: `Super+BTN_MIDDLE:drag -> begin-move`.
    let trigger = bind["trigger"]
        .as_str()
        .map(|trigger| format!(":{trigger}"))
        .unwrap_or_default();
    let combo = format!("{combo}{trigger}");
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
