use super::*;

use super::spatial::FloatPhysicsWaveConfig;

fn assign(key: &str, value: &str) -> waves::Entry {
    waves::Entry::Assign(key.into(), value.into())
}

fn block(keyword: &str, header: &str, body: Vec<waves::Entry>) -> waves::Entry {
    waves::Entry::Block(keyword.into(), header.into(), body)
}

#[test]
fn float_physics_block_lowers_every_key_clamping_and_rejecting() {
    let mut physics = FloatPhysicsConfig::default();
    apply_float_physics_block(
        &mut physics,
        &[
            assign("tier", "full"),
            assign("response", "0.5"),
            assign("max_offset", "64"),
            assign("frequency", "5"),
            assign("damping", "10"),
            assign("bob_ratio", "1.5"),
            assign("radius", "1024"),
            assign("falloff", "false"),
            assign("ambient_period_s", "10"),
            assign("restitution", "0.8"),
            assign("bounce_off_edges", "false"),
        ],
    );
    assert_eq!(physics.tier, FloatPhysicsTier::Full);
    assert_eq!(physics.response, 0.5);
    assert_eq!(physics.max_offset, 64.0);
    assert_eq!(physics.frequency, 5.0);
    assert_eq!(physics.damping, 10.0);
    assert_eq!(physics.bob_ratio, 1.5);
    assert_eq!(physics.radius, 1024.0);
    assert!(!physics.falloff);
    assert_eq!(physics.ambient_period_s, 10.0);
    assert_eq!(physics.restitution, 0.8);
    assert!(!physics.bounce_off_edges);

    // The tier is trimmed and lowercased before matching.
    let mut physics = FloatPhysicsConfig::default();
    apply_float_physics_block(&mut physics, &[assign("tier", " LIGHT ")]);
    assert_eq!(physics.tier, FloatPhysicsTier::Light);
    apply_float_physics_block(&mut physics, &[assign("tier", "off")]);
    assert_eq!(physics.tier, FloatPhysicsTier::Off);

    // Every float alias maps to the same field.
    let mut physics = FloatPhysicsConfig::default();
    apply_float_physics_block(
        &mut physics,
        &[
            assign("gain", "0.25"),
            assign("amplitude", "32"),
            assign("bounciness", "0.5"),
        ],
    );
    assert_eq!(physics.response, 0.25);
    assert_eq!(physics.max_offset, 32.0);
    assert_eq!(physics.restitution, 0.5);

    // Boundaries clamp from both sides.
    let mut physics = FloatPhysicsConfig::default();
    apply_float_physics_block(
        &mut physics,
        &[
            assign("response", "2"),
            assign("max_offset", "200"),
            assign("frequency", "20"),
            assign("damping", "30"),
            assign("bob_ratio", "3"),
            assign("radius", "4000"),
            assign("ambient_period_s", "100"),
            assign("restitution", "2"),
        ],
    );
    assert_eq!(physics.response, 1.0);
    assert_eq!(physics.max_offset, 128.0);
    assert_eq!(physics.frequency, 10.0);
    assert_eq!(physics.damping, 20.0);
    assert_eq!(physics.bob_ratio, 2.0);
    assert_eq!(physics.radius, 2048.0);
    assert_eq!(physics.ambient_period_s, 60.0);
    assert_eq!(physics.restitution, 1.0);
    apply_float_physics_block(
        &mut physics,
        &[
            assign("response", "-1"),
            assign("max_offset", "-1"),
            assign("frequency", "0"),
            assign("damping", "0"),
            assign("bob_ratio", "-1"),
            assign("radius", "-1"),
            assign("ambient_period_s", "0"),
            assign("restitution", "0"),
        ],
    );
    assert_eq!(physics.response, 0.0);
    assert_eq!(physics.max_offset, 0.0);
    assert_eq!(physics.frequency, 0.1);
    assert_eq!(physics.damping, 0.1);
    assert_eq!(physics.bob_ratio, 0.0);
    assert_eq!(physics.radius, 0.0);
    assert_eq!(physics.ambient_period_s, 0.5);
    assert_eq!(physics.restitution, 0.0);

    // Bad types, NaN and inf leave the defaults alone.
    let mut physics = FloatPhysicsConfig::default();
    apply_float_physics_block(
        &mut physics,
        &[
            assign("tier", "heavy"),
            assign("response", "NaN"),
            assign("max_offset", "inf"),
            assign("frequency", "text"),
            assign("damping", "NaN"),
            assign("bob_ratio", "inf"),
            assign("radius", "text"),
            assign("falloff", "maybe"),
            assign("ambient_period_s", "NaN"),
            assign("restitution", "inf"),
            assign("bounce_off_edges", "maybe"),
        ],
    );
    assert_eq!(physics, FloatPhysicsConfig::default());
}

#[test]
fn float_physics_wave_block_parses_nested_values_and_rejects_bad_ones() {
    let mut physics = FloatPhysicsConfig::default();
    apply_float_physics_block(
        &mut physics,
        &[block(
            "wave",
            "",
            vec![
                assign("enabled", "false"),
                assign("amplitude", "64"),
                assign("wavelength", "800"),
                assign("speed", "-120"),
            ],
        )],
    );
    assert!(!physics.wave.enabled);
    assert_eq!(physics.wave.amplitude, 64.0);
    assert_eq!(physics.wave.wavelength, 800.0);
    assert_eq!(physics.wave.speed, -120.0);

    // The speed range is signed; wavelength must be positive before its
    // own clamp applies.
    let mut physics = FloatPhysicsConfig::default();
    apply_float_physics_block(
        &mut physics,
        &[block(
            "wave",
            "",
            vec![
                assign("amplitude", "200"),
                assign("wavelength", "5"),
                assign("speed", "-3000"),
            ],
        )],
    );
    assert_eq!(physics.wave.amplitude, 128.0);
    assert_eq!(physics.wave.wavelength, 10.0);
    assert_eq!(physics.wave.speed, -2000.0);
    apply_float_physics_block(
        &mut physics,
        &[block(
            "wave",
            "",
            vec![
                assign("amplitude", "-1"),
                assign("wavelength", "5000"),
                assign("speed", "3000"),
            ],
        )],
    );
    assert_eq!(physics.wave.amplitude, 0.0);
    assert_eq!(physics.wave.wavelength, 4096.0);
    assert_eq!(physics.wave.speed, 2000.0);

    let mut physics = FloatPhysicsConfig::default();
    apply_float_physics_block(
        &mut physics,
        &[block(
            "wave",
            "",
            vec![
                assign("enabled", "maybe"),
                assign("amplitude", "NaN"),
                assign("wavelength", "0"),
                assign("speed", "inf"),
                assign("bogus", "1"),
            ],
        )],
    );
    assert_eq!(physics.wave, FloatPhysicsWaveConfig::default());
}

