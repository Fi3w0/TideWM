//! Tracks an adaptive-sync (VRR) change until a real commit carries it.
//!
//! On the pinned Smithay `840be4e`, `DrmSurface::use_vrr` without a modeset
//! runs a `TEST_ONLY` commit and then records the new value as current at
//! once. KMS only receives `VRR_ENABLED` with the next real atomic commit,
//! but `DrmCompositor` sees no damage on an unchanged screen and returns
//! `EmptyFrame`, so the change could wait for the next damage. While the
//! change is unsent, an empty frame resets the compositor state so the
//! retry commits.

#[derive(Debug, Default)]
pub(crate) struct VrrCommit {
    unsent: bool,
}

impl VrrCommit {
    /// `use_vrr` accepted a new value.
    pub(crate) fn changed(&mut self) {
        self.unsent = true;
    }

    /// A `DrmCompositor` frame was queued; it carried the value.
    pub(crate) fn frame_queued(&mut self) {
        self.unsent = false;
    }

    /// Whether an `EmptyFrame` must be turned into a full commit.
    pub(crate) fn needs_forced_commit(&self) -> bool {
        self.unsent
    }
}

#[cfg(test)]
mod tests {
    use super::VrrCommit;

    #[test]
    fn a_vrr_change_forces_commits_until_a_frame_carries_it() {
        let mut vrr = VrrCommit::default();
        assert!(!vrr.needs_forced_commit(), "nothing to send yet");
        vrr.changed();
        // The first frame after the change found no damage.
        assert!(vrr.needs_forced_commit());
        // Nor did the retry; the change is still unsent.
        assert!(vrr.needs_forced_commit());
        vrr.frame_queued();
        assert!(!vrr.needs_forced_commit(), "the queued frame carried it");
    }
}
