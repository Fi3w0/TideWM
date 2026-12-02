use super::*;

use super::rules::parse_tearing_policy;

#[test]
fn parse_mode_str_parses_resolution_and_optional_refresh() {
    for (input, expected) in [
        ("1920x1080", (1920, 1080, None)),
        ("1920x1080@60", (1920, 1080, Some(60.0))),
        ("1920x1080@59.94", (1920, 1080, Some(59.94))),
        (" 1920 x 1080 ", (1920, 1080, None)),
    ] {
        assert_eq!(
            parse_mode_str(input),
            Some(expected),
            "parse_mode_str({input:?})"
        );
    }
}

#[test]
fn parse_mode_str_rejects_missing_or_invalid_resolutions_and_refreshes() {
    for input in [
        "@60",
        "1920x1080@0",
        "1920x1080@-1",
        "1920x1080@NaN",
        "1920x1080@inf",
        "0x1080",
        "1920x0",
        "-1920x1080",
        "1920X1080",
        "1920x1080@60@30",
        "",
        "99999999999x1",
    ] {
        assert_eq!(parse_mode_str(input), None, "parse_mode_str({input:?})");
    }
}

#[test]
fn valid_virtual_output_name_allows_connector_style_names() {
    assert!(!valid_virtual_output_name(""));
    assert!(valid_virtual_output_name("TV"));
    assert!(valid_virtual_output_name("a-b_c.d"));
    assert!(valid_virtual_output_name(&"a".repeat(64)));
    assert!(!valid_virtual_output_name(&"a".repeat(65)));
    assert!(!valid_virtual_output_name("a b"));
    assert!(!valid_virtual_output_name("a:b"));
    assert!(!valid_virtual_output_name("TÉ"));
    assert!(valid_virtual_output_name("HDMI-A-1"));
}

#[test]
fn parse_position_parses_signed_pairs() {
    for (input, expected) in [
        ("0x0", (0, 0)),
        ("1920x0", (1920, 0)),
        ("-1920x0", (-1920, 0)),
        ("0x-5", (0, -5)),
        (" 10 x 20 ", (10, 20)),
    ] {
        assert_eq!(
            parse_position(input),
            Some(expected),
            "parse_position({input:?})"
        );
    }
}

#[test]
fn parse_position_rejects_missing_and_extra_components() {
    for input in ["1920", "ax1", "1x2x3", ""] {
        assert_eq!(parse_position(input), None, "parse_position({input:?})");
    }
}

#[test]
fn parse_adaptive_sync_accepts_every_documented_spelling() {
    for (input, expected) in [
        ("off", AdaptiveSync::Off),
        ("false", AdaptiveSync::Off),
        ("on", AdaptiveSync::On),
        ("true", AdaptiveSync::On),
        ("on-demand", AdaptiveSync::OnDemand),
        ("on_demand", AdaptiveSync::OnDemand),
        ("ondemand", AdaptiveSync::OnDemand),
    ] {
        assert_eq!(
            parse_adaptive_sync(input),
            Some(expected),
            "parse_adaptive_sync({input:?})"
        );
    }
    for input in ["ON", "junk", "", " on "] {
        assert_eq!(
            parse_adaptive_sync(input),
            None,
            "parse_adaptive_sync({input:?})"
        );
    }
}

#[test]
fn parse_corner_radii_accepts_one_value_or_four() {
    for input in ["12", "[4, 8, 12, 16]", "{4 8 12 16}", "4,8,12,16"] {
        let expected = if input == "12" {
            [12.0; 4]
        } else {
            [4.0, 8.0, 12.0, 16.0]
        };
        assert_eq!(
            parse_corner_radii(input),
            Some(expected),
            "parse_corner_radii({input:?})"
        );
    }
}

#[test]
fn parse_corner_radii_rejects_other_counts_and_non_finite_values() {
    for input in [
        "4, 8",
        "4 8 12",
        "1 2 3 4 5",
        "NaN",
        "inf",
        "1 2 NaN 4",
        "abc",
        "",
    ] {
        assert_eq!(
            parse_corner_radii(input),
            None,
            "parse_corner_radii({input:?})"
        );
    }
}