#[test]
fn float_physics_block_handles_block_headers_and_last_wins() {
    let mut physics = FloatPhysicsConfig::default();
    apply_float_physics_block(
        &mut physics,
        &[
            assign("response", "0.25"),
            block("wave", "ignored header", vec![assign("speed", "120")]),
            block("bow", "", vec![assign("amplitude", "99")]),
            assign("response", "0.5"),
            assign("response", "bad"),
        ],
    );
    assert_eq!(physics.response, 0.5);
    assert_eq!(
        physics.wave.speed, 120.0,
        "a wave block header is ignored, not a reason to skip the body"
    );
    assert_eq!(physics.wave.amplitude, 10.0);
}

#[test]
fn compass_block_lowers_colors_booleans_and_clamped_numbers() {
    let mut compass = CompassConfig::default();
    apply_compass_block(
        &mut compass,
        &[
            assign("enabled", "false"),
            assign("urgent_color", "#102030"),
            assign("deep_color", "405060"),
            assign("normal_color", "708090"),
            assign("max_distance", "500"),
            assign("size", "128"),
            assign("alpha", "0.5"),
            assign("show_urgent", "false"),
            assign("show_deep", "false"),
            assign("show_normal", "false"),
            assign("inset", "12"),
            assign("glow", "2"),
            assign("far_scale", "0.5"),
            assign("max_cues", "8"),
            assign("pulse", "0.25"),
            assign("pulse_speed", "2"),
            assign("labels", "app"),
            assign("label_color", "10203040"),
            assign("label_font", "\"fonts/a.ttf\""),
            assign("label_size", "16"),
        ],
    );
    assert!(!compass.enabled);
    assert_eq!(
        compass.urgent_color,
        [16.0 / 255.0, 32.0 / 255.0, 48.0 / 255.0]
    );
    assert_eq!(
        compass.deep_color,
        [64.0 / 255.0, 80.0 / 255.0, 96.0 / 255.0]
    );
    assert_eq!(
        compass.normal_color,
        Some([112.0 / 255.0, 128.0 / 255.0, 144.0 / 255.0])
    );
    assert_eq!(compass.max_distance, 500.0);
    assert_eq!(compass.size, 128.0);
    assert_eq!(compass.alpha, 0.5);
    assert!(!compass.show_urgent);
    assert!(!compass.show_deep);
    assert!(!compass.show_normal);
    assert_eq!(compass.inset, 12.0);
    assert_eq!(compass.glow, 2.0);
    assert_eq!(compass.far_scale, 0.5);
    assert_eq!(compass.max_cues, 8);
    assert_eq!(compass.pulse, 0.25);
    assert_eq!(compass.pulse_speed, 2.0);
    assert_eq!(compass.labels, crate::compass::CueLabels::App);
    assert_eq!(
        compass.label_color,
        [16.0 / 255.0, 32.0 / 255.0, 48.0 / 255.0, 64.0 / 255.0]
    );
    assert_eq!(compass.label_font.as_deref(), Some("fonts/a.ttf"));
    assert_eq!(compass.label_size, 16.0);

    // Aliases.
    let mut compass = CompassConfig::default();
    apply_compass_block(
        &mut compass,
        &[
            assign("urgent", "112233"),
            assign("deep", "445566"),
            assign("peak_alpha", "0.5"),
            assign("softness", "3"),
            assign("show_all", "false"),
            assign("font", "fonts/b.ttf"),
            assign("font_size", "20"),
        ],
    );
    assert_eq!(
        compass.urgent_color,
        [17.0 / 255.0, 34.0 / 255.0, 51.0 / 255.0]
    );
    assert_eq!(
        compass.deep_color,
        [68.0 / 255.0, 85.0 / 255.0, 102.0 / 255.0]
    );
    assert_eq!(compass.alpha, 0.5);
    assert_eq!(compass.glow, 3.0);
    assert!(!compass.show_normal);
    assert_eq!(compass.label_font.as_deref(), Some("fonts/b.ttf"));
    assert_eq!(compass.label_size, 20.0);

    // Boundaries clamp, and max_distance has an undocumented upper cap.
    let mut compass = CompassConfig::default();
    apply_compass_block(&mut compass, &[assign("size", "1")]);
    assert_eq!(compass.size, 8.0, "size below 8 clamps to 8");
    apply_compass_block(
        &mut compass,
        &[
            assign("size", "2000"),
            assign("inset", "1000"),
            assign("glow", "0"),
            assign("far_scale", "0"),
            assign("pulse", "2"),
            assign("pulse_speed", "100"),
            assign("max_cues", "0"),
            assign("label_size", "1"),
        ],
    );
    assert_eq!(compass.size, 1024.0, "size above 1024 clamps to 1024");
    assert_eq!(compass.inset, 512.0);
    assert_eq!(compass.glow, 0.1);
    assert_eq!(compass.far_scale, 0.1);
    assert_eq!(compass.pulse, 1.0);
    assert_eq!(compass.pulse_speed, 10.0);
    assert_eq!(compass.max_cues, 1);
    assert_eq!(compass.label_size, 4.0);
    apply_compass_block(&mut compass, &[assign("max_cues", "100")]);
    assert_eq!(compass.max_cues, 64);
    apply_compass_block(&mut compass, &[assign("max_distance", "100000")]);
    assert_eq!(compass.max_distance, 50_000.0);
}

