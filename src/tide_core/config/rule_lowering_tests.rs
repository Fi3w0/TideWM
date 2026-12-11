use super::*;

fn assign(key: &str, value: &str) -> waves::Entry {
    waves::Entry::Assign(key.into(), value.into())
}

fn block(keyword: &str, header: &str, body: Vec<waves::Entry>) -> waves::Entry {
    waves::Entry::Block(keyword.into(), header.into(), body)
}

#[test]
fn window_rule_strings_and_regexes_lower_directly() {
    let rule = lower_window_rule_block(&[
        assign("app_id", "firefox"),
        assign("title", "Picture-in-Picture"),
        assign("initial_class", "kitty"),
        assign("initial_title", "Video"),
    ]);
    assert_eq!(rule.app_id.as_deref(), Some("firefox"));
    assert_eq!(rule.title.as_deref(), Some("Picture-in-Picture"));
    assert_eq!(rule.initial_class.as_deref(), Some("kitty"));
    assert_eq!(rule.initial_title.as_deref(), Some("Video"));

    let rule = lower_window_rule_block(&[
        assign("app_id_regex", r"^(org\.)?mozilla\.firefox$"),
        assign("title_regex", "(?i)private"),
        assign("initial_class_regex", "^kitty$"),
        assign("initial_title_regex", "^Video"),
    ]);
    assert!(rule.app_id_regex.is_some());
    assert!(rule.title_regex.is_some());
    assert!(rule.initial_class_regex.is_some());
    assert!(rule.initial_title_regex.is_some());

    let rule = lower_window_rule_block(&[
        assign("title_regex", "["),
        assign("initial_class_regex", "["),
        assign("initial_title_regex", "["),
    ]);
    assert!(rule.title_regex.is_none());
    assert!(rule.initial_class_regex.is_none());
    assert!(rule.initial_title_regex.is_none());
}

#[test]
fn window_rule_pid_and_workspaces_parse_as_integers() {
    let rule = lower_window_rule_block(&[
        assign("pid", "1234"),
        assign("workspace", "3"),
        assign("on_workspace", "0"),
    ]);
    assert_eq!(rule.pid, Some(1234));
    assert_eq!(rule.workspace, Some(3));
    assert_eq!(rule.on_workspace, Some(0));

    // Zero and negative PIDs parse; a negative workspace number does not.
    let rule = lower_window_rule_block(&[assign("pid", "0")]);
    assert_eq!(rule.pid, Some(0));
    let rule = lower_window_rule_block(&[
        assign("pid", "-5"),
        assign("workspace", "-1"),
        assign("on_workspace", "-1"),
    ]);
    assert_eq!(rule.pid, Some(-5));
    assert_eq!(rule.workspace, None);
    assert_eq!(rule.on_workspace, None);

    let rule = lower_window_rule_block(&[
        assign("pid", "abc"),
        assign("workspace", "abc"),
        assign("on_workspace", "abc"),
    ]);
    assert_eq!(rule.pid, None);
    assert_eq!(rule.workspace, None);
    assert_eq!(rule.on_workspace, None);
}

#[test]
fn window_rule_weight_scroll_factor_and_bounds_lower() {
    let rule = lower_window_rule_block(&[
        assign("weight", "0.5"),
        assign("scroll_factor", "2.5"),
        assign("min_width", "400"),
        assign("max_width", "800"),
        assign("min_height", "300"),
        assign("max_height", "600"),
    ]);
    assert_eq!(rule.weight, Some(0.5));
    assert_eq!(rule.scroll_factor, Some(2.5));
    assert_eq!(rule.min_width, Some(400));
    assert_eq!(rule.max_width, Some(800));
    assert_eq!(rule.min_height, Some(300));
    assert_eq!(rule.max_height, Some(600));

    // weight clamps; scroll_factor accepts zero but not a negative value;
    // the size bounds only accept positive integers.
    let rule = lower_window_rule_block(&[
        assign("weight", "2"),
        assign("scroll_factor", "0"),
        assign("min_width", "0"),
        assign("max_width", "-5"),
        assign("min_height", "0"),
        assign("max_height", "-5"),
    ]);
    assert_eq!(rule.weight, Some(1.0));
    assert_eq!(rule.scroll_factor, Some(0.0));
    assert_eq!(rule.min_width, None);
    assert_eq!(rule.max_width, None);
    assert_eq!(rule.min_height, None);
    assert_eq!(rule.max_height, None);

    let rule = lower_window_rule_block(&[
        assign("weight", "-1"),
        assign("scroll_factor", "-1"),
        assign("scroll_factor", "NaN"),
        assign("min_width", "abc"),
    ]);
    assert_eq!(rule.weight, Some(0.0));
    assert_eq!(rule.scroll_factor, None);
    assert_eq!(rule.min_width, None);
}

