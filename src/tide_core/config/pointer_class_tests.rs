use super::*;

fn assign(key: &str, value: &str) -> waves::Entry {
    waves::Entry::Assign(key.into(), value.into())
}

fn block(name: &str, header: &str, body: Vec<waves::Entry>) -> waves::Entry {
    waves::Entry::Block(name.into(), header.into(), body)
}

fn config(entries: Vec<waves::Entry>) -> Config {
    Config::from_raw(lower_entries(&entries)).0
}

#[test]
fn trackpoint_and_trackball_blocks_lower_separately_from_mouse() {
    let config = config(vec![block(
        "input",
        "",
        vec![
            block("mouse", "", vec![assign("accel_profile", "flat")]),
            block(
                "trackpoint",
                "",
                vec![
                    assign("accel_speed", "0.4"),
                    assign("middle_emulation", "true"),
                    assign("scroll_method", "on-button-down"),
                ],
            ),
            block(
                "trackball",
                "",
                vec![
                    assign("natural_scroll", "true"),
                    assign("left_handed", "true"),
                ],
            ),
        ],
    )]);

    assert_eq!(config.input.mouse.accel_profile.as_deref(), Some("flat"));
    assert!(config.input.mouse.accel_speed.is_none());
    assert_eq!(config.input.trackpoint.accel_speed, Some(0.4));
    assert_eq!(config.input.trackpoint.middle_emulation, Some(true));
    assert_eq!(
        config.input.trackpoint.scroll_method.as_deref(),
        Some("on-button-down")
    );
    assert!(config.input.trackpoint.natural_scroll.is_none());
    assert_eq!(config.input.trackball.natural_scroll, Some(true));
    assert_eq!(config.input.trackball.left_handed, Some(true));
    assert!(config.input.trackball.accel_profile.is_none());
}

#[test]
fn trackpoint_block_rejects_bad_accel_speed_like_mouse() {
    let config = config(vec![block(
        "input",
        "",
        vec![block(
            "trackpoint",
            "",
            vec![assign("accel_speed", "7"), assign("left_handed", "true")],
        )],
    )]);
    assert!(config.input.trackpoint.accel_speed.is_none());
    assert_eq!(config.input.trackpoint.left_handed, Some(true));
}

#[test]
fn unconfigured_pointer_blocks_stay_unset() {
    let config = config(vec![block("input", "", vec![])]);
    for block in [
        &config.input.mouse,
        &config.input.trackpoint,
        &config.input.trackball,
    ] {
        assert!(block.natural_scroll.is_none());
        assert!(block.left_handed.is_none());
        assert!(block.middle_emulation.is_none());
        assert!(block.accel_speed.is_none());
        assert!(block.accel_profile.is_none());
        assert!(block.scroll_method.is_none());
    }
}

#[test]
fn device_blocks_fold_scroll_method_in_order() {
    let device = |body| block("device", "Kensington Orbit", body);
    let raw = lower_entries(&[block(
        "input",
        "",
        vec![
            device(vec![assign("scroll_method", "none")]),
            device(vec![assign("left_handed", "true")]),
            device(vec![assign("scroll_method", "on-button-down")]),
        ],
    )]);
    let resolved = raw.input.resolve_device("Kensington Orbit");
    assert_eq!(resolved.scroll_method.as_deref(), Some("on-button-down"));
    assert_eq!(resolved.left_handed, Some(true));
    assert!(raw.input.resolve_device("Other").scroll_method.is_none());
}

#[test]
fn cursor_block_sets_the_xcursor_environment() {
    let config = config(vec![block(
        "cursor",
        "",
        vec![assign("theme", "Bibata-Modern-Ice"), assign("size", "32")],
    )]);
    assert_eq!(
        config.env.get("XCURSOR_THEME").map(String::as_str),
        Some("Bibata-Modern-Ice")
    );
    assert_eq!(
        config.env.get("XCURSOR_SIZE").map(String::as_str),
        Some("32")
    );
}

#[test]
fn cursor_block_wins_over_env_and_unset_fields_fall_back_to_it() {
    let config = config(vec![
        block(
            "env",
            "",
            vec![
                assign("XCURSOR_THEME", "Adwaita"),
                assign("XCURSOR_SIZE", "24"),
            ],
        ),
        block("cursor", "", vec![assign("size", "40")]),
    ]);
    assert_eq!(
        config.env.get("XCURSOR_THEME").map(String::as_str),
        Some("Adwaita")
    );
    assert_eq!(
        config.env.get("XCURSOR_SIZE").map(String::as_str),
        Some("40")
    );
}

#[test]
fn invalid_cursor_values_are_ignored_and_absent_block_adds_nothing() {
    let bad = config(vec![block(
        "cursor",
        "",
        vec![
            assign("theme", "../../etc"),
            assign("size", "0"),
            assign("size", "999999"),
            assign("size", "large"),
        ],
    )]);
    assert!(bad.env.is_empty());

    let none = config(vec![block("input", "", vec![])]);
    assert!(none.env.is_empty());
}
