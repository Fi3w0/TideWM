//! The bytes TideWM publishes for one X11 scale: the `_XSETTINGS_SETTINGS`
//! property and the `Xft.dpi` line of the root `RESOURCE_MANAGER` database.
//!
//! The numbers follow xwayland-satellite 0.8.3 (`src/xstate/settings.rs`,
//! `Settings::set_scale`) so a value TideWM pins reads the same to toolkits
//! as one satellite would have computed for that scale. The property layout
//! is the freedesktop XSETTINGS format, written the way xsettingsd
//! (`setting.cc` `Setting::Write`, `settings_manager.cc`
//! `SettingsManager::WriteProperty`) and satellite (`Settings::as_data`) do.
//! The `RESOURCE_MANAGER` rewrite is satellite's
//! `update_xft_dpi_resource` (`src/xstate/xresources.rs`) as a pure
//! function, so other resources survive untouched.

/// The DPI X11 treats as scale 1.
const DEFAULT_DPI: f64 = 96.0;
/// XSETTINGS DPI values are stored multiplied by 1024.
const DPI_UNIT: f64 = 1024.0;

const XFT_DPI: &str = "Xft/DPI";
const GDK_WINDOW_SCALE: &str = "Gdk/WindowScalingFactor";
const GDK_UNSCALED_DPI: &str = "Gdk/UnscaledDPI";

/// `LSBFirst` from X.h, the byte order of every multi-byte field below.
const LSB_FIRST: u8 = 0;
/// XSETTINGS setting type for integers.
const TYPE_INTEGER: u8 = 0;

/// The three integers one scale turns into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DpiValues {
    /// `Xft/DPI`, in 1/1024 DPI.
    pub xft_dpi: i32,
    /// `Gdk/WindowScalingFactor`, the integer part of the scale (at least 1).
    pub window_scale: i32,
    /// `Gdk/UnscaledDPI`: `Xft/DPI` with the window scale divided out, so
    /// GTK does not scale text twice.
    pub unscaled_dpi: i32,
}

impl DpiValues {
    pub(crate) fn for_scale(scale: f64) -> Self {
        let xft_dpi = (scale * DEFAULT_DPI * DPI_UNIT).round() as i32;
        // Satellite clamps its scale to 1.0 first; TideWM accepts smaller
        // fixed scales, so only the integer factor is kept at least 1 (GTK
        // treats 0 as "unset", and it is a divisor below).
        let window_scale = (scale.trunc() as i32).max(1);
        Self {
            xft_dpi,
            window_scale,
            unscaled_dpi: xft_dpi / window_scale,
        }
    }

    /// The `Xft.dpi` resource value: whole DPI, rounded like satellite's
    /// `Settings::xft_dpi`.
    pub(crate) fn resource_dpi(self) -> i32 {
        (f64::from(self.xft_dpi) / DPI_UNIT).round() as i32
    }
}