#[test]
fn window_rule_position_size_and_viscosity_lower() {
    let rule = lower_window_rule_block(&[
        assign("position", "100x200"),
        assign("size", " 640 x 480 "),
        assign("viscosity", "1.5"),
    ]);
    assert_eq!(rule.position, Some((100, 200)));
    assert_eq!(rule.size, Some((640, 480)));
    assert_eq!(rule.viscosity, Some(1.5));

    let rule = lower_window_rule_block(&[
        assign("position", "x"),
        assign("size", "10x"),
        assign("viscosity", "NaN"),
    ]);
    assert_eq!(rule.position, None);
    assert_eq!(rule.size, None);
    assert_eq!(rule.viscosity, None);

    let rule = lower_window_rule_block(&[assign("viscosity", "4.0001")]);
    assert_eq!(rule.viscosity, Some(4.0));
}

#[test]
fn window_rule_opacity_family_clamps_and_accepts_aliases() {
    let rule = lower_window_rule_block(&[
        assign("opacity", "2"),
        assign("focused_opacity", "0.5"),
        assign("unfocused_opacity", "0.25"),
        assign("fullscreen_opacity", "-1"),
    ]);
    assert_eq!(rule.opacity, Some(1.0));
    assert_eq!(rule.active_opacity, Some(0.5));
    assert_eq!(rule.inactive_opacity, Some(0.25));
    assert_eq!(rule.fullscreen_opacity, Some(0.0));

    let rule = lower_window_rule_block(&[
        assign("active_opacity", "1.5"),
        assign("inactive_opacity", "2"),
    ]);
    assert_eq!(rule.active_opacity, Some(1.0));
    assert_eq!(rule.inactive_opacity, Some(1.0));

    // NaN is ignored and leaves the field unset.
    let rule = lower_window_rule_block(&[
        assign("opacity", "NaN"),
        assign("active_opacity", "NaN"),
        assign("inactive_opacity", "NaN"),
        assign("fullscreen_opacity", "NaN"),
    ]);
    assert_eq!(rule.opacity, None);
    assert_eq!(rule.active_opacity, None);
    assert_eq!(rule.inactive_opacity, None);
    assert_eq!(rule.fullscreen_opacity, None);
}

#[test]
fn window_opacity_from_rule_and_alpha_follow_the_state_precedence() {
    assert_eq!(WindowOpacity::from_rule(&WindowRule::default()), None);

    let rule = lower_window_rule_block(&[
        assign("opacity", "0.9"),
        assign("active_opacity", "1.0"),
        assign("inactive_opacity", "0.8"),
        assign("fullscreen_opacity", "0.6"),
    ]);
    let opacity = WindowOpacity::from_rule(&rule).expect("all four opacity fields are set");
    assert_eq!(opacity.alpha(true, false), 0.9, "focused uses active");
    assert!(
        (opacity.alpha(false, false) - 0.72).abs() < 1e-6,
        "unfocused multiplies base, got {}",
        opacity.alpha(false, false)
    );
    assert!(
        (opacity.alpha(true, true) - 0.54).abs() < 1e-6,
        "fullscreen wins over focused, got {}",
        opacity.alpha(true, true)
    );
    assert!((opacity.alpha(false, true) - 0.54).abs() < 1e-6);

    let base_only = WindowOpacity {
        base: Some(0.5),
        ..Default::default()
    };
    assert_eq!(base_only.alpha(true, false), 0.5);
    assert_eq!(base_only.alpha(false, false), 0.5);

    assert_eq!(WindowOpacity::default().alpha(true, false), 1.0);
    assert_eq!(WindowOpacity::default().alpha(false, true), 1.0);

    let over = WindowOpacity {
        base: Some(2.0),
        active: Some(2.0),
        ..Default::default()
    };
    assert_eq!(over.alpha(true, false), 1.0, "the product is clamped");
}