#[test]
fn compass_block_parses_every_shape_and_label_spelling() {
    for (value, shape) in [
        ("circle", crate::compass::CompassShape::Circle),
        ("glow", crate::compass::CompassShape::Circle),
        ("blob", crate::compass::CompassShape::Circle),
        ("arrow", crate::compass::CompassShape::Arrow),
        ("triangle", crate::compass::CompassShape::Arrow),
        ("chevron", crate::compass::CompassShape::Chevron),
        ("wedge", crate::compass::CompassShape::Chevron),
        ("ring", crate::compass::CompassShape::Ring),
        ("diamond", crate::compass::CompassShape::Diamond),
        ("  DIAMOND  ", crate::compass::CompassShape::Diamond),
    ] {
        let mut compass = CompassConfig::default();
        apply_compass_block(&mut compass, &[assign("shape", value)]);
        assert_eq!(compass.shape, shape, "compass.shape = {value}");
    }

    for (value, labels) in [
        ("off", crate::compass::CueLabels::Off),
        ("none", crate::compass::CueLabels::Off),
        ("false", crate::compass::CueLabels::Off),
        ("app", crate::compass::CueLabels::App),
        ("app_id", crate::compass::CueLabels::App),
        ("class", crate::compass::CueLabels::App),
        ("title", crate::compass::CueLabels::Title),
        ("true", crate::compass::CueLabels::Title),
        ("  TITLE  ", crate::compass::CueLabels::Title),
    ] {
        let mut compass = CompassConfig::default();
        apply_compass_block(&mut compass, &[assign("labels", value)]);
        assert_eq!(compass.labels, labels, "compass.labels = {value}");
    }
}

#[test]
fn compass_block_ignores_unknown_keys_and_bad_values() {
    let mut compass = CompassConfig::default();
    apply_compass_block(
        &mut compass,
        &[
            assign("enabled", "maybe"),
            assign("urgent_color", "fff"),
            assign("deep_color", "zzzzzz"),
            assign("normal_color", "#123"),
            assign("max_distance", "0"),
            assign("size", "-1"),
            assign("alpha", "NaN"),
            assign("shape", "star"),
            assign("show_urgent", "maybe"),
            assign("inset", "inf"),
            assign("glow", "NaN"),
            assign("far_scale", "text"),
            assign("max_cues", "many"),
            assign("pulse", "NaN"),
            assign("pulse_speed", "-1"),
            assign("labels", "both"),
            assign("label_color", "1122334"),
            assign("label_size", "NaN"),
            assign("bogus", "1"),
        ],
    );
    let defaults = CompassConfig::default();
    assert_eq!(compass.enabled, defaults.enabled);
    assert_eq!(compass.urgent_color, defaults.urgent_color);
    assert_eq!(compass.deep_color, defaults.deep_color);
    assert_eq!(compass.normal_color, defaults.normal_color);
    assert_eq!(compass.max_distance, defaults.max_distance);
    assert_eq!(compass.size, defaults.size);
    assert_eq!(compass.alpha, defaults.alpha);
    assert_eq!(compass.shape, defaults.shape);
    assert_eq!(compass.show_urgent, defaults.show_urgent);
    assert_eq!(compass.inset, defaults.inset);
    assert_eq!(compass.glow, defaults.glow);
    assert_eq!(compass.far_scale, defaults.far_scale);
    assert_eq!(compass.max_cues, defaults.max_cues);
    assert_eq!(compass.pulse, defaults.pulse);
    assert_eq!(
        compass.pulse_speed, 0.05,
        "a negative pulse_speed clamps to the 0.05 floor instead of being rejected"
    );
    assert_eq!(compass.labels, defaults.labels);
    assert_eq!(compass.label_color, defaults.label_color);
    assert_eq!(compass.label_size, defaults.label_size);
}

