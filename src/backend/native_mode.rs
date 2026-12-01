//! Which of a connector's modes is the display's native (preferred) one.
//!
//! The rule, in order:
//! 1. the first mode the kernel flags `DRM_MODE_TYPE_PREFERRED`;
//! 2. otherwise the mode matching the EDID's first detailed timing, which
//!    EDID defines as the preferred timing: same size and scan type, the
//!    closest refresh rate within half a hertz;
//! 3. otherwise none. The DRM backend then advertises the mode it would
//!    light up automatically (`output_defaults::pick_default_mode`), so
//!    output-management clients always see one preferred mode.

use crate::output_defaults::ModeCandidate;

/// Largest refresh gap, in millihertz, between an EDID timing and the
/// DRM mode it describes. Rounding in the two calculations differs.
const REFRESH_TOLERANCE_MHZ: i32 = 500;

/// The display's preferred timing as its EDID states it, in the units DRM
/// modes are compared in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NativeTiming {
    pub width: i32,
    pub height: i32,
    pub refresh_mhz: i32,
    pub interlaced: bool,
}

/// Index of the native mode in `modes` by the rule in the module docs.
pub(crate) fn native_mode_index(
    modes: &[ModeCandidate],
    edid_timing: Option<NativeTiming>,
) -> Option<usize> {
    if let Some(flagged) = modes.iter().position(|mode| mode.preferred) {
        return Some(flagged);
    }
    let timing = edid_timing?;
    modes
        .iter()
        .enumerate()
        .filter(|(_, mode)| {
            mode.width == timing.width
                && mode.height == timing.height
                && mode.interlaced == timing.interlaced
        })
        .map(|(index, mode)| (index, mode.refresh_mhz.abs_diff(timing.refresh_mhz)))
        .filter(|(_, gap)| *gap <= REFRESH_TOLERANCE_MHZ.unsigned_abs())
        .min_by_key(|(_, gap)| *gap)
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(width: i32, height: i32, refresh_mhz: i32, preferred: bool) -> ModeCandidate {
        ModeCandidate {
            width,
            height,
            refresh_mhz,
            preferred,
            interlaced: false,
            generated: false,
        }
    }

    fn timing(width: i32, height: i32, refresh_mhz: i32) -> Option<NativeTiming> {
        Some(NativeTiming {
            width,
            height,
            refresh_mhz,
            interlaced: false,
        })
    }

    #[test]
    fn kernel_flag_wins_over_edid() {
        let modes = [
            mode(3840, 2160, 60_000, false),
            mode(2560, 1440, 59_951, true),
        ];
        assert_eq!(
            native_mode_index(&modes, timing(3840, 2160, 60_000)),
            Some(1)
        );
    }

    #[test]
    fn edid_timing_picks_the_closest_matching_mode() {
        let modes = [
            mode(1920, 1080, 60_000, false),
            mode(3840, 2160, 30_000, false),
            mode(3840, 2160, 59_940, false),
            mode(3840, 2160, 60_000, false),
        ];
        assert_eq!(
            native_mode_index(&modes, timing(3840, 2160, 59_997)),
            Some(3)
        );
        assert_eq!(
            native_mode_index(&modes, timing(3840, 2160, 59_941)),
            Some(2)
        );
    }

    #[test]
    fn edid_timing_must_match_size_scan_and_rate() {
        let mut interlaced = mode(1920, 1080, 60_000, false);
        interlaced.interlaced = true;
        let modes = [interlaced, mode(1920, 1080, 50_000, false)];
        assert_eq!(native_mode_index(&modes, timing(1920, 1080, 60_000)), None);
        assert_eq!(native_mode_index(&modes, timing(1280, 720, 60_000)), None);
    }

    #[test]
    fn nothing_flagged_and_no_edid_gives_none() {
        let modes = [mode(1920, 1080, 60_000, false)];
        assert_eq!(native_mode_index(&modes, None), None);
        assert_eq!(native_mode_index(&[], timing(1920, 1080, 60_000)), None);
    }
}
