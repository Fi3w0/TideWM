//! Adopting durable window ownership stranded across a zero-output interval.

use std::collections::HashSet;

use smithay::output::Output;

use super::super::Tide;

impl Tide {
    /// Adopt durable ownership left behind by a zero-output interval. A
    /// connector may return under a different kernel name (for example after
    /// moving the cable), so waiting for the old name would strand the whole
    /// Classic session indefinitely.
    ///
    /// Orphaned output names whose departed identity matches `to_output` are
    /// adopted first so the returning monitor reclaims its own workspaces
    /// natively before taking in any unrelated orphans.
    pub(crate) fn adopt_orphaned_output_windows(&mut self, to_output: &str) {
        let live_outputs: HashSet<String> = self.space.outputs().map(Output::name).collect();
        let mut owned_outputs: HashSet<String> = self
            .spatial
            .workspaces
            .layout
            .populated_workspaces()
            .into_iter()
            .map(|(output, _)| output)
            .collect();
        owned_outputs.extend(
            self.spatial
                .workspaces
                .floating_workspace
                .values()
                .map(|tag| tag.output.clone()),
        );
        owned_outputs.extend(
            self.spatial
                .workspaces
                .classic_depth
                .output_names()
                .map(str::to_string),
        );
        owned_outputs.extend(self.fullscreen.values().map(|entry| entry.output.clone()));
        owned_outputs.extend(self.maximized.values().map(|entry| entry.output.clone()));
        owned_outputs.extend(self.groups.iter().map(|group| group.output.clone()));

        let to_identity = self
            .output_by_name(to_output)
            .map(|output| self.output_identity(&output));
        let mut orphaned: Vec<String> = owned_outputs
            .into_iter()
            .filter(|output| output != to_output && !live_outputs.contains(output))
            .collect();
        orphaned.sort_by(|a, b| {
            let a_native = to_identity.as_ref().is_some_and(|id| {
                self.spatial
                    .workspaces
                    .homes
                    .departed_identity(a)
                    .is_some_and(|dep| dep.matches(id))
            });
            let b_native = to_identity.as_ref().is_some_and(|id| {
                self.spatial
                    .workspaces
                    .homes
                    .departed_identity(b)
                    .is_some_and(|dep| dep.matches(id))
            });
            b_native.cmp(&a_native).then_with(|| a.cmp(b))
        });
        for output in orphaned {
            tracing::info!(
                from = output,
                to = to_output,
                "Adopting orphaned output ownership"
            );
            self.migrate_output_windows(&output, to_output);
        }
    }
}