#[test]
fn minimap_block_lowers_every_key_clamping_and_rejecting() {
    let mut minimap = MinimapConfig::default();
    apply_minimap_block(
        &mut minimap,
        &[
            assign("enabled", "false"),
            assign("preset", "glass"),
            assign("background_color", "102030"),
            assign("window_color", "405060"),
            assign("accent_color", "708090"),
            assign("background_top", "112233"),
            assign("background_bottom", "445566"),
            assign("window_border_color", "778899"),
            assign("viewport_color", "aabbcc"),
            assign("glow_color", "ddeeff"),
            assign("background_opacity", "0.25"),
            assign("window_opacity", "0.5"),
            assign("glow_opacity", "0.75"),
            assign("radius", "12"),
            assign("glow_spread", "8"),
            assign("show_titles", "false"),
            assign("show_output_names", "false"),
            assign("font", "\"fonts/c.ttf\""),
            assign("font_size", "16"),
            assign("title_color", "10203040"),
            assign("size", "0.5"),
            assign("position", "top-right"),
            assign("margin", "40"),
            assign("panel_radius", "10"),
            assign("cursor_color", "50607080"),
            assign("cursor_size", "32"),
            assign("cursor_shape", "ring"),
        ],
    );
    assert!(!minimap.enabled);
    assert_eq!(minimap.preset, crate::minimap::MinimapPreset::Glass);
    assert_eq!(
        minimap.background_color,
        Some([16.0 / 255.0, 32.0 / 255.0, 48.0 / 255.0])
    );
    assert_eq!(
        minimap.window_color,
        Some([64.0 / 255.0, 80.0 / 255.0, 96.0 / 255.0])
    );
    assert_eq!(
        minimap.accent_color,
        Some([112.0 / 255.0, 128.0 / 255.0, 144.0 / 255.0])
    );
    assert_eq!(
        minimap.background_top,
        Some([17.0 / 255.0, 34.0 / 255.0, 51.0 / 255.0])
    );
    assert_eq!(
        minimap.background_bottom,
        Some([68.0 / 255.0, 85.0 / 255.0, 102.0 / 255.0])
    );
    assert_eq!(
        minimap.window_border_color,
        Some([119.0 / 255.0, 136.0 / 255.0, 153.0 / 255.0])
    );
    assert_eq!(
        minimap.viewport_color,
        Some([170.0 / 255.0, 187.0 / 255.0, 204.0 / 255.0])
    );
    assert_eq!(
        minimap.glow_color,
        Some([221.0 / 255.0, 238.0 / 255.0, 255.0 / 255.0])
    );
    assert_eq!(minimap.background_opacity, Some(0.25));
    assert_eq!(minimap.window_opacity, Some(0.5));
    assert_eq!(minimap.glow_opacity, Some(0.75));
    assert_eq!(minimap.radius, Some(12.0));
    assert_eq!(minimap.glow_spread, Some(8.0));
    assert!(!minimap.show_titles);
    assert!(!minimap.show_output_names);
    assert_eq!(minimap.font.as_deref(), Some("fonts/c.ttf"));
    assert_eq!(minimap.font_size, 16.0);
    assert_eq!(
        minimap.title_color,
        [16.0 / 255.0, 32.0 / 255.0, 48.0 / 255.0, 64.0 / 255.0]
    );
    assert_eq!(minimap.size, 0.5);
    assert_eq!(minimap.position, crate::minimap::MinimapPosition::TopRight);
    assert_eq!(minimap.margin, 40.0);
    assert_eq!(minimap.panel_radius, Some(10.0));
    assert_eq!(
        minimap.cursor_color,
        Some([80.0 / 255.0, 96.0 / 255.0, 112.0 / 255.0, 128.0 / 255.0])
    );
    assert_eq!(minimap.cursor_size, 32.0);
    assert_eq!(minimap.cursor_shape, crate::minimap::CursorShape::Ring);

    // Aliases and clamped boundaries.
    let mut minimap = MinimapConfig::default();
    apply_minimap_block(
        &mut minimap,
        &[
            assign("background", "111111"),
            assign("window", "222222"),
            assign("accent", "333333"),
            assign("titles", "false"),
            assign("text_color", "444444"),
            assign("cursor", "dot"),
            assign("size", "0.01"),
            assign("margin", "1000"),
            assign("font_size", "1000"),
            assign("cursor_size", "1000"),
            assign("radius", "100"),
            assign("glow_spread", "100"),
            assign("panel_radius", "1000"),
            assign("background_opacity", "2"),
            assign("window_opacity", "-1"),
            assign("glow_opacity", "NaN"),
        ],
    );
    assert_eq!(minimap.background_color, Some([17.0 / 255.0; 3]));
    assert_eq!(minimap.window_color, Some([34.0 / 255.0; 3]));
    assert_eq!(minimap.accent_color, Some([51.0 / 255.0; 3]));
    assert!(!minimap.show_titles);
    assert_eq!(
        minimap.title_color,
        [68.0 / 255.0, 68.0 / 255.0, 68.0 / 255.0, 1.0]
    );
    assert_eq!(minimap.cursor_shape, crate::minimap::CursorShape::Dot);
    assert_eq!(minimap.size, 0.15);
    assert_eq!(minimap.margin, 512.0);
    assert_eq!(minimap.font_size, 96.0);
    assert_eq!(minimap.cursor_size, 128.0);
    assert_eq!(minimap.radius, Some(64.0));
    assert_eq!(minimap.glow_spread, Some(64.0));
    assert_eq!(minimap.panel_radius, Some(128.0));
    assert_eq!(minimap.background_opacity, Some(1.0));
    assert_eq!(minimap.window_opacity, Some(0.0));
    assert_eq!(
        minimap.glow_opacity, None,
        "a NaN opacity is rejected, leaving the None default"
    );
}

#[test]
fn minimap_block_parses_the_key_chord_presets_positions_and_cursor_shapes() {
    let mut minimap = MinimapConfig::default();
    let (mods, keysym) = parse_simple_chord("Ctrl+M").expect("parse_simple_chord(Ctrl+M)");
    apply_minimap_block(&mut minimap, &[assign("key", "Ctrl+M")]);
    assert_eq!(minimap.mods, mods);
    assert_eq!(minimap.keysym, keysym);

    apply_minimap_block(&mut minimap, &[assign("key", "not a chord")]);
    assert_eq!(minimap.mods, mods, "a bad chord leaves the previous chord");
    assert_eq!(minimap.keysym, keysym);

    for (value, preset) in [
        ("plain", crate::minimap::MinimapPreset::Plain),
        ("schematic", crate::minimap::MinimapPreset::Plain),
        ("flat", crate::minimap::MinimapPreset::Plain),
        (
            "bioluminescent",
            crate::minimap::MinimapPreset::Bioluminescent,
        ),
        ("glow", crate::minimap::MinimapPreset::Bioluminescent),
        ("reef", crate::minimap::MinimapPreset::Bioluminescent),
        ("glass", crate::minimap::MinimapPreset::Glass),
        ("frost", crate::minimap::MinimapPreset::Glass),
        ("frosted", crate::minimap::MinimapPreset::Glass),
    ] {
        let mut minimap = MinimapConfig::default();
        apply_minimap_block(&mut minimap, &[assign("preset", value)]);
        assert_eq!(minimap.preset, preset, "minimap.preset = {value}");
    }

    for (value, position) in [
        ("center", crate::minimap::MinimapPosition::Center),
        ("centre", crate::minimap::MinimapPosition::Center),
        ("top", crate::minimap::MinimapPosition::Top),
        ("bottom", crate::minimap::MinimapPosition::Bottom),
        ("left", crate::minimap::MinimapPosition::Left),
        ("right", crate::minimap::MinimapPosition::Right),
        ("top-left", crate::minimap::MinimapPosition::TopLeft),
        ("top_left", crate::minimap::MinimapPosition::TopLeft),
        ("top-right", crate::minimap::MinimapPosition::TopRight),
        ("bottom-left", crate::minimap::MinimapPosition::BottomLeft),
        ("bottom-right", crate::minimap::MinimapPosition::BottomRight),
    ] {
        let mut minimap = MinimapConfig::default();
        apply_minimap_block(&mut minimap, &[assign("position", value)]);
        assert_eq!(minimap.position, position, "minimap.position = {value}");
    }

    for (value, shape) in [
        ("crosshair", crate::minimap::CursorShape::Crosshair),
        ("cross", crate::minimap::CursorShape::Crosshair),
        ("ring", crate::minimap::CursorShape::Ring),
        ("circle", crate::minimap::CursorShape::Ring),
        ("dot", crate::minimap::CursorShape::Dot),
        ("none", crate::minimap::CursorShape::None),
        ("off", crate::minimap::CursorShape::None),
    ] {
        let mut minimap = MinimapConfig::default();
        apply_minimap_block(&mut minimap, &[assign("cursor_shape", value)]);
        assert_eq!(
            minimap.cursor_shape, shape,
            "minimap.cursor_shape = {value}"
        );
    }
}

