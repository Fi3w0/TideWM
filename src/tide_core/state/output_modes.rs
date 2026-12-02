//! The mode lists a backend publishes for its outputs: storage in the
//! output's user data, list building, default pick and size/rate matching.
//! Part of the output-head model in `output_heads.rs`, which re-exports
//! these names.

use std::cell::RefCell;

use smithay::output::{Mode, Output};

use crate::output_defaults::{pick_default_mode, ModeCandidate};

/// Upper bound on modes advertised per head. Real connectors report a few
/// dozen; the cap keeps a misbehaving EDID from flooding clients.
pub(crate) const MAX_HEAD_MODES: usize = 256;

/// Refresh tolerance used when a size and refresh rate name a mode, in
/// millihertz. Half a hertz keeps whole-hertz config values working while
/// still telling 59.94 from 60.
const REFRESH_MATCH_TOLERANCE_MHZ: i64 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HeadMode {
    pub mode: Mode,
    pub preferred: bool,
}

/// The mode list a backend can drive on one output, kept in its user data.
struct OutputModes(RefCell<Vec<HeadMode>>);

/// Publishes the modes a backend can drive on `output`.
pub(crate) fn set_output_modes(output: &Output, modes: Vec<HeadMode>) {
    let user_data = output.user_data();
    user_data.insert_if_missing(|| OutputModes(RefCell::new(Vec::new())));
    if let Some(stored) = user_data.get::<OutputModes>() {
        *stored.0.borrow_mut() = modes;
    }
}

/// Marks `output`'s `PhysicalProperties::serial_number` as a placeholder:
/// Smithay needs a string there, but clients should not see one.
struct UnknownSerial;

/// Records that the backend does not know `output`'s serial number.
pub(crate) fn mark_serial_unknown(output: &Output) {
    output.user_data().insert_if_missing(|| UnknownSerial);
}

/// `output`'s serial number, or `None` when the backend marked it unknown.
pub(crate) fn output_serial(output: &Output) -> Option<String> {
    if output.user_data().get::<UnknownSerial>().is_some() {
        return None;
    }
    Some(output.physical_properties().serial_number)
}

/// Modes `output` can switch to: the backend's list when one was
/// published, otherwise only its current mode.
pub(crate) fn output_modes(output: &Output) -> Vec<HeadMode> {
    let mut modes = output
        .user_data()
        .get::<OutputModes>()
        .map(|stored| stored.0.borrow().clone())
        .unwrap_or_default();
    if modes.is_empty() {
        if let Some(mode) = output.current_mode() {
            modes.push(HeadMode {
                mode,
                preferred: output.preferred_mode() == Some(mode),
            });
        }
    }
    modes
}

/// Builds an advertised mode list from `(mode, preferred)` pairs in the
/// backend's order: duplicates (DRM lists the same size and rate with
/// different sync flags) collapse into the first, a later preferred copy
/// still marks it preferred, empty or invalid modes are dropped, and the
/// list stops at [`MAX_HEAD_MODES`].
pub(crate) fn head_modes(modes: impl IntoIterator<Item = (Mode, bool)>) -> Vec<HeadMode> {
    let mut list: Vec<HeadMode> = Vec::new();
    for (mode, preferred) in modes {
        if mode.size.w <= 0 || mode.size.h <= 0 || mode.refresh < 0 {
            continue;
        }
        if let Some(existing) = list.iter_mut().find(|known| known.mode == mode) {
            existing.preferred |= preferred;
            continue;
        }
        if list.len() == MAX_HEAD_MODES {
            break;
        }
        list.push(HeadMode { mode, preferred });
    }
    // Only one mode can be the preferred one; keep the first.
    let mut seen_preferred = false;
    for entry in &mut list {
        if entry.preferred {
            entry.preferred = !seen_preferred;
            seen_preferred = true;
        }
    }
    list
}

/// The mode a disabled head comes up in when nothing else is asked for:
/// the same automatic rule the DRM backend uses at startup
/// (`output_defaults::pick_default_mode`). The advertised list does not
/// carry interlacing, so every mode counts as progressive here. A VGA
/// connector is known by its name, as in KWin.
pub(crate) fn default_head_mode(name: &str, modes: &[HeadMode]) -> Option<Mode> {
    let candidates: Vec<ModeCandidate> = modes
        .iter()
        .map(|entry| ModeCandidate {
            width: entry.mode.size.w,
            height: entry.mode.size.h,
            refresh_mhz: entry.mode.refresh,
            preferred: entry.preferred,
            interlaced: false,
            generated: false,
        })
        .collect();
    pick_default_mode(&candidates, name.starts_with("VGA-")).map(|index| modes[index].mode)
}

/// Finds the advertised mode a size and refresh rate (millihertz, `0` for
/// any) refer to: the closest refresh within half a hertz, or for `0` the
/// preferred mode of that size, then its fastest one.
pub(crate) fn match_mode(
    modes: &[HeadMode],
    width: i32,
    height: i32,
    refresh_mhz: i32,
) -> Option<Mode> {
    let same_size = modes
        .iter()
        .filter(|entry| entry.mode.size.w == width && entry.mode.size.h == height);
    if refresh_mhz <= 0 {
        let candidates: Vec<&HeadMode> = same_size.collect();
        return candidates
            .iter()
            .find(|entry| entry.preferred)
            .or_else(|| candidates.iter().max_by_key(|entry| entry.mode.refresh))
            .map(|entry| entry.mode);
    }
    same_size
        .map(|entry| {
            let difference = (i64::from(entry.mode.refresh) - i64::from(refresh_mhz)).abs();
            (entry.mode, difference)
        })
        .filter(|(_, difference)| *difference < REFRESH_MATCH_TOLERANCE_MHZ)
        .min_by_key(|(_, difference)| *difference)
        .map(|(mode, _)| mode)
}
