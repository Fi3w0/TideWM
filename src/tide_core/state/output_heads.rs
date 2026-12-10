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

use smithay::{
    output::{Mode, Output},
    utils::{Logical, Point, Transform},
};

use super::Tide;

#[path = "mirror/mod.rs"]
pub(crate) mod mirror;

pub(crate) use super::output_modes::{
    default_head_mode, head_modes, mark_serial_unknown, match_mode, output_modes, output_serial,
    set_output_modes, HeadMode,
};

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
    fn reconcile_lid_outputs(&mut self, _state: &mut Tide) -> bool {
        false
    }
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
    /// Monitors showing another output's picture, and the `wl_output`
    /// globals a mirror retracts and recreates.
    pub(crate) mirrors: mirror::MirrorState,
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
    use crate::state::output_modes::MAX_HEAD_MODES;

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
