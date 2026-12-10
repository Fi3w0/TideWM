//! Stateless `org.freedesktop.impl.portal.ScreenCast` restore tokens
//! (`persist_mode` and `restore_data`, interface version 4).
//!
//! `xdg-desktop-portal` persists the opaque `restore_data` tuple in its own
//! permission store; TideWM keeps no state file on disk. Encoding, decoding
//! and source resolution live here as pure functions with no Smithay types so
//! they can be unit-tested without a compositor.

use std::collections::HashMap;
use std::ops::Deref;

use zbus::zvariant::{OwnedValue, StructureBuilder, Value};

use super::restore_epoch;
use super::SourceChoice;

pub(crate) use super::restore_resolve::resolve_choice;

pub(crate) const VENDOR: &str = "tidewm";
pub(crate) const FORMAT_VERSION: u32 = 1;
pub(crate) const MAX_STRING_BYTES: usize = 256;
pub(crate) const MAX_DICT_ENTRIES: usize = 16;

pub(crate) const PERSIST_NONE: u32 = 0;
pub(crate) const PERSIST_APPLICATION: u32 = 1;
pub(crate) const PERSIST_REVOKE: u32 = 2;

/// Placeholder string backends use when EDID data is unavailable.
const UNKNOWN: &str = "Unknown";

/// Identifying properties of a physical output for restore matching.
/// Unknown or placeholder fields are omitted (`None`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MonitorIdentity {
    pub(crate) name: String,
    pub(crate) make: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) serial: Option<String>,
}

impl MonitorIdentity {
    /// Builds a normalized monitor identity from raw output properties.
    /// Treats empty strings, `"Unknown"`, a model equal to the connector name,
    /// and strings longer than [`MAX_STRING_BYTES`] as unknown.
    pub(crate) fn from_raw(
        name: &str,
        make: &str,
        model: &str,
        serial: Option<&str>,
    ) -> Option<Self> {
        if name.is_empty() || name.len() > MAX_STRING_BYTES {
            return None;
        }
        Some(Self {
            name: name.to_string(),
            make: known_field(make, None),
            model: known_field(model, Some(name)),
            serial: serial.and_then(|s| known_field(s, None)),
        })
    }
}

fn known_field(value: &str, connector_name: Option<&str>) -> Option<String> {
    if value.is_empty()
        || value == UNKNOWN
        || connector_name == Some(value)
        || value.len() > MAX_STRING_BYTES
    {
        return None;
    }
    Some(value.to_string())
}

/// The logical source recorded inside a `restore_data` token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RestoreTarget {
    Monitor(MonitorIdentity),
    Window { app_id: String },
    Virtual,
}

impl RestoreTarget {
    /// Builds a window target when `app_id` is non-empty and within bounds.
    pub(crate) fn window(app_id: &str) -> Option<Self> {
        if app_id.is_empty() || app_id.len() > MAX_STRING_BYTES {
            return None;
        }
        Some(Self::Window {
            app_id: app_id.to_string(),
        })
    }

    /// Encodes this target as the portal `(suv)` tuple `("tidewm", 1, <a{sv}>)`
    /// in the current restore epoch.
    pub(crate) fn encode(&self) -> Option<OwnedValue> {
        self.encode_at(restore_epoch::current())
    }

