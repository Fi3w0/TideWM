//! How a screencast stream shows the pointer.
//!
//! The portal and Mutter name the same three modes with different numbers;
//! this enum is the one value the rest of the screencast code carries.

use std::collections::HashMap;

use zbus::zvariant::OwnedValue;

/// `AvailableCursorModes` bits the portal backend advertises: `Hidden` (1),
/// `Embedded` (2) and `Metadata` (4).
pub(crate) const PORTAL_MODES: u32 = 1 | 2 | 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CursorMode {
    /// The pointer is not part of the stream.
    Hidden,
    /// The pointer is drawn into every frame (monitor casts only).
    Embedded,
    /// The pointer is sent beside the frames as `SPA_META_Cursor` and the
    /// consumer draws it.
    Metadata,
}

impl CursorMode {
    /// The mode for a portal `cursor_mode` value. The portal spec allows
    /// exactly one advertised bit; anything else is `None`.
    pub(crate) fn from_portal_bits(bits: u32) -> Option<Self> {
        match bits {
            1 => Some(Self::Hidden),
            2 => Some(Self::Embedded),
            4 => Some(Self::Metadata),
            _ => None,
        }
    }

    /// The mode a portal `SelectSources` asked for in its `cursor_mode`
    /// option. An absent option means `Hidden`; `None` is a value that is not
    /// one advertised mode.
    pub(crate) fn from_portal_options(options: &HashMap<String, OwnedValue>) -> Option<Self> {
        match options.get("cursor_mode") {
            None => Some(Self::Hidden),
            Some(value) => u32::try_from(value).ok().and_then(Self::from_portal_bits),
        }
    }

    /// The mode for Mutter's `cursor-mode` property: 0 hidden, 1 embedded,
    /// 2 metadata.
    pub(crate) fn from_mutter(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Hidden),
            1 => Some(Self::Embedded),
            2 => Some(Self::Metadata),
            _ => None,
        }
    }

    /// The value Mutter's `Stream.Parameters` reports for this mode.
    pub(crate) fn mutter_value(self) -> u32 {
        match self {
            Self::Hidden => 0,
            Self::Embedded => 1,
            Self::Metadata => 2,
        }
    }

    /// The name `tidectl screencasts` and the IPC report.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Embedded => "embedded",
            Self::Metadata => "metadata",
        }
    }

    /// Whether captures composite the pointer into the frame.
    pub(crate) fn draws_cursor(self) -> bool {
        self == Self::Embedded
    }
}

#[cfg(test)]
#[path = "cursor_mode_tests.rs"]
mod tests;
