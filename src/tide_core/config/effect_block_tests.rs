use super::*;

fn assign(key: &str, value: &str) -> waves::Entry {
    waves::Entry::Assign(key.into(), value.into())
}

fn foreign_entry() -> waves::Entry {
    waves::Entry::Block("x".into(), "".into(), vec![])
}

#[test]
fn snap_block_lowers_every_key_clamping_and_rejecting() {
    let mut snap = SnapConfig::default();
    apply_snap_block(
        &mut snap,
        &[
            assign("enabled", "false"),
            assign("preset", "halves"),
            assign("zones", "[left, bottom-right]"),
            assign("distance", "100"),
            assign("gap", "12"),
            assign("preview", "false"),
            assign("fullscreen", "false"),
            assign("preview_color", "112233"),
            assign("preview_opacity", "0.5"),
        ],
    );
    assert!(!snap.enabled);
    assert_eq!(snap.preset, crate::snap::SnapPreset::Halves);
    assert_eq!(
        snap.zones,
        Some(vec![
            crate::snap::SnapZone::Left,
            crate::snap::SnapZone::BottomRight
        ])
    );
    assert_eq!(snap.distance, 100);
    assert_eq!(snap.gap, Some(12));
    assert!(!snap.preview);
    assert!(!snap.fullscreen);
    assert_eq!(
        snap.preview_color,
        [17.0 / 255.0, 34.0 / 255.0, 51.0 / 255.0]
    );
    assert_eq!(snap.preview_opacity, 0.5);

    // Aliases and the preset spellings the arm accepts.
    let mut snap = SnapConfig::default();
    apply_snap_block(
        &mut snap,
        &[
            assign("preset", "windows"),
            assign("color", "445566"),
            assign("opacity", "0.75"),
        ],
    );
    assert_eq!(snap.preset, crate::snap::SnapPreset::Quarters);
    assert_eq!(
        snap.preview_color,
        [68.0 / 255.0, 85.0 / 255.0, 102.0 / 255.0]
    );
    assert_eq!(snap.preview_opacity, 0.75);
    apply_snap_block(&mut snap, &[assign("preset", " HALVES ")]);
    assert_eq!(snap.preset, crate::snap::SnapPreset::Halves);
    apply_snap_block(&mut snap, &[assign("preset", "quarters")]);
    assert_eq!(snap.preset, crate::snap::SnapPreset::Quarters);

    // Boundaries are clamped, not rejected.
    let mut snap = SnapConfig::default();
    apply_snap_block(
        &mut snap,
        &[
            assign("distance", "-1"),
            assign("gap", "300"),
            assign("preview_opacity", "1.5"),
        ],
    );
    assert_eq!(snap.distance, 0);
    assert_eq!(snap.gap, Some(256));
    assert_eq!(snap.preview_opacity, 1.0);
    apply_snap_block(
        &mut snap,
        &[
            assign("distance", "513"),
            assign("gap", "-5"),
            assign("preview_opacity", "-0.5"),
        ],
    );
    assert_eq!(snap.distance, 512);
    assert_eq!(snap.gap, Some(0));
    assert_eq!(snap.preview_opacity, 0.0);
    apply_snap_block(
        &mut snap,
        &[assign("distance", "512"), assign("gap", "256")],
    );
    assert_eq!(snap.distance, 512);
    assert_eq!(snap.gap, Some(256));

    // Every gap spelling that clears an existing override.
    for clear in ["workspace", "inherit", "  auto  "] {
        apply_snap_block(&mut snap, &[assign("gap", "12")]);
        assert_eq!(snap.gap, Some(12));
        apply_snap_block(&mut snap, &[assign("gap", clear)]);
        assert_eq!(snap.gap, None, "snap.gap = {clear:?} clears the override");
    }

    // Bad types, NaN and failed zone lists leave the field alone.
    let mut snap = SnapConfig::default();
    apply_snap_block(
        &mut snap,
        &[
            assign("enabled", "abc"),
            assign("preset", "middle"),
            assign("zones", "[left, middle]"),
            assign("distance", "abc"),
            assign("gap", "lots"),
            assign("preview_color", "nope"),
            assign("preview_opacity", "NaN"),
        ],
    );
    assert_eq!(snap, SnapConfig::default());
}