    /// Like [`Self::encode`] for an explicit epoch. Epoch 0 (no forget yet)
    /// writes no `epoch` key, so those tokens match the original format.
    pub(crate) fn encode_at(&self, epoch: u64) -> Option<OwnedValue> {
        let mut dict: HashMap<String, OwnedValue> = HashMap::new();
        match self {
            Self::Monitor(monitor) => {
                if monitor.name.is_empty() || monitor.name.len() > MAX_STRING_BYTES {
                    return None;
                }
                insert_str(&mut dict, "kind", "monitor")?;
                insert_str(&mut dict, "name", &monitor.name)?;
                if let Some(make) = monitor.make.as_deref().and_then(|s| known_field(s, None)) {
                    insert_str(&mut dict, "make", &make)?;
                }
                if let Some(model) = monitor
                    .model
                    .as_deref()
                    .and_then(|s| known_field(s, Some(&monitor.name)))
                {
                    insert_str(&mut dict, "model", &model)?;
                }
                if let Some(serial) = monitor.serial.as_deref().and_then(|s| known_field(s, None)) {
                    insert_str(&mut dict, "serial", &serial)?;
                }
            }
            Self::Window { app_id } => {
                if app_id.is_empty() || app_id.len() > MAX_STRING_BYTES {
                    return None;
                }
                insert_str(&mut dict, "kind", "window")?;
                insert_str(&mut dict, "app_id", app_id)?;
            }
            Self::Virtual => {
                insert_str(&mut dict, "kind", "virtual")?;
            }
        }
        if epoch != 0 {
            insert_str(&mut dict, "epoch", &epoch.to_string())?;
        }
        // The struct builder wraps this dict in the tuple's `v` field itself.
        let dict_variant = Value::from(dict);
        let structure = StructureBuilder::new()
            .add_field(VENDOR)
            .add_field(FORMAT_VERSION)
            .add_field(dict_variant)
            .build()
            .ok()?;
        OwnedValue::try_from(Value::Structure(structure)).ok()
    }
}

fn insert_str(dict: &mut HashMap<String, OwnedValue>, key: &str, value: &str) -> Option<()> {
    let owned = OwnedValue::try_from(Value::from(value.to_string())).ok()?;
    dict.insert(key.to_string(), owned);
    Some(())
}

/// Decodes and validates a `restore_data` option from D-Bus.
/// Any foreign vendor, unsupported version, unexpected shape, oversize string,
/// or oversized dict is ignored (`None`).
pub(crate) fn decode_restore_data(value: &OwnedValue) -> Option<RestoreTarget> {
    decode_restore_data_at(value, restore_epoch::current())
}

/// Like [`decode_restore_data`] against an explicit epoch. A token without an
/// `epoch` key is from epoch 0; a token from any other epoch than `epoch`
/// predates a `screencast-forget` and is ignored.
pub(crate) fn decode_restore_data_at(value: &OwnedValue, epoch: u64) -> Option<RestoreTarget> {
    let Value::Structure(structure) = value.deref() else {
        tracing::debug!("Ignoring portal restore_data: expected (suv) structure");
        return None;
    };
    let [vendor, version, payload] = structure.fields() else {
        tracing::debug!("Ignoring portal restore_data: wrong field count");
        return None;
    };
    let Value::Str(vendor) = vendor else {
        tracing::debug!("Ignoring portal restore_data: vendor is not a string");
        return None;
    };
    if vendor.len() > MAX_STRING_BYTES || vendor.as_str() != VENDOR {
        tracing::debug!("Ignoring portal restore_data: foreign or oversized vendor");
        return None;
    }
    let Value::U32(version) = version else {
        tracing::debug!("Ignoring portal restore_data: version is not u32");
        return None;
    };
    if *version != FORMAT_VERSION {
        tracing::debug!(
            version = *version,
            "Ignoring portal restore_data: unsupported version"
        );
        return None;
    }
    let Value::Value(inner) = payload else {
        tracing::debug!("Ignoring portal restore_data: payload is not a variant");
        return None;
    };
    let Value::Dict(dict) = inner.as_ref() else {
        tracing::debug!("Ignoring portal restore_data: variant payload is not a dict");
        return None;
    };

    let mut entries: HashMap<&str, &str> = HashMap::new();
    let mut count = 0usize;
    for (raw_key, raw_value) in dict.iter() {
        count += 1;
        if count > MAX_DICT_ENTRIES {
            tracing::debug!("Ignoring portal restore_data: too many dict entries");
            return None;
        }
        let Value::Str(key) = raw_key else {
            tracing::debug!("Ignoring portal restore_data: non-string dict key");
            return None;
        };
        let key = key.as_str();
        if key.len() > MAX_STRING_BYTES {
            tracing::debug!("Ignoring portal restore_data: dict key exceeds size cap");
            return None;
        }
        let Some(text) = as_bounded_dict_str(raw_value) else {
            tracing::debug!(key, "Ignoring portal restore_data: invalid dict value");
            return None;
        };
        entries.insert(key, text);
    }

    let token_epoch = match entries.get("epoch") {
        None => 0,
        Some(text) => match text.parse::<u64>() {
            Ok(parsed) => parsed,
            Err(_) => {
                tracing::debug!("Ignoring portal restore_data: invalid epoch");
                return None;
            }
        },
    };
    if token_epoch != epoch {
        tracing::debug!(
            token_epoch,
            epoch,
            "Ignoring restore token from before a forget"
        );
        return None;
    }

    match entries.get("kind").copied() {
        Some("monitor") => {
            let name = *entries.get("name")?;
            MonitorIdentity::from_raw(
                name,
                entries.get("make").copied().unwrap_or(""),
                entries.get("model").copied().unwrap_or(""),
                entries.get("serial").copied(),
            )
            .map(RestoreTarget::Monitor)
        }
        Some("window") => {
            let app_id = *entries.get("app_id")?;
            RestoreTarget::window(app_id)
        }
        Some("virtual") => Some(RestoreTarget::Virtual),
        _ => {
            tracing::debug!("Ignoring portal restore_data: unknown or missing kind");
            None
        }
    }
}