#[test]
fn minimap_block_ignores_unknown_keys_and_bad_values() {
    let mut minimap = MinimapConfig::default();
    apply_minimap_block(
        &mut minimap,
        &[
            assign("enabled", "maybe"),
            assign("preset", "neon"),
            assign("background_color", "#123"),
            assign("window_color", "zzzzzz"),
            assign("accent_color", ""),
            assign("background_opacity", "NaN"),
            assign("radius", "inf"),
            assign("show_titles", "maybe"),
            assign("title_color", "12345"),
            assign("position", "middle"),
            assign("margin", "NaN"),
            assign("cursor_color", "1122334"),
            assign("cursor_shape", "star"),
            assign("bogus", "1"),
        ],
    );
    assert_eq!(minimap, MinimapConfig::default());
}

#[test]
fn depth_block_parses_after_wake_look_color_and_image() {
    let mut depth = DepthConfig::default();
    apply_depth_block(
        &mut depth,
        &[
            assign("enabled", "true"),
            assign("after", "10m"),
            assign("wake", "hover"),
            assign("look", "last_frame"),
            assign("color", "112233"),
            assign("image", "pictures/depth.png"),
            assign("fit", "contain"),
        ],
    );
    assert!(depth.enabled);
    assert_eq!(depth.sink_after_ms, 600_000);
    assert_eq!(depth.wake, DepthWake::Hover);
    assert_eq!(depth.look, Some(DepthLook::LastFrame));
    assert_eq!(
        depth.color,
        Some([17.0 / 255.0, 34.0 / 255.0, 51.0 / 255.0])
    );
    assert_eq!(
        depth.background.as_deref(),
        Some(std::path::Path::new("pictures/depth.png"))
    );
    assert_eq!(depth.background_fit, DepthBackgroundFit::Contain);

    let mut depth = DepthConfig::default();
    apply_depth_block(&mut depth, &[assign("sink_after_ms", "0")]);
    assert_eq!(depth.sink_after_ms, 0);
    apply_depth_block(&mut depth, &[assign("delay_ms", "1s")]);
    assert_eq!(depth.sink_after_ms, 1_000);

    // Clearing color and background works on already-set values.
    apply_depth_block(
        &mut depth,
        &[
            assign("color", "112233"),
            assign("image", "pictures/depth.png"),
        ],
    );
    assert!(depth.color.is_some());
    assert!(depth.background.is_some());
    apply_depth_block(
        &mut depth,
        &[assign("color", "none"), assign("background", "none")],
    );
    assert_eq!(depth.color, None);
    assert_eq!(depth.background, None);

    // after = 0 is accepted by the including-zero parser.
    let mut depth = DepthConfig::default();
    apply_depth_block(&mut depth, &[assign("after", "0")]);
    assert_eq!(depth.sink_after_ms, 0);

    // Every accepted look spelling.
    for (value, look) in [
        ("dim", DepthLook::Dim),
        ("desaturate", DepthLook::Desaturate),
        ("grey", DepthLook::Desaturate),
        ("gray", DepthLook::Desaturate),
        ("last-frame", DepthLook::LastFrame),
        ("lastframe", DepthLook::LastFrame),
        ("color", DepthLook::Color),
        ("colour", DepthLook::Color),
        ("image", DepthLook::Image),
        ("  IMAGE  ", DepthLook::Image),
    ] {
        let mut depth = DepthConfig::default();
        apply_depth_block(&mut depth, &[assign("look", value)]);
        assert_eq!(depth.look, Some(look), "depth.look = {value}");
    }
}

#[test]
fn depth_block_rejects_out_of_range_and_bad_values() {
    let mut depth = DepthConfig::default();
    apply_depth_block(
        &mut depth,
        &[
            assign("after", "-1"),
            assign("wake", "Hover"),
            assign("look", "banana"),
            assign("color", "banana"),
            assign("fit", "Cover"),
        ],
    );
    assert_eq!(depth, DepthConfig::default());

    let mut depth = DepthConfig::default();
    apply_depth_block(&mut depth, &[assign("after", "1441m")]);
    assert_eq!(
        depth.sink_after_ms, 30_000,
        "a value above 1440m is rejected, not clamped"
    );
    apply_depth_block(&mut depth, &[assign("after", "1440m")]);
    assert_eq!(depth.sink_after_ms, 86_400_000);

    // A bad color or fit after a good one leaves the good one in place.
    let mut depth = DepthConfig::default();
    apply_depth_block(&mut depth, &[assign("color", "112233")]);
    apply_depth_block(&mut depth, &[assign("color", "banana")]);
    assert_eq!(
        depth.color,
        Some([17.0 / 255.0, 34.0 / 255.0, 51.0 / 255.0])
    );
    apply_depth_block(&mut depth, &[assign("fit", "contain")]);
    apply_depth_block(&mut depth, &[assign("fit", "Cover")]);
    assert_eq!(depth.background_fit, DepthBackgroundFit::Contain);
}

