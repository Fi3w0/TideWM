//! Keeping mirrors in step with `output { mirror = ... }` blocks.

use smithay::output::Output;

use super::{resolve::selector_matches, MirrorOrigin};
use crate::{config::OutputConfig, state::output_heads::output_serial, Tide};

impl Tide {
    /// The `mirror` source the config asks `output` to show, if any.
    fn configured_mirror_source(&self, output: &Output) -> Option<String> {
        let physical = output.physical_properties();
        let serial = output_serial(output);
        OutputConfig::find(
            &self.config.outputs,
            &output.name(),
            &physical.make,
            &physical.model,
            serial.as_deref(),
        )
        .and_then(|config| config.mirror.clone())
    }

    /// Creates, changes and removes config-owned mirrors to match the
    /// config. Runs after an output appears, on startup and on reload. A
    /// mirror whose source is not connected waits for it. Runtime mirrors
    /// are left alone.
    pub(crate) fn reconcile_config_mirrors(&mut self) {
        if self.output_heads.mirrors.reconciling {
            return;
        }
        // Config-owned mirrors the config no longer asks for, or asks for
        // with another source.
        let stale: Vec<Output> = self
            .output_heads
            .mirrors
            .entries
            .iter()
            .filter(|entry| entry.origin == MirrorOrigin::Config)
            .filter(|entry| {
                self.configured_mirror_source(&entry.target)
                    .is_none_or(|source| !selector_matches(&source, &entry.source))
            })
            .map(|entry| entry.target.clone())
            .collect();
        for target in stale {
            if let Some(index) = self
                .output_heads
                .mirrors
                .entries
                .iter()
                .position(|entry| entry.target == target)
            {
                let entry = self.output_heads.mirrors.entries.remove(index);
                self.restore_mirror_target(entry);
            }
        }

        let wanted: Vec<(Output, String)> = self
            .space
            .outputs()
            .filter(|output| {
                !self
                    .output_heads
                    .mirrors
                    .suppressed
                    .contains(&output.name())
            })
            .filter_map(|output| Some((output.clone(), self.configured_mirror_source(output)?)))
            .collect();
        for (target, source) in wanted {
            if self.is_mirror_target(&target) || self.find_mirror_output(&source).is_none() {
                // Already done, or the source is not connected yet.
                continue;
            }
            if let Err(error) = self.mirror_output(&target.name(), &source, MirrorOrigin::Config) {
                if self
                    .output_heads
                    .mirrors
                    .warned
                    .insert(format!("{}:{error}", target.name()))
                {
                    tracing::warn!(%error, "Ignoring the mirror setting of {}", target.name());
                }
            }
        }
    }
}