/// Reads a string from an `a{sv}` dict value (unwrapping at most one variant
/// layer, never recursing), enforcing [`MAX_STRING_BYTES`].
fn as_bounded_dict_str<'a>(value: &'a Value<'a>) -> Option<&'a str> {
    let inner = match value {
        Value::Value(boxed) => boxed.as_ref(),
        other => other,
    };
    let Value::Str(text) = inner else {
        return None;
    };
    let text = text.as_str();
    (text.len() <= MAX_STRING_BYTES).then_some(text)
}

/// Restore state parsed from `SelectSources` options for one portal session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SessionRestore {
    pub(crate) persist_mode: u32,
    pub(crate) target: Option<RestoreTarget>,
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
        let target = options.get("restore_data").and_then(decode_restore_data);
        Self {
            persist_mode,
            target,
        }
    }
}

fn normalize_persist_mode(mode: u32) -> u32 {
    match mode {
        PERSIST_APPLICATION | PERSIST_REVOKE => mode,
        _ => PERSIST_NONE,
    }
}

/// Builds the extra `Start` results keys (`persist_mode` and `restore_data`)
/// when restore is enabled, the caller requested persistence, the final choice
/// is remembered, and it carries an encodable identity.
pub(crate) fn start_results(
    choice: &SourceChoice,
    persist_mode: u32,
    restore_enabled: bool,
) -> Vec<(&'static str, OwnedValue)> {
    let persist_mode = normalize_persist_mode(persist_mode);
    if !restore_enabled || persist_mode == PERSIST_NONE || !choice.remember {
        return Vec::new();
    }
    let Some(target) = &choice.identity else {
        return Vec::new();
    };
    let Some(encoded) = target.encode() else {
        return Vec::new();
    };
    vec![
        ("persist_mode", OwnedValue::from(persist_mode)),
        ("restore_data", encoded),
    ]
}

/// Resolves a decoded token against the offered `choices` when restore is
/// enabled, returning a clone ready to answer the portal (with `remember`
/// kept true so the frontend retains the token).
pub(crate) fn take_restored_choice(
    choices: &[SourceChoice],
    target: Option<&RestoreTarget>,
    restore_enabled: bool,
) -> Option<SourceChoice> {
    if !restore_enabled {
        return None;
    }
    let target = target?;
    let mut choice = resolve_choice(choices, target)?.clone();
    choice.remember = true;
    Some(choice)
}

#[cfg(test)]
#[path = "restore_tests.rs"]
mod tests;