#[test]
fn snap_block_ignores_unknown_keys_bad_later_values_and_foreign_entries() {
    let mut snap = SnapConfig::default();
    apply_snap_block(
        &mut snap,
        &[
            assign("enabled", "false"),
            assign("bogus", "1"),
            foreign_entry(),
            assign("distance", "100"),
            assign("distance", "200"),
            assign("distance", "bad"),
            assign("preview", "false"),
        ],
    );
    assert!(!snap.enabled);
    assert_eq!(
        snap.distance, 200,
        "the last valid value wins and a later bad one does not undo it"
    );
    assert!(!snap.preview);
}

#[test]
fn vessels_block_lowers_every_key_clamping_and_rejecting() {
    let mut vessels = VesselsConfig::default();
    apply_connected_vessels_block(
        &mut vessels,
        &[
            assign("enabled", "false"),
            assign("falloff", "0.75"),
            assign("max_splits", "8"),
        ],
    );
    assert!(!vessels.enabled);
    assert_eq!(vessels.falloff, 0.75);
    assert_eq!(vessels.max_splits, 8);

    let mut vessels = VesselsConfig::default();
    apply_connected_vessels_block(
        &mut vessels,
        &[assign("damping", "0.25"), assign("depth", "1")],
    );
    assert_eq!(vessels.falloff, 0.25);
    assert_eq!(vessels.max_splits, 1);

    // Clamped or rejected exactly as the arm says.
    let default_max_splits = VesselsConfig::default().max_splits;
    let mut vessels = VesselsConfig::default();
    apply_connected_vessels_block(
        &mut vessels,
        &[assign("falloff", "1.5"), assign("max_splits", "0")],
    );
    assert_eq!(vessels.falloff, 1.0);
    assert_eq!(
        vessels.max_splits, default_max_splits,
        "0 is outside 1 to 8 and is rejected"
    );
    apply_connected_vessels_block(
        &mut vessels,
        &[assign("falloff", "-0.5"), assign("max_splits", "9")],
    );
    assert_eq!(vessels.falloff, 0.0);
    assert_eq!(vessels.max_splits, default_max_splits);

    let mut vessels = VesselsConfig::default();
    apply_connected_vessels_block(
        &mut vessels,
        &[
            assign("enabled", "maybe"),
            assign("falloff", "NaN"),
            assign("max_splits", "256"),
        ],
    );
    assert_eq!(vessels, VesselsConfig::default());
}

#[test]
fn vessels_block_ignores_unknown_keys_bad_later_values_and_foreign_entries() {
    let mut vessels = VesselsConfig::default();
    apply_connected_vessels_block(
        &mut vessels,
        &[
            assign("falloff", "0.25"),
            assign("bogus", "1"),
            foreign_entry(),
            assign("max_splits", "2"),
            assign("max_splits", "3"),
            assign("max_splits", "0"),
        ],
    );
    assert_eq!(vessels.falloff, 0.25);
    assert_eq!(vessels.max_splits, 3);
}

#[test]
fn sway_block_lowers_every_key_clamping_and_rejecting() {
    let mut sway = SwayConfig::default();
    apply_sway_block(
        &mut sway,
        &[
            assign("enabled", "true"),
            assign("response", "0.5"),
            assign("max_offset", "64"),
            assign("frequency", "5"),
            assign("damping", "10"),
        ],
    );
    assert!(sway.enabled);
    assert_eq!(sway.response, 0.5);
    assert_eq!(sway.max_offset, 64.0);
    assert_eq!(sway.frequency, 5.0);
    assert_eq!(sway.damping, 10.0);

    let mut sway = SwayConfig::default();
    apply_sway_block(
        &mut sway,
        &[
            assign("gain", "0.25"),
            assign("amplitude", "32"),
            assign("frequency", "2"),
            assign("damping", "4"),
        ],
    );
    assert_eq!(sway.response, 0.25);
    assert_eq!(sway.max_offset, 32.0);
    assert_eq!(sway.frequency, 2.0);
    assert_eq!(sway.damping, 4.0);

    // Boundaries clamp from both sides.
    let mut sway = SwayConfig::default();
    apply_sway_block(
        &mut sway,
        &[
            assign("response", "2"),
            assign("max_offset", "200"),
            assign("frequency", "20"),
            assign("damping", "30"),
        ],
    );
    assert_eq!(sway.response, 1.0);
    assert_eq!(sway.max_offset, 128.0);
    assert_eq!(sway.frequency, 10.0);
    assert_eq!(sway.damping, 20.0);
    apply_sway_block(
        &mut sway,
        &[
            assign("response", "-1"),
            assign("max_offset", "-1"),
            assign("frequency", "0"),
            assign("damping", "0"),
        ],
    );
    assert_eq!(sway.response, 0.0);
    assert_eq!(sway.max_offset, 0.0);
    assert_eq!(sway.frequency, 0.1);
    assert_eq!(sway.damping, 0.1);

    let mut sway = SwayConfig::default();
    apply_sway_block(
        &mut sway,
        &[
            assign("enabled", "maybe"),
            assign("response", "text"),
            assign("max_offset", "inf"),
            assign("frequency", "NaN"),
            assign("damping", "text"),
        ],
    );
    assert_eq!(sway, SwayConfig::default());
}