#[test]
fn window_rule_bool_keys_lower_and_ignore_bad_values() {
    for key in [
        "float",
        "pin",
        "tile",
        "pseudo_tile",
        "no_focus",
        "maximize",
        "fullscreen",
        "block_capture",
        "swallow",
        "persistent_size",
    ] {
        let rule = lower_window_rule_block(&[assign(key, "true")]);
        let enabled = match key {
            "float" => rule.float,
            "pin" => rule.pin,
            "tile" => rule.tile,
            "pseudo_tile" => rule.pseudo_tile,
            "no_focus" => rule.no_focus,
            "maximize" => rule.maximize,
            "fullscreen" => rule.fullscreen,
            "block_capture" => rule.block_capture,
            "swallow" => rule.swallow,
            "persistent_size" => rule.persistent_size,
            _ => unreachable!(),
        };
        assert!(enabled, "rule {key} = true");

        let rule = lower_window_rule_block(&[assign(key, "maybe")]);
        let still_disabled = match key {
            "float" => !rule.float,
            "pin" => !rule.pin,
            "tile" => !rule.tile,
            "pseudo_tile" => !rule.pseudo_tile,
            "no_focus" => !rule.no_focus,
            "maximize" => !rule.maximize,
            "fullscreen" => !rule.fullscreen,
            "block_capture" => !rule.block_capture,
            "swallow" => !rule.swallow,
            "persistent_size" => !rule.persistent_size,
            _ => unreachable!(),
        };
        assert!(still_disabled, "rule {key} = maybe is ignored");
    }

    let rule = lower_window_rule_block(&[assign("snap", "true")]);
    assert_eq!(rule.snap, Some(true));
    let rule = lower_window_rule_block(&[assign("snap", "false")]);
    assert_eq!(rule.snap, Some(false));
    let rule = lower_window_rule_block(&[assign("snap", "maybe")]);
    assert_eq!(rule.snap, None);

    // Optional boolean match criteria, including the `is_xwayland` alias.
    let rule = lower_window_rule_block(&[
        assign("urgent", "true"),
        assign("is_xwayland", "true"),
        assign("at_startup", "true"),
    ]);
    assert_eq!(rule.urgent, Some(true));
    assert_eq!(rule.is_xwayland, Some(true));
    assert_eq!(rule.at_startup, Some(true));

    let rule = lower_window_rule_block(&[
        assign("urgent", "false"),
        assign("xwayland", "false"),
        assign("at_startup", "false"),
    ]);
    assert_eq!(rule.urgent, Some(false));
    assert_eq!(rule.is_xwayland, Some(false));
    assert_eq!(rule.at_startup, Some(false));

    let rule = lower_window_rule_block(&[
        assign("urgent", "maybe"),
        assign("xwayland", "maybe"),
        assign("is_xwayland", "maybe"),
        assign("at_startup", "maybe"),
    ]);
    assert_eq!(rule.urgent, None);
    assert_eq!(rule.is_xwayland, None);
    assert_eq!(rule.at_startup, None);

    // A bad value after a good one leaves the earlier value in place.
    let rule = lower_window_rule_block(&[
        assign("float", "true"),
        assign("float", "maybe"),
        assign("snap", "true"),
        assign("snap", "maybe"),
    ]);
    assert!(rule.float);
    assert_eq!(rule.snap, Some(true));
}

#[test]
fn window_rule_tags_parse_lists_and_accumulate() {
    let rule = lower_window_rule_block(&[
        assign("tag", "[\"a\", \"b\"]"),
        assign("tag", "c"),
        assign("add_tag", "[\"x\", \"y\"]"),
        assign("add_tag", "z"),
    ]);
    assert_eq!(rule.tag, vec!["a", "b", "c"]);
    assert_eq!(rule.add_tag, vec!["x", "y", "z"]);

    // An empty list and an empty string are both ignored.
    let rule = lower_window_rule_block(&[
        assign("tag", "[]"),
        assign("tag", ""),
        assign("add_tag", "[]"),
        assign("add_tag", "  "),
    ]);
    assert!(rule.tag.is_empty());
    assert!(rule.add_tag.is_empty());
}