#[test]
fn parse_corner_radii_clamps_to_zero_and_the_upper_bound() {
    assert_eq!(parse_corner_radii("-3"), Some([0.0; 4]));
    assert_eq!(parse_corner_radii("600"), Some([512.0; 4]));
}

#[test]
fn parse_tearing_policy_maps_every_spelling() {
    for (input, expected) in [
        ("true", TearingPolicy::Allow),
        ("on", TearingPolicy::Allow),
        ("allow", TearingPolicy::Allow),
        ("false", TearingPolicy::Deny),
        ("off", TearingPolicy::Deny),
        ("deny", TearingPolicy::Deny),
        ("force", TearingPolicy::Force),
        ("always", TearingPolicy::Force),
        ("FORCE", TearingPolicy::Force),
        ("  force  ", TearingPolicy::Force),
    ] {
        assert_eq!(
            parse_tearing_policy(input),
            Some(expected),
            "parse_tearing_policy({input:?})"
        );
    }
    assert_eq!(parse_tearing_policy("junk"), None);
}

#[test]
fn parse_ripple_color_accepts_bare_and_hash_prefixed_hex() {
    assert_eq!(
        parse_ripple_color("#8EDDFF"),
        Some([142.0 / 255.0, 221.0 / 255.0, 255.0 / 255.0])
    );
    assert_eq!(
        parse_ripple_color("8EDDFF"),
        Some([142.0 / 255.0, 221.0 / 255.0, 255.0 / 255.0])
    );
    assert_eq!(
        parse_ripple_color("#8eddff"),
        Some([142.0 / 255.0, 221.0 / 255.0, 255.0 / 255.0])
    );
    assert_eq!(
        parse_ripple_color("  #8EDDFF  "),
        Some([142.0 / 255.0, 221.0 / 255.0, 255.0 / 255.0])
    );
}

#[test]
fn parse_ripple_color_rejects_malformed_input() {
    for input in [
        "#8EDDFF0",
        "#FFF",
        "nothex",
        "é1234",
        "1é234",
        "#1é234",
        "12345é6",
        "#12345é6",
        "",
        "#",
    ] {
        assert_eq!(
            parse_ripple_color(input),
            None,
            "parse_ripple_color({input:?})"
        );
    }
}

#[test]
fn decode_hex_rgb_accepts_six_or_eight_digits() {
    assert_eq!(
        decode_hex_rgb("8EDDFF"),
        Some([142.0 / 255.0, 221.0 / 255.0, 255.0 / 255.0])
    );
    // The alpha byte is accepted and ignored by the RGB decoder.
    assert_eq!(
        decode_hex_rgb("8EDDFF80"),
        Some([142.0 / 255.0, 221.0 / 255.0, 255.0 / 255.0])
    );
}

#[test]
fn decode_hex_rgb_rejects_other_lengths_and_non_hex_input() {
    // `"1é234"` (6 bytes) and `"12345é6"` (8 bytes) put a multi-byte UTF-8
    // character across byte indices 2 and 6 so removing the ASCII hex guard
    // would panic instead of returning `None`.
    for input in [
        "#8EDDFF", "#FFF", "8EDDFF0", "zzzzzz", "é1234", "1é234", "12345é6", "",
    ] {
        assert_eq!(decode_hex_rgb(input), None, "decode_hex_rgb({input:?})");
    }
}

#[test]
fn parse_rgba_color_keeps_the_alpha_channel() {
    assert_eq!(
        parse_rgba_color("#8EDDFF80"),
        Some([142.0 / 255.0, 221.0 / 255.0, 255.0 / 255.0, 128.0 / 255.0])
    );
    assert_eq!(
        parse_rgba_color("8EDDFF"),
        Some([142.0 / 255.0, 221.0 / 255.0, 255.0 / 255.0, 1.0])
    );
}

#[test]
fn parse_rgba_color_rejects_malformed_input() {
    for input in [
        "#8EDDFF0",
        "#FFF",
        "nothex",
        "é1234",
        "1é234",
        "#1é234",
        "12345é6",
        "#12345é6",
        "",
        "#",
    ] {
        assert_eq!(parse_rgba_color(input), None, "parse_rgba_color({input:?})");
    }
}
