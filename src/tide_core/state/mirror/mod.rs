//! Monitor mirroring: one output (the target) shows another output's (the
//! source's) picture, scaled to fit with bars.
//!
//! A mirrored target leaves the desktop the way an unplugged monitor does
//! (`Tide::disconnect_output`): its workspaces and windows move to a
//! fallback and remember their home, layer surfaces on it close, the
//! `wl_output` global goes away and the pointer cannot enter. Only its
//! scanout surface stays alive in the backend, which draws the source's
//! frame (see `frames`). Unmirroring runs the replug path, so the home
//! workspaces come back.
//!
//! Rules that keep this simple: a mirror target is never a source and a
//! source is never a target, so cycles and chains cannot exist; a virtual
//! output has no display and is never a target.

use std::collections::HashSet;

use smithay::{
    output::Output,
    utils::{Logical, Point},
};

use super::Tide;

mod actions;
mod attach;
mod config;
pub(crate) mod frames;
mod ipc;
mod resolve;

/// Who owns a mirror.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MirrorOrigin {
    /// An `output { mirror = ... }` block: kept in step with the config.
    Config,
    /// An action or IPC call: lives until unmirrored or TideWM exits.
    Runtime,
}

/// One mirrored target.
pub(crate) struct MirrorEntry {
    pub(crate) target: Output,
    pub(crate) source: Output,
    pub(crate) origin: MirrorOrigin,
    /// Where the target sat in the space, restored when it comes back.
    pub(crate) position: Point<i32, Logical>,
}

/// Mirror bookkeeping owned by `Tide`.
#[derive(Default)]
pub(crate) struct MirrorState {
    pub(crate) entries: Vec<MirrorEntry>,
    /// Config-owned targets the user unmirrored by hand; they stay
    /// unmirrored until the next config reload.
    pub(crate) suppressed: HashSet<String>,
    /// Problems already logged for the current config, so a refused mirror
    /// is reported once and not at every hotplug.
    pub(crate) warned: HashSet<String>,
    /// Set while a mirror is attached or restored, so the connect and
    /// disconnect hooks do not start another round.
    pub(crate) reconciling: bool,
    pub(crate) frames: frames::MirrorFrames,
    /// The `wl_output` global of each connected monitor (see
    /// `output_globals`), so a mirror can retract and recreate one.
    pub(crate) globals:
        std::collections::HashMap<Output, smithay::reexports::wayland_server::backend::GlobalId>,
}

impl Tide {
    pub(crate) fn is_mirror_target(&self, output: &Output) -> bool {
        self.output_heads
            .mirrors
            .entries
            .iter()
            .any(|entry| &entry.target == output)
    }

    /// The output whose picture `target` shows.
    pub(crate) fn mirror_source_of(&self, target: &Output) -> Option<Output> {
        self.output_heads
            .mirrors
            .entries
            .iter()
            .find(|entry| &entry.target == target)
            .map(|entry| entry.source.clone())
    }

    pub(crate) fn mirror_targets_of(&self, source: &Output) -> Vec<Output> {
        self.output_heads
            .mirrors
            .entries
            .iter()
            .filter(|entry| &entry.source == source)
            .map(|entry| entry.target.clone())
            .collect()
    }

    /// `(target, source)` pairs.
    pub(crate) fn mirrored_outputs(&self) -> impl Iterator<Item = (&Output, &Output)> {
        self.output_heads
            .mirrors
            .entries
            .iter()
            .map(|entry| (&entry.target, &entry.source))
    }

    /// Every monitor with a display to power: the desktop's outputs and the
    /// ones that are mirroring, which a blanked desktop must not leave lit.
    pub(crate) fn powered_outputs(&self) -> Vec<Output> {
        self.space
            .outputs()
            .chain(self.mirrored_outputs().map(|(target, _)| target))
            .cloned()
            .collect()
    }

    /// Connector name of the output `name` mirrors, for IPC.
    pub(crate) fn mirror_of_name(&self, name: &str) -> Option<String> {
        self.output_heads
            .mirrors
            .entries
            .iter()
            .find(|entry| entry.target.name() == name)
            .map(|entry| entry.source.name())
    }
}