#[test]
fn window_rule_enum_keys_lower_and_reject_bad_values() {
    for (value, policy) in [
        ("true", TearingPolicy::Allow),
        ("on", TearingPolicy::Allow),
        ("allow", TearingPolicy::Allow),
        ("TRUE", TearingPolicy::Allow),
        ("false", TearingPolicy::Deny),
        ("off", TearingPolicy::Deny),
        ("deny", TearingPolicy::Deny),
        ("force", TearingPolicy::Force),
        ("always", TearingPolicy::Force),
    ] {
        let rule = lower_window_rule_block(&[assign("allow_tearing", value)]);
        assert_eq!(rule.allow_tearing, Some(policy), "allow_tearing = {value}");
    }
    let rule = lower_window_rule_block(&[assign("allow_tearing", "sometimes")]);
    assert_eq!(rule.allow_tearing, None);

    for (value, mode) in [
        ("water", GlassMode::Water),
        ("frost", GlassMode::Frost),
        ("none", GlassMode::Plain),
        ("plain", GlassMode::Plain),
    ] {
        let rule = lower_window_rule_block(&[assign("glass", value)]);
        assert_eq!(rule.glass, Some(mode), "glass = {value}");
    }
    let rule = lower_window_rule_block(&[assign("glass_mode", "frost")]);
    assert_eq!(rule.glass, Some(GlassMode::Frost));
    let rule = lower_window_rule_block(&[assign("glass", "Water"), assign("glass_mode", "glass")]);
    assert_eq!(rule.glass, None);

    for (value, mode) in [
        ("off", EbbMode::Off),
        ("low", EbbMode::Low),
        ("balanced", EbbMode::Balanced),
        ("aggressive", EbbMode::Aggressive),
    ] {
        let rule = lower_window_rule_block(&[assign("ebb", value)]);
        assert_eq!(rule.ebb, Some(mode), "ebb = {value}");
    }
    let rule = lower_window_rule_block(&[assign("ebb", " Low")]);
    assert_eq!(
        rule.ebb, None,
        "an ebb value is not trimmed before matching"
    );

    for (value, tier) in [
        ("off", FloatPhysicsTier::Off),
        ("light", FloatPhysicsTier::Light),
        ("full", FloatPhysicsTier::Full),
    ] {
        let rule = lower_window_rule_block(&[assign("float_physics", value)]);
        assert_eq!(rule.float_physics, Some(tier), "float_physics = {value}");
    }
    let rule = lower_window_rule_block(&[assign("float_physics", "Full")]);
    assert_eq!(rule.float_physics, None);

    let rule = lower_window_rule_block(&[assign("shader", "none")]);
    assert_eq!(rule.shader, Some(ShaderAssignment::None));
    let rule = lower_window_rule_block(&[assign("shader", "MyEffect")]);
    assert_eq!(
        rule.shader,
        Some(ShaderAssignment::Named("myeffect".into()))
    );
    let rule = lower_window_rule_block(&[assign("shader", "not a name")]);
    assert_eq!(rule.shader, None);
}

