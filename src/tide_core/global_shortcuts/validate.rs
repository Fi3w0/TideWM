//! Bounds on everything a portal caller hands over: ids, descriptions,
//! triggers and how many of them. Checked before anything is stored, so a
//! client cannot grow compositor memory or put control characters into the
//! IPC listing.

use super::{
    ShortcutRequest, MAX_APP_ID_BYTES, MAX_DESCRIPTION_BYTES, MAX_SESSION_HANDLE_BYTES,
    MAX_SHORTCUTS_PER_SESSION, MAX_SHORTCUT_ID_BYTES, MAX_TRIGGER_BYTES,
};

fn printable(text: &str) -> bool {
    !text.chars().any(char::is_control)
}

/// Empty is allowed: the frontend passes an empty app id for host apps it
/// could not identify.
pub(crate) fn valid_app_id(app_id: &str) -> bool {
    app_id.len() <= MAX_APP_ID_BYTES && printable(app_id)
}

pub(crate) fn valid_shortcut_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_SHORTCUT_ID_BYTES && printable(id)
}

pub(crate) fn valid_session_handle(handle: &str) -> bool {
    !handle.is_empty() && handle.len() <= MAX_SESSION_HANDLE_BYTES && printable(handle)
}

/// One `(id, {description, preferred_trigger})` entry as it came over DBus.
pub(crate) struct RawShortcut<'a> {
    pub(crate) id: &'a str,
    pub(crate) description: Option<&'a str>,
    pub(crate) preferred_trigger: Option<&'a str>,
}

/// Turns a `BindShortcuts` list into stored requests. A list over the
/// per-session cap is refused whole; a single bad entry (empty or oversized
/// id, oversized description or trigger) is dropped and named in the log,
/// the way KDE's backend skips invalid shortcuts. Repeated ids keep the
/// first entry, since Chromium sends duplicates.
pub(crate) fn shortcut_requests(raw: &[RawShortcut<'_>]) -> Result<Vec<ShortcutRequest>, String> {
    if raw.len() > MAX_SHORTCUTS_PER_SESSION {
        return Err(format!(
            "{} shortcuts requested, at most {MAX_SHORTCUTS_PER_SESSION} per session",
            raw.len()
        ));
    }
    let mut requests: Vec<ShortcutRequest> = Vec::with_capacity(raw.len());
    for entry in raw {
        if !valid_shortcut_id(entry.id) {
            tracing::warn!(
                bytes = entry.id.len(),
                "Dropping a global shortcut with an empty, oversized or unprintable id"
            );
            continue;
        }
        let description = entry.description.unwrap_or_default();
        if description.len() > MAX_DESCRIPTION_BYTES {
            tracing::warn!(
                id = entry.id,
                "Dropping a global shortcut with an oversized description"
            );
            continue;
        }
        if entry
            .preferred_trigger
            .is_some_and(|trigger| trigger.len() > MAX_TRIGGER_BYTES)
        {
            tracing::warn!(
                id = entry.id,
                "Dropping a global shortcut with an oversized trigger"
            );
            continue;
        }
        if requests.iter().any(|request| request.id == entry.id) {
            continue;
        }
        requests.push(ShortcutRequest {
            id: entry.id.to_string(),
            // Control characters would break the one-line IPC listing.
            description: description
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect(),
            preferred_trigger: entry
                .preferred_trigger
                .map(str::trim)
                .filter(|trigger| !trigger.is_empty())
                .map(str::to_string),
        });
    }
    Ok(requests)
}