#[test]
fn sway_block_ignores_unknown_keys_bad_later_values_and_foreign_entries() {
    let mut sway = SwayConfig::default();
    apply_sway_block(
        &mut sway,
        &[
            assign("response", "0.25"),
            assign("bogus", "1"),
            foreign_entry(),
            assign("damping", "5"),
            assign("damping", "6"),
            assign("damping", "bad"),
        ],
    );
    assert_eq!(sway.response, 0.25);
    assert_eq!(sway.damping, 6.0);
}

#[test]
fn currents_block_lowers_every_key_clamping_and_rejecting() {
    let mut currents = CurrentsConfig::default();
    apply_currents_block(
        &mut currents,
        &[
            assign("enabled", "true"),
            assign("direction", "down"),
            assign("strength", "32"),
            assign("period", "20s"),
        ],
    );
    assert!(currents.enabled);
    assert_eq!(currents.direction_degrees, 90.0);
    assert_eq!(currents.strength, 32.0);
    assert_eq!(currents.period_ms, 20_000);

    // Every cardinal spelling, upper case and surrounding spaces included.
    for (value, degrees) in [
        ("right", 0.0),
        ("east", 0.0),
        ("down", 90.0),
        ("south", 90.0),
        ("left", 180.0),
        ("west", 180.0),
        ("up", 270.0),
        ("north", 270.0),
        ("  NORTH  ", 270.0),
        ("Up", 270.0),
        ("-45", 315.0),
        ("450", 90.0),
    ] {
        let mut currents = CurrentsConfig::default();
        apply_currents_block(&mut currents, &[assign("direction", value)]);
        assert_eq!(
            currents.direction_degrees, degrees,
            "currents.direction = {value}"
        );
    }

    // Boundaries are clamped, not rejected.
    let mut currents = CurrentsConfig::default();
    apply_currents_block(
        &mut currents,
        &[assign("strength", "100"), assign("period", "120s")],
    );
    assert_eq!(currents.strength, 64.0);
    assert_eq!(currents.period_ms, 120_000);
    apply_currents_block(
        &mut currents,
        &[assign("strength", "-1"), assign("period", "1s")],
    );
    assert_eq!(currents.strength, 0.0);
    assert_eq!(currents.period_ms, 1_000);

    // Out-of-range periods, bad types and NaN leave the field alone.
    let mut currents = CurrentsConfig::default();
    apply_currents_block(
        &mut currents,
        &[
            assign("enabled", "maybe"),
            assign("direction", "banana"),
            assign("strength", "NaN"),
            assign("period", "999ms"),
        ],
    );
    assert_eq!(currents, CurrentsConfig::default());
    apply_currents_block(&mut currents, &[assign("period", "121s")]);
    assert_eq!(currents.period_ms, CurrentsConfig::default().period_ms);
}