#[test]
fn window_rule_sub_blocks_set_only_their_own_overrides() {
    let shorthand = lower_window_rule_block(&[assign("ripple", "none")]);
    let shorthand = shorthand.ripple.expect("ripple = none sets a config");
    assert_eq!(shorthand.enabled, Some(false));
    assert_eq!(shorthand.preset, None);

    let rule = lower_window_rule_block(&[block(
        "ripple",
        "",
        vec![assign("enabled", "false"), assign("bogus", "1")],
    )]);
    let ripple = rule.ripple.expect("ripple block sets a config");
    assert_eq!(ripple.enabled, Some(false));
    assert_eq!(ripple.preset, None);
    assert_eq!(ripple.duration_ms, None);

    let rule = lower_window_rule_block(&[block(
        "shadow",
        "",
        vec![assign("enabled", "false"), assign("bogus", "1")],
    )]);
    let shadow = rule.shadow.expect("shadow block sets overrides");
    assert_eq!(shadow.enabled, Some(false));
    assert_eq!(shadow.softness, None);

    let rule = lower_window_rule_block(&[block(
        "rounding",
        "",
        vec![assign("radius", "8"), assign("bogus", "1")],
    )]);
    let rounding = rule.rounding.expect("rounding block sets overrides");
    assert_eq!(rounding.enabled, None);
    assert_eq!(rounding.top_left, Some(8.0));
    assert_eq!(rounding.bottom_right, Some(8.0));

    let rule = lower_window_rule_block(&[block(
        "corners",
        "",
        vec![assign("radius", "5"), assign("bogus", "1")],
    )]);
    let rounding = rule.rounding.expect("corners block sets overrides");
    assert_eq!(rounding.enabled, None);
    assert_eq!(rounding.top_left, Some(5.0));
    assert_eq!(rounding.top_right, Some(5.0));
    assert_eq!(rounding.bottom_right, Some(5.0));
    assert_eq!(rounding.bottom_left, Some(5.0));

    let rule = lower_window_rule_block(&[block(
        "border",
        "",
        vec![assign("width", "12"), assign("bogus", "1")],
    )]);
    let border = rule.border.expect("border block sets overrides");
    assert_eq!(border.enabled, None);
    assert_eq!(border.width, Some(12.0));

    let rule = lower_window_rule_block(&[block(
        "frost",
        "",
        vec![assign("radius", "20"), assign("bogus", "1")],
    )]);
    let frost = rule.frost.expect("frost block sets overrides");
    assert_eq!(frost.radius, Some(20.0));
    assert_eq!(frost.enabled, None);
}

#[test]
fn window_rule_unknown_keys_and_entries_keep_other_keys() {
    let rule = lower_window_rule_block(&[
        assign("app_id", "kitty"),
        assign("bogus", "1"),
        block("nope", "", vec![assign("float", "true")]),
        waves::Entry::Bind("Super+Q".into(), "close-window".into()),
        assign("float", "true"),
    ]);
    assert_eq!(rule.app_id.as_deref(), Some("kitty"));
    assert!(rule.float);

    // `ripple` accepts only `none` as a plain assignment.
    let rule = lower_window_rule_block(&[assign("ripple", "banana")]);
    assert!(rule.ripple.is_none());
}

#[test]
fn window_rule_matches_uses_case_insensitive_criteria_and_ignores_effects_only() {
    // An effects-only rule has no match criterion and never matches.
    let effects_only = lower_window_rule_block(&[assign("workspace", "3")]);
    assert!(!effects_only.matches(Some("anything"), Some("anything"), None, false, false));

    // app_id is a case-insensitive exact match.
    let rule = WindowRule {
        app_id: Some("FireFox".into()),
        ..Default::default()
    };
    assert!(rule.matches(Some("firefox"), None, None, false, false));
    assert!(rule.matches(Some("FIREFOX"), None, None, false, false));
    assert!(!rule.matches(Some("firefox-nightly"), None, None, false, false));

    // app_id and title are both required (AND), regardless of case.
    let both = WindowRule {
        app_id: Some("FireFox".into()),
        title: Some("PIP".into()),
        ..Default::default()
    };
    assert!(both.matches(Some("firefox"), Some("video - pip"), None, false, false));
    assert!(!both.matches(Some("firefox"), Some("normal tab"), None, false, false));
}

