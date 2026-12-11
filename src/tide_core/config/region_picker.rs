//! `region_picker { }`: how the compositor-drawn region drag looks. The
//! drag serves `pick-region` and the screencast picker's Region card. The
//! defaults match the built-in screencast picker: its dim and its 2 px
//! selection ring in the panel's text colour.
use super::{
    values::{parse_f32_clamped, parse_rgba_color, set_bool, set_i32_clamped},
    warnings,
};
use crate::waves::Entry;

/// Thickest outline accepted, in logical pixels.
pub(crate) const MAX_BORDER_WIDTH: i32 = 16;

#[derive(Debug, Clone, PartialEq)]
pub struct RegionPickerConfig {
    /// How dark the outputs get outside the selection, 0 (no dim) to 1.
    pub dim: f32,
    /// Outline around the selection in logical pixels; 0 draws none.
    pub border_width: i32,
    /// Outline colour, straight-alpha RGBA.
    pub border_color: [f32; 4],
    /// Show the selection's logical size next to it.
    pub size_label: bool,
}

impl Default for RegionPickerConfig {
    fn default() -> Self {
        Self {
            dim: 0.55,
            border_width: 2,
            border_color: [
                0xed as f32 / 255.0,
                0xed as f32 / 255.0,
                0xed as f32 / 255.0,
                1.0,
            ],
            size_label: true,
        }
    }
}

pub(super) fn apply_region_picker_block(config: &mut RegionPickerConfig, body: &[Entry]) {
    for (entry, _source) in warnings::located(body) {
        let Entry::Assign(key, value) = entry else {
            warnings::unexpected_entry(entry, "region_picker", &[]);
            continue;
        };
        warnings::match_names!(key.as_str(), "key", "region_picker", {
            "dim" => {
                if let Some(dim) = parse_f32_clamped(value.trim(), 0.0, 1.0, key) {
                    config.dim = dim;
                }
            },
            "border_width" => set_i32_clamped(
                &mut config.border_width,
                key,
                value.trim(),
                0,
                MAX_BORDER_WIDTH,
            ),
            "border_color" => match parse_rgba_color(value) {
                Some(color) => config.border_color = color,
                None => tracing::warn!(
                    "Invalid region_picker border_color = {value}; expected #RRGGBB or #RRGGBBAA, keeping previous value"
                ),
            },
            "size_label" => set_bool(&mut config.size_label, key, value),
        });
    }
}

#[cfg(test)]
#[path = "region_picker_tests.rs"]
mod tests;