#[test]
fn depth_block_ignores_retired_and_unknown_keys() {
    let mut depth = DepthConfig::default();
    apply_depth_block(
        &mut depth,
        &[
            assign("show_title", "true"),
            assign("tier_interval_ms", "1000"),
            assign("interval_ms", "1000"),
            assign("max_tier", "3"),
            assign("tiers", "3"),
            assign("tier_one_alpha", "0.5"),
            assign("live_alpha", "0.5"),
            assign("cool_color", "112233"),
            assign("cool_alpha", "0.5"),
            assign("schematic_alpha", "0.5"),
            assign("border_color", "112233"),
            assign("urgent_color", "112233"),
            assign("urgent_alpha", "0.5"),
            assign("bogus", "1"),
            block("x", "", vec![]),
        ],
    );
    assert_eq!(depth, DepthConfig::default());
}

#[test]
fn classic_depth_block_parses_every_key_and_clamps_alpha() {
    let mut classic = ClassicDepthConfig::default();
    apply_classic_depth_block(
        &mut classic,
        &[
            assign("enabled", "true"),
            assign("animation", "false"),
            assign("animation_duration_ms", "300"),
            assign("wave_color", "112233"),
            assign("wave_alpha", "0.5"),
        ],
    );
    assert!(classic.enabled);
    assert!(!classic.animation);
    assert_eq!(classic.animation_duration_ms, 300);
    assert_eq!(
        classic.wave_color,
        [17.0 / 255.0, 34.0 / 255.0, 51.0 / 255.0]
    );
    assert_eq!(classic.wave_alpha, 0.5);

    let mut classic = ClassicDepthConfig::default();
    apply_classic_depth_block(
        &mut classic,
        &[
            assign("animate", "false"),
            assign("color", "445566"),
            assign("alpha", "2"),
        ],
    );
    assert!(!classic.animation);
    assert_eq!(
        classic.wave_color,
        [68.0 / 255.0, 85.0 / 255.0, 102.0 / 255.0]
    );
    assert_eq!(classic.wave_alpha, 1.0);

    let mut classic = ClassicDepthConfig::default();
    apply_classic_depth_block(
        &mut classic,
        &[
            assign("enabled", "maybe"),
            assign("animate", "maybe"),
            assign("animation_duration_ms", "3001"),
            assign("wave_color", "nope"),
            assign("wave_alpha", "NaN"),
            assign("bogus", "1"),
        ],
    );
    assert!(!classic.enabled);
    assert!(classic.animation);
    assert_eq!(classic.animation_duration_ms, 420);
    assert_eq!(classic.wave_color, ClassicDepthConfig::default().wave_color);
    assert_eq!(classic.wave_alpha, 0.72);

    let mut classic = ClassicDepthConfig::default();
    apply_classic_depth_block(&mut classic, &[assign("animation_duration_ms", "3000")]);
    assert_eq!(classic.animation_duration_ms, 3_000);
    apply_classic_depth_block(&mut classic, &[assign("animation_duration_ms", "3001")]);
    assert_eq!(classic.animation_duration_ms, 3_000);
}

#[test]
fn ocean_block_lowers_every_top_level_key_clamping_and_rejecting() {
    let mut ocean = OceanConfig::default();
    apply_ocean_block(
        &mut ocean,
        &[
            assign("shared_canvas", "true"),
            assign("freeform_windows", "false"),
            assign("placement", "reef"),
            assign("smart_tiling", "false"),
            assign("smart_tiling_preserve_size", "false"),
            assign("canvas_pan_button", "middle"),
            assign("canvas_pan_requires_modifier", "true"),
            assign("camera_step", "720"),
            assign("depth_enabled", "false"),
            assign("zoom_enabled", "false"),
            assign("modifier_zoom", "false"),
            assign("min_zoom", "0.5"),
            assign("max_zoom", "3.0"),
            assign("zoom_step", "1.5"),
            assign("camera_animation_ms", "100"),
            assign("camera_sway", "8"),
            assign("canvas_guides", "false"),
            assign("canvas_grid_size", "480"),
            assign("canvas_grid_alpha", "0.5"),
            assign("canvas_marker", "false"),
            assign("canvas_marker_fade_ms", "1000"),
        ],
    );
    assert!(ocean.shared_canvas);
    assert!(!ocean.freeform_windows);
    assert!(!ocean.places_beside());
    assert!(!ocean.smart_tiling);
    assert!(!ocean.smart_tiling_preserve_size);
    assert_eq!(ocean.canvas_pan_button, OceanPanButton::Middle);
    assert!(ocean.canvas_pan_requires_modifier);
    assert_eq!(ocean.camera_step, 720);
    assert!(!ocean.depth_enabled);
    assert!(!ocean.zoom_enabled);
    assert!(!ocean.modifier_zoom);
    assert_eq!(ocean.min_zoom, 0.5);
    assert_eq!(ocean.max_zoom, 3.0);
    assert_eq!(ocean.zoom_step, 1.5);
    assert_eq!(ocean.camera_animation_ms, 100);
    assert_eq!(ocean.camera_sway, 8.0);
    assert!(!ocean.canvas_guides);
    assert_eq!(ocean.canvas_grid_size, 480);
    assert_eq!(ocean.canvas_grid_alpha, 0.5);
    assert!(!ocean.canvas_marker);
    assert_eq!(ocean.canvas_marker_fade_ms, 1_000);

    // Button spellings and aliases.
    for (value, button) in [
        ("none", OceanPanButton::Disabled),
        ("disabled", OceanPanButton::Disabled),
        ("off", OceanPanButton::Disabled),
        ("left", OceanPanButton::Left),
        ("primary", OceanPanButton::Left),
        ("middle", OceanPanButton::Middle),
        ("right", OceanPanButton::Right),
        ("secondary", OceanPanButton::Right),
        ("  RIGHT  ", OceanPanButton::Right),
    ] {
        let mut ocean = OceanConfig::default();
        apply_ocean_block(&mut ocean, &[assign("canvas_pan_button", value)]);
        assert_eq!(
            ocean.canvas_pan_button, button,
            "canvas_pan_button = {value}"
        );
    }

    // Boundary values.
    let mut ocean = OceanConfig::default();
    apply_ocean_block(
        &mut ocean,
        &[
            assign("camera_step", "8192"),
            assign("canvas_grid_size", "32"),
            assign("camera_animation_ms", "5000"),
            assign("canvas_marker_fade_ms", "30000"),
            assign("camera_sway", "256"),
            assign("canvas_grid_alpha", "1"),
            assign("min_zoom", "0.05"),
            assign("max_zoom", "8"),
            assign("zoom_step", "3"),
        ],
    );
    assert_eq!(ocean.camera_step, 8192);
    assert_eq!(ocean.canvas_grid_size, 32);
    assert_eq!(ocean.camera_animation_ms, 5_000);
    assert_eq!(ocean.canvas_marker_fade_ms, 30_000);
    assert_eq!(ocean.camera_sway, 256.0);
    assert_eq!(ocean.canvas_grid_alpha, 1.0);
    assert_eq!(ocean.min_zoom, 0.05);
    assert_eq!(ocean.max_zoom, 8.0);
    assert_eq!(ocean.zoom_step, 3.0);

    let mut ocean = OceanConfig::default();
    apply_ocean_block(
        &mut ocean,
        &[
            assign("shared_canvas", "maybe"),
            assign("canvas_pan_button", "thumb"),
            assign("camera_step", "31"),
            assign("min_zoom", "0.04"),
            assign("max_zoom", "8.1"),
            assign("zoom_step", "1.0"),
            assign("camera_animation_ms", "5001"),
            assign("camera_sway", "NaN"),
            assign("canvas_grid_size", "8193"),
            assign("canvas_grid_alpha", "NaN"),
            assign("canvas_marker_fade_ms", "30001"),
            assign("bogus", "1"),
        ],
    );
    // Zoom limits are clamped into the hard 0.05..8 range; everything else
    // out of range is rejected and keeps its default.
    assert_eq!(
        ocean,
        OceanConfig {
            min_zoom: 0.05,
            max_zoom: 8.0,
            ..OceanConfig::default()
        }
    );
}

