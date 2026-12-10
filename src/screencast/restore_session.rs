//! What one portal session restores and hands back: `persist_mode` and
//! `restore_data` from `SelectSources`, the restored sources at `Start`,
//! and the token returned with them.
//!
//! A session of one source keeps the format 1 token (`restore`), so tokens
//! issued before multiple streams existed still restore. A session of
//! several sources gets a format 2 token: the same per-source dicts in an
//! array, `("tidewm", 2, <aa{sv}>)`. It restores only when every source in
//! it does.

use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, StructureBuilder, Value};

use super::chooser::protocol::MAX_SELECTIONS;
use super::restore::{
    decode_dict, decode_restore_data_at, token_payload, RestoreTarget, FORMAT_VERSION, VENDOR,
};
use super::restore_resolve::resolve_choice;
use super::{restore_epoch, CastRegion, SourceChoice};

pub(crate) const PERSIST_NONE: u32 = 0;
pub(crate) const PERSIST_APPLICATION: u32 = 1;
pub(crate) const PERSIST_REVOKE: u32 = 2;

/// The token format that lists several sources.
pub(crate) const LIST_FORMAT_VERSION: u32 = 2;

/// Restore state parsed from `SelectSources` options for one portal session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SessionRestore {
    pub(crate) persist_mode: u32,
    /// The sources the token names, empty without a usable token.
    pub(crate) targets: Vec<RestoreTarget>,
}

impl SessionRestore {
    /// Extracts `persist_mode` and `restore_data` from `SelectSources` options.
    /// Any `persist_mode` outside `1..=2` is treated as `0`, which also
    /// ignores any supplied `restore_data`.
    pub(crate) fn from_options(options: &HashMap<String, OwnedValue>) -> Self {
        let raw_mode = options
            .get("persist_mode")
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(PERSIST_NONE);
        let persist_mode = normalize_persist_mode(raw_mode);
        if persist_mode == PERSIST_NONE {
            return Self::default();
        }
        let targets = options
            .get("restore_data")
            .map(decode_targets)
            .unwrap_or_default();
        Self {
            persist_mode,
            targets,
        }
    }
}

fn normalize_persist_mode(mode: u32) -> u32 {
    match mode {
        PERSIST_APPLICATION | PERSIST_REVOKE => mode,
        _ => PERSIST_NONE,
    }
}

/// Decodes a format 1 or format 2 token in the current restore epoch.
/// Anything invalid, including one bad entry in a list, yields no targets.
pub(crate) fn decode_targets(value: &OwnedValue) -> Vec<RestoreTarget> {
    decode_targets_at(value, restore_epoch::current())
}

pub(crate) fn decode_targets_at(value: &OwnedValue, epoch: u64) -> Vec<RestoreTarget> {
    let Some((version, payload)) = token_payload(value) else {
        return Vec::new();
    };
    let decoded = match (version, payload) {
        (FORMAT_VERSION, _) => decode_restore_data_at(value, epoch).map(|target| vec![target]),
        (LIST_FORMAT_VERSION, Value::Array(array)) if array.len() <= MAX_SELECTIONS => array
            .iter()
            .map(|entry| match entry {
                Value::Dict(dict) => decode_dict(dict, epoch),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .filter(|targets| targets.len() > 1),
        _ => None,
    };
    if decoded.is_none() {
        tracing::debug!(version, "Ignoring portal restore_data: unsupported payload");
    }
    decoded.unwrap_or_default()
}

/// Encodes `targets` in `epoch`: format 1 for one, format 2 for several.
pub(crate) fn encode_targets_at(targets: &[RestoreTarget], epoch: u64) -> Option<OwnedValue> {
    match targets {
        [] => None,
        [one] => one.encode_at(epoch),
        several if several.len() > MAX_SELECTIONS => None,
        several => {
            let dicts = several
                .iter()
                .map(|target| target.to_dict(epoch))
                .collect::<Option<Vec<_>>>()?;
            let structure = StructureBuilder::new()
                .add_field(VENDOR)
                .add_field(LIST_FORMAT_VERSION)
                .add_field(Value::from(dicts))
                .build()
                .ok()?;
            OwnedValue::try_from(Value::Structure(structure)).ok()
        }
    }
}

/// Builds the extra `Start` results keys (`persist_mode` and `restore_data`)
/// when restore is enabled, the caller requested persistence, the final
/// choices are remembered, and each carries an encodable identity.
pub(crate) fn start_results(
    choices: &[SourceChoice],
    persist_mode: u32,
    restore_enabled: bool,
) -> Vec<(&'static str, OwnedValue)> {
    let persist_mode = normalize_persist_mode(persist_mode);
    if !restore_enabled
        || persist_mode == PERSIST_NONE
        || choices.is_empty()
        || !choices.iter().all(|choice| choice.remember)
    {
        return Vec::new();
    }
    let Some(targets) = choices
        .iter()
        .map(|choice| choice.identity.clone())
        .collect::<Option<Vec<_>>>()
    else {
        return Vec::new();
    };
    let Some(encoded) = encode_targets_at(&targets, restore_epoch::current()) else {
        return Vec::new();
    };
    vec![
        ("persist_mode", OwnedValue::from(persist_mode)),
        ("restore_data", encoded),
    ]
}

/// Resolves every target against the offered `choices` when restore is
/// enabled, returning clones ready to answer the portal (with `remember`
/// kept true so the frontend retains the token). `None`, and so the
/// picker, when any target is gone, two resolve to the same source, or a
/// list arrives for a request that wants one source. `region_of` narrows a
/// resolved monitor to a stored region.
pub(crate) fn take_restored_choices(
    choices: &[SourceChoice],
    targets: &[RestoreTarget],
    restore_enabled: bool,
    multiple: bool,
    region_of: impl Fn(&SourceChoice, CastRegion) -> Option<SourceChoice>,
) -> Option<Vec<SourceChoice>> {
    if !restore_enabled || targets.is_empty() || (targets.len() > 1 && !multiple) {
        return None;
    }
    let mut restored: Vec<SourceChoice> = Vec::with_capacity(targets.len());
    for target in targets {
        let mut choice = match target {
            RestoreTarget::Region { monitor, region } => {
                let monitor = RestoreTarget::Monitor(monitor.clone());
                region_of(resolve_choice(choices, &monitor)?, *region)?
            }
            target => resolve_choice(choices, target)?.clone(),
        };
        if restored.iter().any(|other| other.source == choice.source) {
            return None;
        }
        choice.remember = true;
        restored.push(choice);
    }
    Some(restored)
}

#[cfg(test)]
#[path = "restore_session_tests.rs"]
mod tests;