#[test]
fn currents_block_ignores_unknown_keys_bad_later_values_and_foreign_entries() {
    let mut currents = CurrentsConfig::default();
    apply_currents_block(
        &mut currents,
        &[
            assign("strength", "20"),
            assign("bogus", "1"),
            foreign_entry(),
            assign("direction", "left"),
            assign("direction", "south"),
            assign("direction", "banana"),
        ],
    );
    assert_eq!(currents.strength, 20.0);
    assert_eq!(currents.direction_degrees, 90.0);
}

#[test]
fn buoyancy_block_lowers_every_key_clamping_and_rejecting() {
    let mut buoyancy = BuoyancyConfig::default();
    apply_buoyancy_block(
        &mut buoyancy,
        &[
            assign("enabled", "true"),
            assign("default_weight", "0.8"),
            assign("max_sink", "32"),
            assign("settle", "1s"),
            assign("flow_reduction", "0.25"),
        ],
    );
    assert!(buoyancy.enabled);
    assert_eq!(buoyancy.default_weight, 0.8);
    assert_eq!(buoyancy.max_sink, 32.0);
    assert_eq!(buoyancy.settle_ms, 1_000);
    assert_eq!(buoyancy.flow_reduction, 0.25);

    // Boundaries are clamped on every float key.
    let mut buoyancy = BuoyancyConfig::default();
    apply_buoyancy_block(
        &mut buoyancy,
        &[
            assign("default_weight", "2"),
            assign("max_sink", "65"),
            assign("flow_reduction", "2"),
        ],
    );
    assert_eq!(buoyancy.default_weight, 1.0);
    assert_eq!(buoyancy.max_sink, 64.0);
    assert_eq!(buoyancy.flow_reduction, 1.0);
    apply_buoyancy_block(
        &mut buoyancy,
        &[
            assign("default_weight", "-1"),
            assign("max_sink", "-1"),
            assign("flow_reduction", "-1"),
        ],
    );
    assert_eq!(buoyancy.default_weight, 0.0);
    assert_eq!(buoyancy.max_sink, 0.0);
    assert_eq!(buoyancy.flow_reduction, 0.0);

    let mut buoyancy = BuoyancyConfig::default();
    apply_buoyancy_block(
        &mut buoyancy,
        &[
            assign("enabled", "maybe"),
            assign("default_weight", "NaN"),
            assign("max_sink", "inf"),
            assign("settle", "abc"),
            assign("flow_reduction", "text"),
        ],
    );
    assert_eq!(buoyancy, BuoyancyConfig::default());
    apply_buoyancy_block(&mut buoyancy, &[assign("settle", "5001ms")]);
    assert_eq!(
        buoyancy.settle_ms,
        BuoyancyConfig::default().settle_ms,
        "settle above 5s is rejected, not clamped"
    );
    apply_buoyancy_block(&mut buoyancy, &[assign("settle", "5s")]);
    assert_eq!(buoyancy.settle_ms, 5_000);
}

#[test]
fn buoyancy_block_ignores_unknown_keys_bad_later_values_and_foreign_entries() {
    let mut buoyancy = BuoyancyConfig::default();
    apply_buoyancy_block(
        &mut buoyancy,
        &[
            assign("default_weight", "0.5"),
            assign("bogus", "1"),
            foreign_entry(),
            assign("max_sink", "10"),
            assign("max_sink", "20"),
            assign("max_sink", "bad"),
        ],
    );
    assert_eq!(buoyancy.default_weight, 0.5);
    assert_eq!(buoyancy.max_sink, 20.0);
}

