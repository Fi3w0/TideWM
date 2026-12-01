//! Output heads: every connected display, enabled or disabled, with the
//! modes its backend can drive.
//!
//! Backends publish facts here and never get queried from protocol code.
//! The DRM backend stores each connector's mode list in the output's user
//! data and publishes connected connectors that have no scanout surface as
//! disabled heads. Outputs without a published list (the nested window and
//! virtual outputs) advertise their single current mode. The
//! wlr-output-management handler reads [`Tide::output_head_states`]
//! snapshots and diffs them, the same way niri's
//! `OutputManagementManagerState::notify_changes` diffs its IPC output map.

use std::cell::RefCell;

use smithay::{
    output::{Mode, Output},
    utils::{Logical, Point, Transform},
};

use super::Tide;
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

/// A connected display that has no scanout surface, as its backend saw it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DisabledHead {
    pub name: String,
    pub make: String,
    pub model: String,
    /// `None` when the display reports no serial.
    pub serial_number: Option<String>,
    /// Millimetres, `(0, 0)` when unknown.
    pub physical_size: (i32, i32),
    pub modes: Vec<HeadMode>,
}

/// One head as a client sees it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HeadState {
    pub name: String,
    pub description: String,
    pub make: String,
    pub model: String,
    /// `None` leaves out the optional `serial_number` event.
    pub serial_number: Option<String>,
    pub physical_size: (i32, i32),
    pub modes: Vec<HeadMode>,
    /// `None` while the head is disabled.
    pub enabled: Option<EnabledHead>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EnabledHead {
    /// Index into `HeadState::modes`.
    pub current_mode: Option<usize>,
    pub position: Point<i32, Logical>,
    pub transform: Transform,
    pub scale: f64,
}

/// What a newly enabled head starts with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OutputSetup {
    pub mode: Mode,
    pub transform: Transform,
    pub scale: f64,
    pub position: Point<i32, Logical>,
}

/// Backend side of an output configuration transaction. Only physical
/// outputs go through it; virtual outputs are TideWM's own. Each method
/// either fully succeeds or leaves its output as it was.
pub(crate) trait OutputBackend {
    /// Checks that `mode` can be used on the enabled `output` without
    /// changing anything.
    fn test_mode(&mut self, output: &Output, mode: Mode) -> Result<(), String>;
    /// Switches the enabled `output`'s scanout to `mode`. The caller
    /// updates the `Output` state.
    fn set_mode(&mut self, output: &Output, mode: Mode) -> Result<(), String>;
    /// Checks that the disabled head `name` can come up in `mode`.
    fn test_enable(&mut self, name: &str, mode: Mode) -> Result<(), String>;
    /// Brings the disabled head `name` up through the same path as a
    /// hotplugged connector.
    fn enable(&mut self, state: &mut Tide, name: &str, setup: OutputSetup) -> Result<(), String>;
    /// Takes `output` down through the same path as an unplugged connector,
    /// keeping it listed as a disabled head.
    fn disable(&mut self, state: &mut Tide, output: &Output) -> Result<(), String>;
}

/// Head bookkeeping owned by `Tide`.
#[derive(Default)]
pub(crate) struct OutputHeads {
    backend: Option<Box<dyn OutputBackend>>,
    disabled: Vec<DisabledHead>,
    /// Nesting depth of a running transaction; head refreshes inside it
    /// are coalesced into one at the end so clients never see half of it.
    batch: u32,
    dirty: bool,
}

impl Tide {
    pub(crate) fn install_output_backend(&mut self, backend: Box<dyn OutputBackend>) {
        self.output_heads.backend = Some(backend);
    }

    pub(crate) fn has_output_backend(&self) -> bool {
        self.output_heads.backend.is_some()
    }

    /// Runs `f` with the backend taken out of `self`, so the backend can
    /// call back into the compositor's output lifecycle.
    pub(crate) fn with_output_backend<R>(
        &mut self,
        f: impl FnOnce(&mut dyn OutputBackend, &mut Tide) -> R,
    ) -> Option<R> {
        let mut backend = self.output_heads.backend.take()?;
        let result = f(backend.as_mut(), self);
        self.output_heads.backend = Some(backend);
        Some(result)
    }

    /// Replaces the backend's list of connected but disabled heads.
    pub(crate) fn set_disabled_heads(&mut self, heads: Vec<DisabledHead>) {
        if self.output_heads.disabled != heads {
            self.output_heads.disabled = heads;
            self.refresh_output_heads();
        }
    }

    pub(crate) fn disabled_head(&self, name: &str) -> Option<&DisabledHead> {
        self.output_heads
            .disabled
            .iter()
            .find(|head| head.name == name)
    }

    pub(crate) fn begin_output_batch(&mut self) {
        self.output_heads.batch += 1;
    }

    pub(crate) fn end_output_batch(&mut self) {
        self.output_heads.batch = self.output_heads.batch.saturating_sub(1);
        if self.output_heads.batch == 0 && std::mem::take(&mut self.output_heads.dirty) {
            self.refresh_output_heads();
        }
    }