#[test]
fn layer_rule_lowers_every_key_clamping_and_rejecting() {
    let rule = lower_layer_rule_block(&[
        assign("namespace", "waybar"),
        assign("block_capture", "true"),
        assign("z_order", "10"),
        assign("dim_around", "true"),
        assign("dim_amount", "1.4"),
        assign("above_lock_screen", "true"),
        assign("blur", "true"),
        assign("shader", "none"),
        assign("ignore_alpha", "0.25"),
    ]);
    assert_eq!(rule.namespace.as_deref(), Some("waybar"));
    assert!(rule.block_capture);
    assert_eq!(rule.z_order, Some(10));
    assert!(rule.dim_around);
    assert_eq!(rule.dim_amount, Some(1.0));
    assert!(rule.above_lock_screen);
    assert!(rule.blur);
    assert_eq!(rule.shader, Some(ShaderAssignment::None));
    assert_eq!(rule.ignore_alpha, Some(0.25));

    let rule = lower_layer_rule_block(&[assign("dim_amount", "-1"), assign("ignore_alpha", "2")]);
    assert_eq!(rule.dim_amount, Some(0.0));
    assert_eq!(rule.ignore_alpha, Some(1.0));

    let rule = lower_layer_rule_block(&[
        assign("block_capture", "maybe"),
        assign("z_order", "abc"),
        assign("dim_around", "maybe"),
        assign("dim_amount", "NaN"),
        assign("above_lock_screen", "maybe"),
        assign("blur", "maybe"),
        assign("shader", "not a name"),
        assign("ignore_alpha", "NaN"),
        assign("bogus", "1"),
        block("x", "", vec![]),
    ]);
    assert!(!rule.block_capture);
    assert_eq!(rule.z_order, None);
    assert!(!rule.dim_around);
    assert_eq!(rule.dim_amount, None);
    assert!(!rule.above_lock_screen);
    assert!(!rule.blur);
    assert_eq!(rule.shader, None);
    assert_eq!(rule.ignore_alpha, None);
}

#[test]
fn layer_rule_matches_namespace_by_case_sensitive_substring() {
    let rule = lower_layer_rule_block(&[assign("namespace", "bar")]);
    assert!(rule.matches("waybar"));
    assert!(rule.matches("Waybar"), "Waybar contains lowercase bar");
    assert!(rule.matches("bar"));
    assert!(
        !rule.matches("Bar"),
        "capitalized haystack does not match lowercase bar"
    );

    let rule = lower_layer_rule_block(&[assign("namespace", "waybar")]);
    assert!(!rule.matches("bar"), "the rule namespace must fit inside");
    assert!(!rule.matches("Waybar"), "the case does not match");

    // An empty namespace is Some("") and substring-matches everything.
    let rule = lower_layer_rule_block(&[assign("namespace", "")]);
    assert!(rule.matches("anything"));
    assert!(rule.matches(""));

    // No namespace at all never matches, the same blank-rule guard
    // `WindowRule` has.
    assert!(!LayerRule::default().matches("anything"));
}

#[test]
fn workspace_rule_lowers_every_key_rejecting_bad_values() {
    let rule = lower_workspace_rule_block(&[
        assign("workspace", "0"),
        assign("layout", "master"),
        assign("on_created_empty", "kitty"),
        assign("snap", "true"),
        assign("shader", "none"),
        assign("shadow", "off"),
        assign("rounding", "[1, 2, 3, 4]"),
        assign("border", "off"),
    ]);
    assert_eq!(rule.workspace, Some(0));
    assert_eq!(rule.layout, Some(LayoutAlgorithm::Master));
    assert_eq!(rule.on_created_empty.as_deref(), Some("kitty"));
    assert_eq!(rule.snap, Some(true));
    assert_eq!(rule.shader, Some(ShaderAssignment::None));
    let shadow = rule.shadow.expect("shadow = off sets overrides");
    assert_eq!(shadow.enabled, Some(false));
    let rounding = rule.rounding.expect("rounding list sets overrides");
    assert_eq!(rounding.enabled, Some(true));
    assert_eq!(rounding.top_left, Some(1.0));
    assert_eq!(rounding.top_right, Some(2.0));
    assert_eq!(rounding.bottom_right, Some(3.0));
    assert_eq!(rounding.bottom_left, Some(4.0));
    let border = rule.border.expect("border = off sets overrides");
    assert_eq!(border.enabled, Some(false));

    let rule = lower_workspace_rule_block(&[
        assign("layout", "floating"),
        assign("shadow", "none"),
        assign("rounding", "12"),
        assign("border", "on"),
    ]);
    assert_eq!(rule.layout, Some(LayoutAlgorithm::Floating));
    assert_eq!(
        rule.shadow.expect("shadow = none sets overrides").enabled,
        Some(false)
    );
    let rounding = rule.rounding.expect("rounding = 12 sets overrides");
    assert_eq!(rounding.enabled, Some(true));
    assert_eq!(rounding.top_left, Some(12.0));
    assert_eq!(rounding.bottom_left, Some(12.0));
    assert_eq!(
        rule.border.expect("border = on sets overrides").enabled,
        Some(true)
    );

    let bsp = lower_workspace_rule_block(&[assign("layout", "bsp")]);
    assert_eq!(bsp.layout, Some(LayoutAlgorithm::Bsp));

    let rule = lower_workspace_rule_block(&[
        assign("workspace", "abc"),
        assign("layout", "dwindle"),
        assign("snap", "maybe"),
        assign("shader", "not a name"),
        assign("shadow", "maybe"),
        assign("rounding", "banana"),
        assign("border", "maybe"),
        assign("bogus", "1"),
    ]);
    assert_eq!(rule.workspace, None);
    assert_eq!(rule.layout, None);
    assert_eq!(rule.snap, None);
    assert_eq!(rule.shader, None);
    assert!(rule.shadow.is_none());
    // `rounding` inserts its override set before parsing, so a rejected
    // value leaves an empty set; `border` parses first and leaves nothing.
    let rounding = rule.rounding.expect("bad rounding leaves an empty set");
    assert_eq!(rounding.enabled, None);
    assert_eq!(rounding.top_left, None);
    assert!(rule.border.is_none());
}

