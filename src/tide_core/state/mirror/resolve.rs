//! Output selectors for mirroring: a connector name or `make model serial`.

use smithay::output::Output;

use crate::config::output_selector_matches;

use crate::state::{output_heads::output_serial, Tide};

/// Whether `selector` addresses `output`.
pub(super) fn selector_matches(selector: &str, output: &Output) -> bool {
    let physical = output.physical_properties();
    let serial = output_serial(output);
    output_selector_matches(
        selector,
        &output.name(),
        &physical.make,
        &physical.model,
        serial.as_deref(),
    )
}

impl Tide {
    /// The output `selector` names, among the desktop's outputs and the ones
    /// currently mirroring.
    pub(super) fn find_mirror_output(&self, selector: &str) -> Option<Output> {
        self.space
            .outputs()
            .chain(
                self.output_heads
                    .mirrors
                    .entries
                    .iter()
                    .map(|entry| &entry.target),
            )
            .find(|output| selector_matches(selector, output))
            .cloned()
    }

    /// The mirrored target `selector` names.
    pub(super) fn find_mirror_target(&self, selector: &str) -> Option<Output> {
        self.output_heads
            .mirrors
            .entries
            .iter()
            .map(|entry| &entry.target)
            .find(|output| selector_matches(selector, output))
            .cloned()
    }
}