    /// Sends head changes to wlr-output-management clients. Call after any
    /// hotplug, mode, enable or layout change.
    pub(crate) fn refresh_output_heads(&mut self) {
        if self.output_heads.batch > 0 {
            self.output_heads.dirty = true;
            return;
        }
        let heads = self.output_head_states();
        self.wlr_output_management_state.update(heads);
    }

    /// Every head: mapped outputs in space order, then disabled ones.
    pub(crate) fn output_head_states(&self) -> Vec<HeadState> {
        let mut heads: Vec<HeadState> = self
            .space
            .outputs()
            .map(|output| {
                let props = output.physical_properties();
                let mut modes = output_modes(output);
                let current = output.current_mode();
                let current_mode = current.map(|mode| {
                    modes
                        .iter()
                        .position(|entry| entry.mode == mode)
                        .unwrap_or_else(|| {
                            modes.push(HeadMode {
                                mode,
                                preferred: false,
                            });
                            modes.len() - 1
                        })
                });
                HeadState {
                    name: output.name(),
                    description: output.description(),
                    make: props.make,
                    model: props.model,
                    serial_number: output_serial(output),
                    physical_size: (props.size.w, props.size.h),
                    modes,
                    enabled: Some(EnabledHead {
                        current_mode,
                        position: self
                            .space
                            .output_geometry(output)
                            .map(|geo| geo.loc)
                            .unwrap_or_default(),
                        transform: output.current_transform(),
                        scale: output.current_scale().fractional_scale(),
                    }),
                }
            })
            .collect();
        for head in &self.output_heads.disabled {
            if heads.iter().any(|known| known.name == head.name) {
                continue;
            }
            heads.push(HeadState {
                name: head.name.clone(),
                // Same format Smithay's `Output::new` gives mapped outputs.
                description: format!("{} - {} - {}", head.make, head.model, head.name),
                make: head.make.clone(),
                model: head.model.clone(),
                serial_number: head.serial_number.clone(),
                physical_size: head.physical_size,
                modes: head.modes.clone(),
                enabled: None,
            });
        }
        heads
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(w: i32, h: i32, refresh: i32) -> Mode {
        Mode {
            size: (w, h).into(),
            refresh,
        }
    }

    #[test]
    fn drm_mode_lists_collapse_duplicates_and_keep_one_preferred() {
        let list = head_modes([
            (mode(2560, 1440, 165_000), true),
            (mode(2560, 1440, 165_000), false),
            (mode(2560, 1440, 59_951), false),
            (mode(1920, 1080, 60_000), true),
            (mode(1920, 1080, 59_940), false),
            (mode(0, 1080, 60_000), false),
            (mode(1920, 1080, -1), false),
        ]);
        assert_eq!(
            list,
            vec![
                HeadMode {
                    mode: mode(2560, 1440, 165_000),
                    preferred: true
                },
                HeadMode {
                    mode: mode(2560, 1440, 59_951),
                    preferred: false
                },
                HeadMode {
                    mode: mode(1920, 1080, 60_000),
                    preferred: false
                },
                HeadMode {
                    mode: mode(1920, 1080, 59_940),
                    preferred: false
                },
            ]
        );
        assert_eq!(
            default_head_mode("DP-1", &list),
            Some(mode(2560, 1440, 165_000))
        );
    }

    #[test]
    fn disabled_heads_come_up_in_the_fastest_native_mode() {
        let list = head_modes([
            (mode(2560, 1440, 59_951), true),
            (mode(2560, 1440, 143_912), false),
            (mode(1920, 1080, 240_000), false),
        ]);
        assert_eq!(
            default_head_mode("DP-2", &list),
            Some(mode(2560, 1440, 143_912))
        );
        // VGA stays away from the refresh step.
        assert_eq!(
            default_head_mode("VGA-1", &list),
            Some(mode(2560, 1440, 143_912))
        );
    }

    #[test]
    fn mode_lists_are_capped() {
        let list = head_modes((1..=1000).map(|w| (mode(w, 100, 60_000), false)));
        assert_eq!(list.len(), MAX_HEAD_MODES);
    }

    #[test]
    fn requested_sizes_and_rates_pick_the_closest_mode() {
        let list = head_modes([
            (mode(1920, 1080, 60_000), false),
            (mode(1920, 1080, 59_940), false),
            (mode(1920, 1080, 144_000), true),
            (mode(1280, 720, 60_000), false),
        ]);
        assert_eq!(
            match_mode(&list, 1920, 1080, 59_940),
            Some(mode(1920, 1080, 59_940))
        );
        assert_eq!(
            match_mode(&list, 1920, 1080, 60_000),
            Some(mode(1920, 1080, 60_000))
        );
        assert_eq!(
            match_mode(&list, 1920, 1080, 0),
            Some(mode(1920, 1080, 144_000))
        );
        assert_eq!(
            match_mode(&list, 1280, 720, 0),
            Some(mode(1280, 720, 60_000))
        );
        assert_eq!(match_mode(&list, 1920, 1080, 75_000), None);
        assert_eq!(match_mode(&list, 800, 600, 0), None);
        assert_eq!(default_head_mode("DP-1", &[]), None);
    }
}
