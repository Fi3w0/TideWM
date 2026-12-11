//! `ocean { overview { } }`: the Ocean overview that zooms the camera out to
//! every window and finds one by typing.
use crate::config::{
    values::{parse_f32_clamped, set_i32_clamped},
    warnings,
};
use crate::waves::Entry;

/// Largest margin accepted, in logical pixels.
pub(crate) const MAX_PADDING: i32 = 512;

#[derive(Debug, Clone, PartialEq)]
pub struct OceanOverviewConfig {
    /// How dark a window that does not match the typed query is drawn, 0
    /// (not at all) to 1 (black). Nothing is dimmed while no query is typed.
    pub dim: f32,
    /// Margin kept clear around the windows when the camera zooms out, in
    /// logical pixels.
    pub padding: i32,
}

impl Default for OceanOverviewConfig {
    fn default() -> Self {
        Self {
            dim: 0.6,
            padding: 64,
        }
    }
}

pub(super) fn apply_ocean_overview_block(config: &mut OceanOverviewConfig, body: &[Entry]) {
    for (entry, _source) in warnings::located(body) {
        let Entry::Assign(key, value) = entry else {
            warnings::unexpected_entry(entry, "ocean.overview", &[]);
            continue;
        };
        warnings::match_names!(key.as_str(), "key", "ocean.overview", {
            "dim" => {
                if let Some(dim) = parse_f32_clamped(value.trim(), 0.0, 1.0, key) {
                    config.dim = dim;
                }
            },
            "padding" => set_i32_clamped(&mut config.padding, key, value.trim(), 0, MAX_PADDING),
        });
    }
}

#[cfg(test)]
#[path = "ocean_overview_tests.rs"]
mod tests;