#[test]
fn swim_block_lowers_every_key_clamping_and_rejecting() {
    let mut swim = SwimConfig::default();
    apply_swim_block(
        &mut swim,
        &[
            assign("enabled", "true"),
            assign("neighbors", "3"),
            assign("response", "2"),
            assign("snap_duration_ms", "800"),
        ],
    );
    assert!(swim.enabled);
    assert_eq!(swim.neighbors, 3);
    assert_eq!(swim.response, 2.0);
    assert_eq!(swim.snap_duration_ms, 800);

    let mut swim = SwimConfig::default();
    apply_swim_block(
        &mut swim,
        &[
            assign("window", "4"),
            assign("gain", "4"),
            assign("snap_ms", "400"),
        ],
    );
    assert_eq!(swim.neighbors, 4);
    assert_eq!(swim.response, 4.0);
    assert_eq!(swim.snap_duration_ms, 400);

    // Boundaries clamp from both sides; neighbors is parsed as u8 first.
    let mut swim = SwimConfig::default();
    apply_swim_block(&mut swim, &[assign("neighbors", "0")]);
    assert_eq!(swim.neighbors, 1);
    apply_swim_block(&mut swim, &[assign("neighbors", "5")]);
    assert_eq!(swim.neighbors, 4);
    apply_swim_block(
        &mut swim,
        &[assign("response", "0"), assign("snap_duration_ms", "2001")],
    );
    assert_eq!(swim.response, 0.1);
    assert_eq!(
        swim.snap_duration_ms, 2_000,
        "duration is capped, not rejected"
    );
    apply_swim_block(&mut swim, &[assign("response", "5")]);
    assert_eq!(swim.response, 4.0);

    let mut swim = SwimConfig::default();
    apply_swim_block(
        &mut swim,
        &[
            assign("enabled", "maybe"),
            assign("neighbors", "256"),
            assign("response", "NaN"),
            assign("snap_ms", "abc"),
        ],
    );
    assert_eq!(swim, SwimConfig::default());
}

#[test]
fn swim_block_ignores_unknown_keys_bad_later_values_and_foreign_entries() {
    let mut swim = SwimConfig::default();
    apply_swim_block(
        &mut swim,
        &[
            assign("response", "2.5"),
            assign("bogus", "1"),
            foreign_entry(),
            assign("enabled", "true"),
            assign("enabled", "false"),
            assign("enabled", "maybe"),
        ],
    );
    assert_eq!(swim.response, 2.5);
    assert!(!swim.enabled);
}

// `border { animation_fps }`: `0` follows the refresh rate, `1` to `1000`
// caps it, anything else warns and keeps the default.

fn load(config: &str) -> (Config, Vec<String>) {
    let entries =
        crate::wave::evaluate(config, std::path::Path::new("test.wave")).expect("config evaluates");
    let ((config, _), warnings) = warnings::capture(|| Config::from_raw(lower_entries(&entries)));
    (config, warnings)
}

fn fps_warnings(warnings: &[String]) -> usize {
    warnings
        .iter()
        .filter(|warning| warning.contains("animation_fps"))
        .count()
}

#[test]
fn the_cap_defaults_to_sixty() {
    let (config, warnings) = load("border {\n animate = true\n}\n");
    assert_eq!(config.border.animation_fps, 60);
    assert_eq!(BorderConfig::default().animation_fps, 60);
    assert_eq!(fps_warnings(&warnings), 0, "{warnings:?}");
}

#[test]
fn zero_and_values_up_to_the_limit_are_accepted() {
    for (value, expected) in [("0", 0), ("1", 1), ("30", 30), ("144", 144), ("1000", 1000)] {
        let (config, warnings) = load(&format!("border {{\n animation_fps = {value}\n}}\n"));
        assert_eq!(config.border.animation_fps, expected, "{value}");
        assert_eq!(fps_warnings(&warnings), 0, "{value}: {warnings:?}");
    }
}

#[test]
fn bad_values_warn_and_keep_the_default() {
    for value in ["1001", "-5", "fast", "30.5", "99999999999"] {
        let (config, warnings) = load(&format!("border {{\n animation_fps = {value}\n}}\n"));
        assert_eq!(config.border.animation_fps, 60, "{value}");
        assert_eq!(fps_warnings(&warnings), 1, "{value}: {warnings:?}");
    }
}

#[test]
fn a_rule_can_override_the_cap_for_its_windows() {
    let entries = crate::wave::evaluate(
        "border {\n animation_fps = 30\n}\nrule {\n app_id = kitty\n border {\n animation_fps = 0\n }\n}\n",
        std::path::Path::new("test.wave"),
    )
    .expect("config evaluates");
    let (config, _) = Config::from_raw(lower_entries(&entries));
    assert_eq!(config.border.animation_fps, 30);
    let rule_border = config
        .window_rules
        .iter()
        .find_map(|rule| rule.border.as_ref())
        .expect("rule border");
    assert_eq!(rule_border.animation_fps, Some(0));
    assert_eq!(rule_border.apply_to(&config.border).animation_fps, 0);
}
