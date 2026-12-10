//! Putting an output into and out of a mirror.

use smithay::output::Output;

use super::{MirrorEntry, MirrorOrigin};
use crate::state::Tide;

impl Tide {
    /// Makes `target` show `source`'s picture. Both are output selectors.
    /// `Err` is the reason it was refused; nothing changes then.
    pub(crate) fn mirror_output(
        &mut self,
        target: &str,
        source: &str,
        origin: MirrorOrigin,
    ) -> Result<(), String> {
        let target = self
            .find_mirror_output(target)
            .ok_or_else(|| format!("unknown output {target}"))?;
        let source = self
            .find_mirror_output(source)
            .ok_or_else(|| format!("unknown output {source}"))?;
        if target == source {
            return Err(format!("cannot mirror {} onto itself", target.name()));
        }
        if self.is_virtual_output(&target) {
            return Err(format!(
                "{} is a virtual output with no display to mirror onto",
                target.name()
            ));
        }
        if let Some(of) = self.mirror_source_of(&source) {
            return Err(format!(
                "{} already mirrors {}; mirror {} instead",
                source.name(),
                of.name(),
                of.name()
            ));
        }
        if let Some(by) = self.mirror_targets_of(&target).first() {
            return Err(format!(
                "{} is mirrored by {}; unmirror that first",
                target.name(),
                by.name()
            ));
        }
        if let Some(entry) = self
            .output_heads
            .mirrors
            .entries
            .iter_mut()
            .find(|entry| entry.target == target)
        {
            // Already mirroring: only the source can change, and the layout
            // stays as it is.
            entry.origin = origin;
            if entry.source != source {
                entry.source = source.clone();
                self.output_heads.mirrors.frames.forget(&target);
                self.queue_mirror_frames_for(&source, true);
            }
            return Ok(());
        }

        let geometry = self.space.output_geometry(&target);
        let position = geometry.map(|geo| geo.loc).unwrap_or_default();
        let pointer_inside = geometry.is_some_and(|geo| {
            self.seat
                .get_pointer()
                .is_some_and(|pointer| geo.to_f64().contains(pointer.current_location()))
        });
        let reconciling = std::mem::replace(&mut self.output_heads.mirrors.reconciling, true);
        // The unplug path: workspaces and windows move to a fallback and
        // keep their home, layer surfaces close, the space forgets the
        // output.
        self.disconnect_output(&target);
        if let Some(global) = self.take_output_global(&target) {
            self.retract_output_global(global);
        }
        self.output_heads.mirrors.reconciling = reconciling;
        self.output_heads.mirrors.entries.push(MirrorEntry {
            target: target.clone(),
            source: source.clone(),
            origin,
            position,
        });
        if pointer_inside {
            self.warp_pointer_to_monitor(&source);
        }
        self.queue_mirror_frames_for(&source, true);
        tracing::info!(
            target = target.name(),
            source = source.name(),
            ?origin,
            "Output mirrored"
        );
        Ok(())
    }

    /// Gives a mirrored output back to the desktop. A config-owned mirror
    /// stays off until the next config reload.
    pub(crate) fn unmirror_output(&mut self, target: &str) -> Result<(), String> {
        let output = self
            .find_mirror_target(target)
            .ok_or_else(|| format!("{target} is not mirroring anything"))?;
        let Some(index) = self
            .output_heads
            .mirrors
            .entries
            .iter()
            .position(|entry| entry.target == output)
        else {
            return Err(format!("{target} is not mirroring anything"));
        };
        let entry = self.output_heads.mirrors.entries.remove(index);
        if entry.origin == MirrorOrigin::Config {
            self.output_heads.mirrors.suppressed.insert(output.name());
        }
        self.restore_mirror_target(entry);
        Ok(())
    }

    /// Restores every target mirroring `source`, which is about to leave.
    /// Config-owned ones mirror again when the source returns.
    pub(crate) fn detach_mirrors_of(&mut self, source: &Output) {
        let (leaving, staying): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.output_heads.mirrors.entries)
                .into_iter()
                .partition(|entry| &entry.source == source);
        self.output_heads.mirrors.entries = staying;
        for entry in leaving {
            self.restore_mirror_target(entry);
        }
    }

    /// Drops the entry of a target that was unplugged while mirroring. It
    /// had already left the desktop, and its global was retracted then.
    pub(crate) fn forget_mirror_target(&mut self, target: &Output) -> bool {
        let before = self.output_heads.mirrors.entries.len();
        self.output_heads
            .mirrors
            .entries
            .retain(|entry| &entry.target != target);
        self.output_heads.mirrors.frames.forget(target);
        before != self.output_heads.mirrors.entries.len()
    }

    /// The replug path for a target that stopped mirroring: a new
    /// `wl_output` global, and its home workspaces come back.
    pub(super) fn restore_mirror_target(&mut self, entry: MirrorEntry) {
        self.output_heads.mirrors.frames.forget(&entry.target);
        let reconciling = std::mem::replace(&mut self.output_heads.mirrors.reconciling, true);
        self.connect_output(&entry.target, entry.position);
        self.output_heads.mirrors.reconciling = reconciling;
        self.output_layout_changed();
        self.request_output_redraw(&entry.target);
        tracing::info!(
            target = entry.target.name(),
            source = entry.source.name(),
            "Output unmirrored"
        );
    }
}
