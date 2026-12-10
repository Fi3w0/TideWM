//! Matches a decoded restore token against the live source choices.
//!
//! Pure functions over [`SourceChoice`] identities, so they run without a
//! compositor. A token only ever resolves within its own source type and only
//! to a single unambiguous match; anything else returns `None` and the caller
//! opens the picker.

use super::chooser::{MONITOR, VIRTUAL, WINDOW};
use super::restore::{MonitorIdentity, RestoreTarget};
use super::SourceChoice;

/// Resolves `target` to a unique matching entry in `choices`.
/// Never widens across source types and returns `None` on zero or ambiguous
/// matches.
pub(crate) fn resolve_choice<'a>(
    choices: &'a [SourceChoice],
    target: &RestoreTarget,
) -> Option<&'a SourceChoice> {
    match target {
        RestoreTarget::Monitor(stored) => resolve_monitor(choices, stored),
        RestoreTarget::Window { app_id } => resolve_window(choices, app_id),
        RestoreTarget::Virtual => resolve_virtual(choices),
        // A region is its monitor narrowed; see `take_restored_choices`.
        RestoreTarget::Region { .. } => None,
    }
}

fn resolve_monitor<'a>(
    choices: &'a [SourceChoice],
    stored: &MonitorIdentity,
) -> Option<&'a SourceChoice> {
    let live: Vec<(&SourceChoice, &MonitorIdentity)> = choices
        .iter()
        .filter(|choice| choice.source_type == MONITOR)
        .filter_map(|choice| match &choice.identity {
            Some(RestoreTarget::Monitor(identity)) => Some((choice, identity)),
            _ => None,
        })
        .collect();

    if stored.serial.is_some() {
        let edid_matches: Vec<&SourceChoice> = live
            .iter()
            .filter(|(_, candidate)| {
                candidate.make == stored.make
                    && candidate.model == stored.model
                    && candidate.serial == stored.serial
            })
            .map(|(choice, _)| *choice)
            .collect();
        if edid_matches.len() == 1 {
            return Some(edid_matches[0]);
        }
        if edid_matches.len() > 1 {
            return None;
        }
        let name_matches: Vec<(&SourceChoice, &MonitorIdentity)> = live
            .into_iter()
            .filter(|(_, candidate)| candidate.name == stored.name)
            .collect();
        if name_matches.len() != 1 {
            return None;
        }
        let (choice, candidate) = name_matches[0];
        if candidate.serial.is_some()
            || field_contradicts(&stored.make, &candidate.make)
            || field_contradicts(&stored.model, &candidate.model)
        {
            return None;
        }
        return Some(choice);
    }

    let name_matches: Vec<(&SourceChoice, &MonitorIdentity)> = live
        .into_iter()
        .filter(|(_, candidate)| candidate.name == stored.name)
        .collect();
    if name_matches.len() != 1 {
        return None;
    }
    let (choice, candidate) = name_matches[0];
    if field_contradicts(&stored.make, &candidate.make)
        || field_contradicts(&stored.model, &candidate.model)
    {
        return None;
    }
    Some(choice)
}

fn field_contradicts(stored: &Option<String>, live: &Option<String>) -> bool {
    matches!((stored, live), (Some(a), Some(b)) if a != b)
}

fn resolve_window<'a>(
    choices: &'a [SourceChoice],
    stored_app_id: &str,
) -> Option<&'a SourceChoice> {
    if stored_app_id.is_empty() {
        return None;
    }
    let matches: Vec<&SourceChoice> = choices
        .iter()
        .filter(|choice| choice.source_type == WINDOW)
        .filter(|choice| {
            matches!(
                &choice.identity,
                Some(RestoreTarget::Window { app_id }) if app_id == stored_app_id
            )
        })
        .collect();
    (matches.len() == 1).then(|| matches[0])
}

fn resolve_virtual(choices: &[SourceChoice]) -> Option<&SourceChoice> {
    let matches: Vec<&SourceChoice> = choices
        .iter()
        .filter(|choice| {
            choice.source_type == VIRTUAL && matches!(choice.identity, Some(RestoreTarget::Virtual))
        })
        .collect();
    (matches.len() == 1).then(|| matches[0])
}