#[test]
fn workspace_rule_sub_blocks_and_corners_alias_lower() {
    let rule = lower_workspace_rule_block(&[
        block(
            "shadow",
            "",
            vec![assign("enabled", "false"), assign("bogus", "1")],
        ),
        block(
            "corners",
            "",
            vec![assign("radius", "6"), assign("bogus", "1")],
        ),
        block(
            "border",
            "",
            vec![assign("width", "4"), assign("bogus", "1")],
        ),
    ]);
    let shadow = rule.shadow.expect("shadow block sets overrides");
    assert_eq!(shadow.enabled, Some(false));
    assert_eq!(shadow.softness, None);
    let rounding = rule.rounding.expect("corners block sets overrides");
    assert_eq!(rounding.top_left, Some(6.0));
    assert_eq!(rounding.power, None);
    let border = rule.border.expect("border block sets overrides");
    assert_eq!(border.width, Some(4.0));
    assert_eq!(border.enabled, None);

    let rule = lower_workspace_rule_block(&[block(
        "rounding",
        "",
        vec![assign("radius", "9"), assign("bogus", "1")],
    )]);
    let rounding = rule.rounding.expect("rounding block sets overrides");
    assert_eq!(rounding.top_left, Some(9.0));
    assert_eq!(rounding.power, None);
}

#[test]
fn window_rule_max_fps_lowers_and_last_match_wins() {
    let rule = lower_window_rule_block(&[assign("app_id", "spotify"), assign("max_fps", "30")]);
    assert_eq!(rule.max_fps, Some(MaxFps::Fps(30)));
    for edge in ["1", "1000"] {
        let rule = lower_window_rule_block(&[assign("max_fps", edge)]);
        assert_eq!(rule.max_fps, Some(MaxFps::Fps(edge.parse().unwrap())));
    }
    let rule = lower_window_rule_block(&[]);
    assert_eq!(rule.max_fps, None, "off unless set");

    let mut config = Config::test_default();
    config.window_rules = vec![
        lower_window_rule_block(&[assign("app_id", "spotify"), assign("max_fps", "30")]),
        lower_window_rule_block(&[assign("app_id", "spotify"), assign("max_fps", "15")]),
        lower_window_rule_block(&[assign("app_id", "other"), assign("max_fps", "5")]),
    ];
    let facts = WindowMatchFacts {
        app_id: Some("spotify"),
        ..Default::default()
    };
    assert_eq!(
        config.resolve_window_rules(facts).max_fps,
        Some(MaxFps::Fps(15))
    );
    let facts = WindowMatchFacts {
        app_id: Some("kitty"),
        ..Default::default()
    };
    assert_eq!(config.resolve_window_rules(facts).max_fps, None);
}

#[test]
fn window_rule_max_fps_rejects_bad_values_with_a_warning() {
    for bad in ["0", "-5", "1001", "abc", "30.5", "", "1e3", "99999999999"] {
        let rule = lower_window_rule_block(&[assign("app_id", "x"), assign("max_fps", bad)]);
        assert_eq!(rule.max_fps, None, "{bad:?} must be ignored");
    }
}
