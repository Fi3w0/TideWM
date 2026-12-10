use super::*;

fn assign(key: &str, value: &str) -> Entry {
    Entry::Assign(key.into(), value.into())
}

#[test]
fn defaults_dim_the_misses_and_keep_a_margin() {
    let config = OceanOverviewConfig::default();
    assert_eq!(config.dim, 0.6);
    assert_eq!(config.padding, 64);
}

#[test]
fn block_sets_every_key() {
    let mut config = OceanOverviewConfig::default();
    apply_ocean_overview_block(
        &mut config,
        &[assign("dim", "0.8"), assign("padding", "20")],
    );
    assert_eq!((config.dim, config.padding), (0.8, 20));
}

#[test]
fn out_of_range_values_clamp_and_bad_ones_keep_the_previous_value() {
    let mut config = OceanOverviewConfig::default();
    apply_ocean_overview_block(
        &mut config,
        &[assign("dim", "7"), assign("padding", "99999")],
    );
    assert_eq!((config.dim, config.padding), (1.0, MAX_PADDING));
    apply_ocean_overview_block(
        &mut config,
        &[
            assign("dim", "NaN"),
            assign("padding", "-4"),
            assign("nope", "1"),
        ],
    );
    assert_eq!((config.dim, config.padding), (1.0, 0));
}
