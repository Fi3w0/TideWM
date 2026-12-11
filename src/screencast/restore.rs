//! Stateless `org.freedesktop.impl.portal.ScreenCast` restore tokens
//! (`persist_mode` and `restore_data`, interface version 4).
//!
//! `xdg-desktop-portal` persists the opaque `restore_data` tuple in its own
//! permission store; TideWM keeps no state file on disk. Encoding, decoding
//! and source resolution live here as pure functions with no Smithay types so
//! they can be unit-tested without a compositor. This file codes one source
//! (format 1); `restore_session` wraps several into a format 2 token and
//! applies the session's `persist_mode`.

use std::collections::HashMap;
use std::ops::Deref;

use zbus::zvariant::{OwnedValue, StructureBuilder, Value};

use zbus::zvariant::Dict;

#[cfg(test)]
use super::restore_epoch;
use super::CastRegion;

#[cfg(test)]
pub(crate) use super::restore_resolve::resolve_choice;
pub(crate) use super::restore_session::{start_results, take_restored_choices, SessionRestore};

pub(crate) const VENDOR: &str = "tidewm";
pub(crate) const FORMAT_VERSION: u32 = 1;
pub(crate) const MAX_STRING_BYTES: usize = 256;
pub(crate) const MAX_DICT_ENTRIES: usize = 16;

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
    Window {
        app_id: String,
    },
    Virtual,
    /// A rectangle of a monitor, in its logical pixels.
    Region {
        monitor: MonitorIdentity,
        region: CastRegion,
    },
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
    #[cfg(test)]
    pub(crate) fn encode(&self) -> Option<OwnedValue> {
        self.encode_at(restore_epoch::current())
    }

    /// Like [`Self::encode`] for an explicit epoch. Epoch 0 (no forget yet)
    /// writes no `epoch` key, so those tokens match the original format.
    pub(crate) fn encode_at(&self, epoch: u64) -> Option<OwnedValue> {
        // The struct builder wraps this dict in the tuple's `v` field itself.
        let dict_variant = Value::from(self.to_dict(epoch)?);
        let structure = StructureBuilder::new()
            .add_field(VENDOR)
            .add_field(FORMAT_VERSION)
            .add_field(dict_variant)
            .build()
            .ok()?;
        OwnedValue::try_from(Value::Structure(structure)).ok()
    }

    /// The `a{sv}` payload describing this target in `epoch`.
    pub(super) fn to_dict(&self, epoch: u64) -> Option<HashMap<String, OwnedValue>> {
        let mut dict: HashMap<String, OwnedValue> = HashMap::new();
        match self {
            Self::Monitor(monitor) | Self::Region { monitor, .. } => {
                if monitor.name.is_empty() || monitor.name.len() > MAX_STRING_BYTES {
                    return None;
                }
                let kind = match self {
                    Self::Region { .. } => "region",
                    _ => "monitor",
                };
                insert_str(&mut dict, "kind", kind)?;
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
                if let Self::Region { region, .. } = self {
                    for (key, value) in [
                        ("x", region.x),
                        ("y", region.y),
                        ("width", region.width),
                        ("height", region.height),
                    ] {
                        insert_str(&mut dict, key, &value.to_string())?;
                    }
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
        Some(dict)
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
#[cfg(test)]
pub(crate) fn decode_restore_data(value: &OwnedValue) -> Option<RestoreTarget> {
    decode_restore_data_at(value, restore_epoch::current())
}

/// Like [`decode_restore_data`] against an explicit epoch. A token without an
/// `epoch` key is from epoch 0; a token from any other epoch than `epoch`
/// predates a `screencast-forget` and is ignored.
pub(crate) fn decode_restore_data_at(value: &OwnedValue, epoch: u64) -> Option<RestoreTarget> {
    let (version, payload) = token_payload(value)?;
    if version != FORMAT_VERSION {
        tracing::debug!(version, "Ignoring portal restore_data: unsupported version");
        return None;
    }
    let Value::Dict(dict) = payload else {
        tracing::debug!("Ignoring portal restore_data: variant payload is not a dict");
        return None;
    };
    decode_dict(dict, epoch)
}

/// The format version and payload of a TideWM `(suv)` token. `None` for a
/// foreign vendor or another shape.
pub(super) fn token_payload<'a>(value: &'a OwnedValue) -> Option<(u32, &'a Value<'a>)> {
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
    let Value::Value(inner) = payload else {
        tracing::debug!("Ignoring portal restore_data: payload is not a variant");
        return None;
    };
    Some((*version, inner.as_ref()))
}

/// Decodes one target's `a{sv}` payload issued in `epoch`.
pub(super) fn decode_dict(dict: &Dict<'_, '_>, epoch: u64) -> Option<RestoreTarget> {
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

    let monitor = || {
        MonitorIdentity::from_raw(
            entries.get("name")?,
            entries.get("make").copied().unwrap_or(""),
            entries.get("model").copied().unwrap_or(""),
            entries.get("serial").copied(),
        )
    };
    let number = |key: &str| entries.get(key)?.parse::<i64>().ok();
    match entries.get("kind").copied() {
        Some("monitor") => monitor().map(RestoreTarget::Monitor),
        Some("region") => Some(RestoreTarget::Region {
            monitor: monitor()?,
            region: CastRegion::new(
                number("x")?,
                number("y")?,
                number("width")?,
                number("height")?,
            )?,
        }),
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

#[cfg(test)]
#[path = "restore_tests.rs"]
mod tests;
