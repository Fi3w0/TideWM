//! What `output-changed` compares: one fingerprint per output.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
};

use crate::state::Tide;

impl Tide {
    /// A fingerprint per listed output: every output in the space plus the
    /// monitors that are mirroring (they stay listed, so mirroring one
    /// reports a change, not a removal). The mirror source is part of it.
    pub(in crate::tide_core::state) fn output_fingerprints(&self) -> HashMap<String, u64> {
        self.space
            .outputs()
            .chain(self.mirrored_outputs().map(|(target, _)| target))
            .map(|output| {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                let loc = output.current_location();
                (loc.x, loc.y).hash(&mut hasher);
                output
                    .current_mode()
                    .map(|m| (m.size.w, m.size.h, m.refresh))
                    .hash(&mut hasher);
                output
                    .current_scale()
                    .fractional_scale()
                    .to_bits()
                    .hash(&mut hasher);
                format!("{:?}", output.current_transform()).hash(&mut hasher);
                self.mirror_of_name(&output.name()).hash(&mut hasher);
                (output.name(), hasher.finish())
            })
            .collect()
    }
}
