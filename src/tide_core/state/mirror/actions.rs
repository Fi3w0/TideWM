//! `mirror-output` and `unmirror-output`: keybinds, `tidectl action` and
//! scripts all arrive here.

use super::MirrorOrigin;
use crate::state::Tide;

impl Tide {
    pub(crate) fn run_mirror_action(&mut self, target: &str, source: &str) {
        if let Err(error) = self.mirror_output(target, source, MirrorOrigin::Runtime) {
            tracing::warn!(%error, "Could not mirror the output");
        }
    }

    pub(crate) fn run_unmirror_action(&mut self, target: &str) {
        if let Err(error) = self.unmirror_output(target) {
            tracing::warn!(%error, "Could not unmirror the output");
        }
    }
}
