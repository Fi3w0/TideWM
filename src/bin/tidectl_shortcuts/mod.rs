//! `tidectl global-shortcuts`: portal shortcut sessions and their triggers.

use serde_json::Value;

pub fn print_global_shortcuts(data: &Value) {
    let Some(sessions) = data.as_array() else {
        return;
    };
    if sessions.is_empty() {
        println!("(no global shortcut sessions)");
        return;
    }
    for session in sessions {
        for line in session_lines(session) {
            println!("{line}");
        }
    }
}

/// One header line per session, then one line per shortcut:
/// `  <app_id>:<id>  <trigger or reason>  <description>`.
pub fn session_lines(session: &Value) -> Vec<String> {
    let app_id = session["app_id"].as_str().unwrap_or("");
    let shown_app = if app_id.is_empty() {
        "(unknown app)"
    } else {
        app_id
    };
    let mut lines = vec![format!(
        "{shown_app}  {}",
        session["session"].as_str().unwrap_or("?")
    )];
    for shortcut in session["shortcuts"].as_array().into_iter().flatten() {
        let id = shortcut["id"].as_str().unwrap_or("?");
        let trigger = match (shortcut["trigger"].as_str(), shortcut["source"].as_str()) {
            (Some(trigger), Some("wave")) => format!("{trigger} (wave)"),
            (Some(trigger), _) => trigger.to_string(),
            (None, _) => format!(
                "unbound: {}",
                shortcut["unbound_reason"].as_str().unwrap_or("?")
            ),
        };
        let description = shortcut["description"].as_str().unwrap_or("");
        lines.push(format!("  {app_id}:{id}  {trigger}  {description}"));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::session_lines;
    use serde_json::json;

    #[test]
    fn lists_bound_wave_and_unbound_shortcuts() {
        let session = json!({
            "session": "/org/freedesktop/portal/desktop/session/1_9/t",
            "app_id": "com.example.Voice",
            "shortcuts": [
                {"id": "ptt", "description": "Push to talk", "trigger": "Super+F9",
                 "source": "preferred", "unbound_reason": null},
                {"id": "mute", "description": "Mute", "trigger": "SUPER+M",
                 "source": "wave", "unbound_reason": null},
                {"id": "deafen", "description": "Deafen", "trigger": null,
                 "source": null, "unbound_reason": "no preferred trigger"},
            ],
        });
        assert_eq!(
            session_lines(&session),
            [
                "com.example.Voice  /org/freedesktop/portal/desktop/session/1_9/t",
                "  com.example.Voice:ptt  Super+F9  Push to talk",
                "  com.example.Voice:mute  SUPER+M (wave)  Mute",
                "  com.example.Voice:deafen  unbound: no preferred trigger  Deafen",
            ]
        );
    }
}