#[test]
fn ocean_block_swaps_an_inverted_zoom_range() {
    let mut ocean = OceanConfig::default();
    apply_ocean_block(
        &mut ocean,
        &[assign("max_zoom", "0.5"), assign("min_zoom", "3")],
    );
    assert_eq!(ocean.min_zoom, 0.5);
    assert_eq!(ocean.max_zoom, 3.0);
}

#[test]
fn ocean_reef_blocks_parse_and_last_duplicate_wins() {
    let mut ocean = OceanConfig::default();
    apply_ocean_block(
        &mut ocean,
        &[
            block(
                "reef",
                "left",
                vec![
                    assign("x", "-100"),
                    assign("y", "50"),
                    assign("width", "800"),
                    assign("height", "600"),
                ],
            ),
            block("reef", "bare", vec![assign("x", "10")]),
            block("reef", "my reef", vec![]),
        ],
    );
    assert_eq!(ocean.reefs.len(), 3);
    let left = &ocean.reefs[0];
    assert_eq!(left.name, "left");
    assert_eq!((left.x, left.y), (-100, 50));
    assert_eq!((left.width, left.height), (Some(800), Some(600)));
    let bare = &ocean.reefs[1];
    assert_eq!(bare.name, "bare");
    assert_eq!(bare.x, 10);
    assert_eq!((bare.width, bare.height), (None, None));
    assert_eq!(ocean.reefs[2].name, "my reef");

    // A duplicate name replaces the earlier reef in place.
    let mut ocean = OceanConfig::default();
    apply_ocean_block(
        &mut ocean,
        &[
            block("reef", "main", vec![assign("width", "100")]),
            block("reef", "main", vec![assign("width", "200")]),
        ],
    );
    assert_eq!(ocean.reefs.len(), 1);
    assert_eq!(ocean.reefs[0].name, "main");
    assert_eq!(ocean.reefs[0].width, Some(200));
}

#[test]
fn ocean_reef_blocks_reject_bad_values_and_names() {
    let mut ocean = OceanConfig::default();
    apply_ocean_block(
        &mut ocean,
        &[
            block("reef", "", vec![assign("width", "100")]),
            block(
                "reef",
                "bad",
                vec![
                    assign("x", "abc"),
                    assign("width", "0"),
                    assign("height", "-5"),
                    assign("bogus", "1"),
                    block("x", "", vec![]),
                ],
            ),
        ],
    );
    assert_eq!(ocean.reefs.len(), 1, "a nameless reef is skipped");
    let bad = &ocean.reefs[0];
    assert_eq!(bad.name, "bad");
    assert_eq!(bad.x, 0);
    assert_eq!(bad.width, None);
    assert_eq!(bad.height, None);
}

#[test]
fn ocean_bookmark_blocks_parse_and_reject_non_finite_coordinates() {
    let mut ocean = OceanConfig::default();
    apply_ocean_block(
        &mut ocean,
        &[
            block(
                "bookmark",
                "home",
                vec![assign("x", "10.5"), assign("y", "-3.25")],
            ),
            block("bookmark", "", vec![assign("x", "1")]),
            block(
                "bookmark",
                "bad",
                vec![
                    assign("x", "NaN"),
                    assign("y", "inf"),
                    assign("bogus", "1"),
                    block("x", "", vec![]),
                ],
            ),
        ],
    );
    assert_eq!(ocean.bookmarks.len(), 2);
    let home = &ocean.bookmarks[0];
    assert_eq!(home.name, "home");
    assert_eq!((home.x, home.y), (10.5, -3.25));
    assert_eq!((ocean.bookmarks[1].x, ocean.bookmarks[1].y), (0.0, 0.0));

    // Last duplicate wins.
    let mut ocean = OceanConfig::default();
    apply_ocean_block(
        &mut ocean,
        &[
            block("bookmark", "home", vec![assign("x", "1")]),
            block("bookmark", "home", vec![assign("x", "2")]),
        ],
    );
    assert_eq!(ocean.bookmarks.len(), 1);
    assert_eq!(ocean.bookmarks[0].x, 2.0);
}

