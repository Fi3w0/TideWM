use super::*;

fn assign(key: &str, value: &str) -> Entry {
    Entry::Assign(key.into(), value.into())
}

#[test]
fn defaults_match_the_screencast_picker() {
    let config = RegionPickerConfig::default();
    assert_eq!(config.dim, 0.55);
    assert_eq!(config.border_width, 2);
    assert_eq!(config.border_color[3], 1.0);
    assert!((config.border_color[0] - 0xed as f32 / 255.0).abs() < f32::EPSILON);
    assert!(config.size_label);
}

#[test]
fn block_sets_every_key() {
    let mut config = RegionPickerConfig::default();
    apply_region_picker_block(
        &mut config,
        &[
            assign("dim", "0.3"),
            assign("border_width", "4"),
            assign("border_color", "#ff000080"),
            assign("size_label", "false"),
        ],
    );
    assert_eq!(config.dim, 0.3);
    assert_eq!(config.border_width, 4);
    assert_eq!(config.border_color, [1.0, 0.0, 0.0, 128.0 / 255.0]);
    assert!(!config.size_label);
}

#[test]
fn out_of_range_values_clamp_and_bad_ones_keep_the_previous_value() {
    let mut config = RegionPickerConfig::default();
    apply_region_picker_block(
        &mut config,
        &[assign("dim", "3"), assign("border_width", "999")],
    );
    assert_eq!(config.dim, 1.0);
    assert_eq!(config.border_width, MAX_BORDER_WIDTH);
    apply_region_picker_block(
        &mut config,
        &[
            assign("dim", "NaN"),
            assign("border_width", "-5"),
            assign("border_color", "red"),
            assign("size_label", "maybe"),
        ],
    );
    assert_eq!(config.dim, 1.0);
    assert_eq!(config.border_width, 0);
    assert_eq!(
        config.border_color,
        RegionPickerConfig::default().border_color
    );
    assert!(config.size_label);
}
