//! Who a DRM connector's monitor is (make, model, serial) and the timing it
//! prefers, read from the connector's `EDID` property.
//!
//! A connector without an EDID, or with one that does not parse, keeps the
//! old placeholders: make `Unknown`, model the connector name. A missing
//! serial stays `None` so wlr-output-management leaves the event out;
//! only `PhysicalProperties`, which needs a string, gets `Unknown`.

use smithay::reexports::drm::control::{connector, Device as ControlDevice};

use super::edid::{DetailedTiming, Edid};
use super::native_mode::NativeTiming;

/// Placeholder for a make or serial the EDID does not give.
const UNKNOWN: &str = "Unknown";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConnectorIdentity {
    pub make: String,
    pub model: String,
    pub serial_number: Option<String>,
    /// The EDID's first detailed timing, the display's preferred mode.
    pub preferred_timing: Option<NativeTiming>,
}

impl ConnectorIdentity {
    /// Reads and parses `connector`'s EDID. Failures are logged and fall
    /// back to the placeholders.
    pub(crate) fn read(
        device: &impl ControlDevice,
        connector: &connector::Info,
        connector_name: &str,
    ) -> Self {
        let edid = read_edid_blob(device, connector.handle()).and_then(|blob| {
            Edid::parse(&blob)
                .inspect_err(|error| {
                    tracing::warn!(connector_name, %error, "Ignoring unreadable EDID");
                })
                .ok()
        });
        if edid.is_none() {
            tracing::debug!(connector_name, "No usable EDID; output identity unknown");
        }
        Self::from_edid(edid.as_ref(), connector_name)
    }

    pub(crate) fn from_edid(edid: Option<&Edid>, connector_name: &str) -> Self {
        Self {
            make: edid
                .and_then(Edid::make)
                .unwrap_or_else(|| UNKNOWN.to_owned()),
            model: edid
                .map(Edid::model)
                .unwrap_or_else(|| connector_name.to_owned()),
            serial_number: edid.and_then(Edid::serial),
            preferred_timing: edid
                .and_then(|edid| edid.preferred_timing)
                .map(native_timing),
        }
    }
}

impl ConnectorIdentity {
    /// The serial for `PhysicalProperties`, `Unknown` when there is none.
    pub(crate) fn physical_serial(&self) -> String {
        self.serial_number
            .clone()
            .unwrap_or_else(|| UNKNOWN.to_owned())
    }
}

fn native_timing(timing: DetailedTiming) -> NativeTiming {
    let (width, height) = timing.size();
    NativeTiming {
        width,
        height,
        refresh_mhz: timing.refresh_mhz(),
        interlaced: timing.interlaced,
    }
}

/// The raw `EDID` blob property of `handle`, if the driver exposes one.
fn read_edid_blob(device: &impl ControlDevice, handle: connector::Handle) -> Option<Vec<u8>> {
    let properties = device.get_properties(handle).ok()?;
    properties.into_iter().find_map(|(property, value)| {
        let info = device.get_property(property).ok()?;
        if info.name().to_bytes() != b"EDID" {
            return None;
        }
        let blob = info.value_type().convert_value(value).as_blob()?;
        // Blob id 0 means the connector has no EDID right now.
        if blob == 0 {
            return None;
        }
        device.get_property_blob(blob).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_edid_keeps_placeholders() {
        let identity = ConnectorIdentity::from_edid(None, "DP-9");
        assert_eq!(identity.make, "Unknown");
        assert_eq!(identity.model, "DP-9");
        assert_eq!(identity.serial_number, None);
        assert_eq!(identity.physical_serial(), "Unknown");
        assert_eq!(identity.preferred_timing, None);
    }

    #[test]
    fn edid_fields_fill_the_identity() {
        let edid = Edid {
            pnp_id: Some("ZZQ".into()),
            product_code: 0x1234,
            serial_number: 0,
            product_name: Some("PANEL".into()),
            serial_text: None,
            preferred_timing: Some(DetailedTiming {
                pixel_clock_khz: 148_500,
                h_active: 1920,
                v_active: 1080,
                h_total: 2200,
                v_total: 1125,
                interlaced: false,
            }),
        };
        let identity = ConnectorIdentity::from_edid(Some(&edid), "HDMI-A-9");
        assert_eq!(identity.make, "ZZQ");
        assert_eq!(identity.model, "PANEL");
        assert_eq!(identity.serial_number, None);
        assert_eq!(
            identity.preferred_timing,
            Some(NativeTiming {
                width: 1920,
                height: 1080,
                refresh_mhz: 60_000,
                interlaced: false,
            })
        );
    }
}