#[test]
fn scroll_block_lowers_the_remaining_keys_and_rejects_bad_values() {
    let mut scroll = crate::scroll::ScrollConfig::default();
    apply_scroll_block(
        &mut scroll,
        &[
            assign("float_anchor", "strip"),
            assign("float_rescue", "false"),
            assign("pages", "true"),
            assign("center_focused", "true"),
            assign("workspaces", "sections"),
            assign("orientation", "vertical"),
            assign("tile_proportion", "0.1"),
            assign("gesture_distance", "600"),
            assign("stack_height", "1.0"),
            assign("stack_min_height", "0.1"),
            assign("workspace_scroll_duration", "1ms"),
            assign("preset_heights", "[1.0, 0.1]"),
        ],
    );
    assert_eq!(scroll.float_anchor, crate::scroll::FloatAnchor::Strip);
    assert!(!scroll.float_rescue);
    assert!(scroll.pages);
    assert_eq!(scroll.center_focused, crate::scroll::CenterMode::Always);
    assert_eq!(scroll.workspaces, crate::scroll::WorkspaceMode::Sections);
    assert_eq!(scroll.orientation, crate::scroll::Orientation::Vertical);
    assert_eq!(scroll.tile_proportion, 0.1);
    assert_eq!(scroll.gesture_distance, 600.0);
    assert_eq!(scroll.stack_height, 1.0);
    assert_eq!(scroll.stack_min_height, 0.1);
    assert_eq!(scroll.workspace_scroll_duration_ms, 1);
    assert_eq!(scroll.preset_heights.as_slice(), &[0.1, 1.0]);

    apply_scroll_block(&mut scroll, &[assign("center_focused", "false")]);
    assert_eq!(scroll.center_focused, crate::scroll::CenterMode::Never);

    // Out-of-range numbers and unknown enum spellings are rejected; an
    // unknown key only warns.
    let mut scroll = crate::scroll::ScrollConfig::default();
    apply_scroll_block(
        &mut scroll,
        &[
            assign("float_anchor", " Screen"),
            assign("float_rescue", "maybe"),
            assign("pages", "maybe"),
            assign("center_focused", "sometimes"),
            assign("tile_proportion", "0.09"),
            assign("gesture_distance", "-1"),
            assign("workspace_scroll_duration", "0"),
            assign("bogus", "1"),
        ],
    );
    assert_eq!(scroll.float_anchor, crate::scroll::FloatAnchor::Screen);
    assert!(scroll.float_rescue);
    assert!(!scroll.pages);
    assert_eq!(scroll.center_focused, crate::scroll::CenterMode::Never);
    assert_eq!(scroll.tile_proportion, 0.5);
    assert_eq!(scroll.gesture_distance, 1200.0);
    assert_eq!(scroll.workspace_scroll_duration_ms, 220);

    let mut scroll = crate::scroll::ScrollConfig::default();
    apply_scroll_block(
        &mut scroll,
        &[
            assign("tile_proportion", "1.01"),
            assign("gesture_distance", "NaN"),
            assign("workspace_scroll_duration", "10001ms"),
        ],
    );
    assert_eq!(scroll.tile_proportion, 0.5);
    assert_eq!(scroll.gesture_distance, 1200.0);
    assert_eq!(scroll.workspace_scroll_duration_ms, 220);
}

#[test]
fn scroll_preset_lists_sort_dedup_and_reject_bad_lists() {
    let mut scroll = crate::scroll::ScrollConfig::default();
    apply_scroll_block(&mut scroll, &[assign("preset_widths", "[0.5, 0.5, 0.33]")]);
    assert_eq!(scroll.preset_widths.as_slice(), &[0.33, 0.5]);

    // A bad or empty later list does not undo the earlier good one.
    apply_scroll_block(&mut scroll, &[assign("preset_widths", "[]")]);
    assert_eq!(scroll.preset_widths.as_slice(), &[0.33, 0.5]);
    apply_scroll_block(&mut scroll, &[assign("preset_widths", "[0.05, 0.5]")]);
    assert_eq!(scroll.preset_widths.as_slice(), &[0.33, 0.5]);
    apply_scroll_block(&mut scroll, &[assign("preset_widths", "[1.1]")]);
    assert_eq!(scroll.preset_widths.as_slice(), &[0.33, 0.5]);

    // More than sixteen unique values is rejected whole.
    let many: Vec<String> = (0..17)
        .map(|index| format!("{:.2}", 0.10 + f64::from(index) * 0.01))
        .collect();
    apply_scroll_block(
        &mut scroll,
        &[assign("preset_widths", &format!("[{}]", many.join(", ")))],
    );
    assert_eq!(scroll.preset_widths.as_slice(), &[0.33, 0.5]);

    // Sixteen unique values are accepted.
    let sixteen: Vec<String> = (0..16)
        .map(|index| format!("{:.2}", 0.10 + f64::from(index) * 0.01))
        .collect();
    apply_scroll_block(
        &mut scroll,
        &[assign(
            "preset_widths",
            &format!("[{}]", sixteen.join(", ")),
        )],
    );
    assert_eq!(scroll.preset_widths.as_slice().len(), 16);
}

#[test]
fn ocean_placement_defaults_to_beside_and_ignores_unknown_values() {
    let mut ocean = OceanConfig::default();
    assert!(ocean.places_beside());
    apply_ocean_block(&mut ocean, &[assign("placement", "reef")]);
    assert!(!ocean.places_beside());
    apply_ocean_block(&mut ocean, &[assign("placement", "nowhere")]);
    assert!(!ocean.places_beside());
    apply_ocean_block(&mut ocean, &[assign("placement", "beside")]);
    assert!(ocean.places_beside());
}