/// One XSETTINGS manager's state: the property serial plus each setting's
/// value and the serial it last changed in.
#[derive(Debug, Clone)]
pub(crate) struct XSettings {
    serial: u32,
    /// Sorted by name, as xsettingsd's `std::map` writes them.
    entries: [(&'static str, i32, u32); 3],
}

impl XSettings {
    pub(crate) fn new(values: DpiValues) -> Self {
        let mut settings = Self {
            serial: 0,
            entries: [
                (GDK_UNSCALED_DPI, 0, 0),
                (GDK_WINDOW_SCALE, 0, 0),
                (XFT_DPI, 0, 0),
            ],
        };
        settings.set(values);
        settings
    }

    /// Applies new values. The property serial moves on every change and a
    /// setting keeps its old serial when its own value did not change
    /// (xsettingsd `Setting::UpdateSerial`). Returns whether anything changed.
    pub(crate) fn set(&mut self, values: DpiValues) -> bool {
        let new = [values.unscaled_dpi, values.window_scale, values.xft_dpi];
        if self.serial != 0 && self.entries.iter().zip(new).all(|(e, v)| e.1 == v) {
            return false;
        }
        self.serial = self.serial.wrapping_add(1);
        for (entry, value) in self.entries.iter_mut().zip(new) {
            if entry.1 != value || entry.2 == 0 {
                entry.1 = value;
                entry.2 = self.serial;
            }
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn serial(&self) -> u32 {
        self.serial
    }

    /// The `_XSETTINGS_SETTINGS` property body: byte order, 3 unused bytes,
    /// serial, setting count, then per setting type, 1 unused byte, name
    /// length, the name padded to 4 bytes, last-change serial and value.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut data = vec![LSB_FIRST, 0, 0, 0];
        data.extend_from_slice(&self.serial.to_le_bytes());
        data.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        for (name, value, serial) in &self.entries {
            data.extend_from_slice(&[TYPE_INTEGER, 0]);
            data.extend_from_slice(&(name.len() as u16).to_le_bytes());
            data.extend_from_slice(name.as_bytes());
            data.resize(data.len() + (4 - name.len() % 4) % 4, 0);
            data.extend_from_slice(&serial.to_le_bytes());
            data.extend_from_slice(&value.to_le_bytes());
        }
        data
    }
}

/// The value of the first `Xft.dpi` resource, trimmed, if there is one.
pub(crate) fn xft_dpi_value(resources: &[u8]) -> Option<&[u8]> {
    resources
        .split(|byte| *byte == b'\n')
        .find_map(|line| match split_resource(line) {
            Some((b"Xft.dpi", value)) => Some(value.trim_ascii()),
            _ => None,
        })
}

/// Rewrites `resources` so its `Xft.dpi` line holds `value`, keeping every
/// other line in place. `None` removes the line, which restores a database
/// that had no `Xft.dpi` before TideWM wrote one. A repeated `Xft.dpi` line
/// collapses into the first, like satellite's rewrite.
pub(crate) fn rewrite_xft_dpi(resources: &[u8], value: Option<&[u8]>) -> Vec<u8> {
    let line_for = |value: &[u8]| {
        let mut line = b"Xft.dpi:\t".to_vec();
        line.extend_from_slice(value);
        line
    };
    let mut updated = Vec::with_capacity(resources.len() + 16);
    let mut replaced = false;
    for line in resources.split_inclusive(|byte| *byte == b'\n') {
        if !matches!(split_resource(line), Some((b"Xft.dpi", _))) {
            updated.extend_from_slice(line);
            continue;
        }
        if replaced {
            continue;
        }
        replaced = true;
        if let Some(value) = value {
            updated.extend_from_slice(&line_for(value));
            if line.ends_with(b"\n") {
                updated.push(b'\n');
            }
        }
    }
    if let (false, Some(value)) = (replaced, value) {
        if !updated.is_empty() && !updated.ends_with(b"\n") {
            updated.push(b'\n');
        }
        updated.extend_from_slice(&line_for(value));
        updated.push(b'\n');
    }
    updated
}

fn split_resource(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let separator = line.iter().position(|byte| *byte == b':')?;
    Some((line[..separator].trim_ascii(), &line[separator + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_values_match_satellite() {
        let one = DpiValues::for_scale(1.0);
        assert_eq!(
            (one.xft_dpi, one.window_scale, one.unscaled_dpi),
            (98304, 1, 98304)
        );
        assert_eq!(one.resource_dpi(), 96);

        let fractional = DpiValues::for_scale(1.25);
        assert_eq!(fractional.xft_dpi, 122880);
        assert_eq!(fractional.window_scale, 1);
        assert_eq!(fractional.unscaled_dpi, 122880);
        assert_eq!(fractional.resource_dpi(), 120);

        let double = DpiValues::for_scale(2.5);
        assert_eq!(double.xft_dpi, 245760);
        assert_eq!(double.window_scale, 2);
        assert_eq!(double.unscaled_dpi, 122880);
        assert_eq!(double.resource_dpi(), 240);

        // Below 1, the integer factor never reaches 0.
        let small = DpiValues::for_scale(0.75);
        assert_eq!((small.window_scale, small.resource_dpi()), (1, 72));
    }

    fn read_u32(data: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn xsettings_property_has_the_spec_byte_layout() {
        let settings = XSettings::new(DpiValues::for_scale(1.25));
        let data = settings.encode();
        assert_eq!(&data[..4], &[LSB_FIRST, 0, 0, 0]);
        assert_eq!(read_u32(&data, 4), 1, "serial");
        assert_eq!(read_u32(&data, 8), 3, "setting count");

        let mut at = 12;
        let mut seen = Vec::new();
        while at < data.len() {
            assert_eq!(data[at], TYPE_INTEGER);
            assert_eq!(data[at + 1], 0);
            let len = usize::from(u16::from_le_bytes([data[at + 2], data[at + 3]]));
            let name = std::str::from_utf8(&data[at + 4..at + 4 + len]).unwrap();
            let padded = len.div_ceil(4) * 4;
            assert!(data[at + 4 + len..at + 4 + padded].iter().all(|b| *b == 0));
            let body = at + 4 + padded;
            let serial = read_u32(&data, body);
            let value = read_u32(&data, body + 4) as i32;
            seen.push((name.to_string(), serial, value));
            at = body + 8;
        }
        assert_eq!(at, data.len());
        assert_eq!(
            seen,
            vec![
                ("Gdk/UnscaledDPI".to_string(), 1, 122880),
                ("Gdk/WindowScalingFactor".to_string(), 1, 1),
                ("Xft/DPI".to_string(), 1, 122880),
            ]
        );
        // "Xft/DPI" is 7 bytes: one pad byte, and the whole entry is 20.
        assert_eq!(data.len(), 12 + (4 + 16 + 8) + (4 + 24 + 8) + (4 + 8 + 8));
    }

    #[test]
    fn serial_moves_only_on_a_change_and_unchanged_settings_keep_theirs() {
        let mut settings = XSettings::new(DpiValues::for_scale(1.0));
        assert_eq!(settings.serial(), 1);
        assert!(!settings.set(DpiValues::for_scale(1.0)));
        assert_eq!(settings.serial(), 1);

        assert!(settings.set(DpiValues::for_scale(1.25)));
        assert_eq!(settings.serial(), 2);
        let data = settings.encode();
        assert_eq!(read_u32(&data, 4), 2);
        // Gdk/WindowScalingFactor stayed 1, so it keeps serial 1.
        let window_scale_entry = 12 + (4 + 16 + 8);
        assert_eq!(read_u32(&data, window_scale_entry + 4 + 24), 1);
        assert_eq!(read_u32(&data, 12 + 4 + 16), 2);

        assert!(settings.set(DpiValues::for_scale(2.0)));
        assert_eq!(settings.serial(), 3);
    }

    #[test]
    fn resource_rewrite_replaces_the_dpi_line_and_keeps_the_rest() {
        let before = b"Xcursor.size:\t24\nXft.dpi:\t96\n*background:\t#000\n";
        let after = rewrite_xft_dpi(before, Some(b"120"));
        assert_eq!(
            after,
            b"Xcursor.size:\t24\nXft.dpi:\t120\n*background:\t#000\n".to_vec()
        );
        assert_eq!(xft_dpi_value(&after), Some(&b"120"[..]));

        // Spaces around the name and a repeated line, as xrdb may leave them.
        let messy = b" Xft.dpi :  96\nXft.dpi: 144\nXft.antialias: 1";
        assert_eq!(
            rewrite_xft_dpi(messy, Some(b"120")),
            b"Xft.dpi:\t120\nXft.antialias: 1".to_vec()
        );
        assert_eq!(xft_dpi_value(messy), Some(&b"96"[..]));
    }

    #[test]
    fn resource_rewrite_adds_a_missing_line_and_can_remove_it_again() {
        assert_eq!(
            rewrite_xft_dpi(b"", Some(b"120")),
            b"Xft.dpi:\t120\n".to_vec()
        );
        let added = rewrite_xft_dpi(b"Xcursor.theme:\tAdwaita", Some(b"120"));
        assert_eq!(added, b"Xcursor.theme:\tAdwaita\nXft.dpi:\t120\n".to_vec());
        assert_eq!(xft_dpi_value(b"Xcursor.theme:\tAdwaita\n"), None);

        assert_eq!(
            rewrite_xft_dpi(&added, None),
            b"Xcursor.theme:\tAdwaita\n".to_vec()
        );
        // `Xft.dpix` is a different resource.
        assert_eq!(
            rewrite_xft_dpi(b"Xft.dpix: 1\n", None),
            b"Xft.dpix: 1\n".to_vec()
        );
    }
}
