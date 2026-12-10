//! Unit tests for the input helpers.

use super::axis::stack_wheel_delta;
use super::button::suppress_consumed_pointer_release;
use super::grab_start::floating_resize_edge;
use super::keybind_match::{
    is_modifier_keysym, matching_keybind, matching_keybind_locked, matching_release_bind,
    select_tap_hold,
};
use super::pointer::absolute_position_on_output;
use super::swipe_nav::{
    completed_swipe_direction, modifier_move_completed, swim_advance_target, workspace_swipe_target,
};
use crate::config::{Action, Direction, Keybind};
use crate::grabs::resize_grab::ResizeEdge;
use smithay::backend::input::ButtonState;
use smithay::input::keyboard::{xkb, ModifiersState};
use smithay::utils::{Logical, Point, Rectangle, Size};
use std::collections::HashSet;

fn rect() -> Rectangle<i32, Logical> {
    Rectangle::new(Point::from((100, 100)), Size::from((200, 200)))
}

#[test]
fn absolute_device_position_uses_target_output_size_and_offset() {
    let output = Rectangle::new((-1920, 240).into(), (1920, 1080).into());
    let local = Point::from((960.0, 540.0));
    assert_eq!(
        absolute_position_on_output(local, output),
        Point::from((-960.0, 780.0))
    );
}

#[test]
fn mapped_relative_position_clamps_to_only_the_target_output() {
    let output = Rectangle::new((2560, -100).into(), (1280, 720).into());
    assert_eq!(
        crate::state::nearest_point_in_output_rects(Point::from((100.0, 900.0)), [output],),
        Some(Point::from((2560.0, 620.0_f64.next_down())))
    );
}

#[test]
fn held_helpers_choose_the_most_specific_matching_chord() {
    let h = xkb::keysym_from_name("h", xkb::KEYSYM_CASE_INSENSITIVE);
    let p = xkb::keysym_from_name("p", xkb::KEYSYM_CASE_INSENSITIVE);
    let r = xkb::keysym_from_name("r", xkb::KEYSYM_CASE_INSENSITIVE);
    let table = [
        Keybind {
            mods: Default::default(),
            held_keysyms: Vec::new(),
            keysym: h,
            action: Action::ToggleFullscreen,
            combo: String::new(),
            action_text: String::new(),
            hold: None,
            flags: Default::default(),
        },
        Keybind {
            mods: Default::default(),
            held_keysyms: vec![p],
            keysym: h,
            action: Action::CloseWindow,
            combo: String::new(),
            action_text: String::new(),
            hold: None,
            flags: Default::default(),
        },
        Keybind {
            mods: Default::default(),
            held_keysyms: vec![p, r],
            keysym: h,
            action: Action::ToggleFloating,
            combo: String::new(),
            action_text: String::new(),
            hold: None,
            flags: Default::default(),
        },
    ];

    let none = HashSet::new();
    assert!(matches!(
        matching_keybind(
            &table,
            h,
            None,
            &ModifiersState::default(),
            &none,
            true,
            false
        )
        .map(|bind| &bind.action),
        Some(Action::ToggleFullscreen)
    ));

    let one = HashSet::from([p]);
    assert!(matches!(
        matching_keybind(
            &table,
            h,
            None,
            &ModifiersState::default(),
            &one,
            true,
            false
        )
        .map(|bind| &bind.action),
        Some(Action::CloseWindow)
    ));

    let two = HashSet::from([p, r]);
    assert!(matches!(
        matching_keybind(
            &table,
            h,
            None,
            &ModifiersState::default(),
            &two,
            true,
            false
        )
        .map(|bind| &bind.action),
        Some(Action::ToggleFloating)
    ));
}

#[test]
fn latin_bind_matches_cyrillic_layout_alias() {
    let v = xkb::keysym_from_name("v", xkb::KEYSYM_CASE_INSENSITIVE);
    let cyrillic_em = xkb::keysym_from_name("Cyrillic_em", xkb::KEYSYM_CASE_INSENSITIVE);
    let table = [Keybind {
        mods: Default::default(),
        held_keysyms: Vec::new(),
        keysym: v,
        action: Action::CloseWindow,
        combo: String::new(),
        action_text: String::new(),
        hold: None,
        flags: Default::default(),
    }];
    let none = HashSet::new();

    assert!(matching_keybind(
        &table,
        cyrillic_em,
        Some(v),
        &ModifiersState::default(),
        &none,
        true,
        false,
    )
    .is_some());
    assert!(matching_keybind(
        &table,
        cyrillic_em,
        None,
        &ModifiersState::default(),
        &none,
        true,
        false,
    )
    .is_none());
}

#[test]
fn active_layout_bind_wins_over_latin_alias() {
    let v = xkb::keysym_from_name("v", xkb::KEYSYM_CASE_INSENSITIVE);
    let cyrillic_em = xkb::keysym_from_name("Cyrillic_em", xkb::KEYSYM_CASE_INSENSITIVE);
    let table = [
        Keybind {
            mods: Default::default(),
            held_keysyms: Vec::new(),
            keysym: cyrillic_em,
            action: Action::ToggleFullscreen,
            combo: String::new(),
            action_text: String::new(),
            hold: None,
            flags: Default::default(),
        },
        Keybind {
            mods: Default::default(),
            held_keysyms: Vec::new(),
            keysym: v,
            action: Action::CloseWindow,
            combo: String::new(),
            action_text: String::new(),
            hold: None,
            flags: Default::default(),
        },
    ];
    let none = HashSet::new();

    assert!(matches!(
        matching_keybind(
            &table,
            cyrillic_em,
            Some(v),
            &ModifiersState::default(),
            &none,
            true,
            false,
        )
        .map(|bind| &bind.action),
        Some(Action::ToggleFullscreen)
    ));
}

#[test]
fn interior_click_is_not_a_resize() {
    assert_eq!(
        floating_resize_edge(rect(), Point::from((200.0, 200.0)), 4.0),
        None
    );
}

#[test]
fn near_each_single_edge_hits_only_that_edge() {
    let r = rect();
    assert_eq!(
        floating_resize_edge(r, Point::from((101.0, 200.0)), 4.0),
        Some(ResizeEdge::LEFT)
    );
    assert_eq!(
        floating_resize_edge(r, Point::from((299.0, 200.0)), 4.0),
        Some(ResizeEdge::RIGHT)
    );
    assert_eq!(
        floating_resize_edge(r, Point::from((200.0, 101.0)), 4.0),
        Some(ResizeEdge::TOP)
    );
    assert_eq!(
        floating_resize_edge(r, Point::from((200.0, 299.0)), 4.0),
        Some(ResizeEdge::BOTTOM)
    );
}

#[test]
fn corner_hits_both_adjacent_edges() {
    assert_eq!(
        floating_resize_edge(rect(), Point::from((101.0, 101.0)), 4.0),
        Some(ResizeEdge::TOP_LEFT)
    );
    assert_eq!(
        floating_resize_edge(rect(), Point::from((299.0, 299.0)), 4.0),
        Some(ResizeEdge::BOTTOM_RIGHT)
    );
}

#[test]
fn stack_wheel_maps_mouse_notches_and_touchpad_pixels() {
    assert!((stack_wheel_delta(0.0, Some(120.0), 800.0) - 200.0).abs() < 1e-6);
    assert!((stack_wheel_delta(0.0, Some(-120.0), 800.0) + 200.0).abs() < 1e-6);
    assert!((stack_wheel_delta(10.0, None, 800.0) - 30.0).abs() < 1e-6);
}

#[test]
fn horizontal_workspace_swipe_moves_one_workspace_without_wrapping_zero() {
    assert_eq!(workspace_swipe_target(3, -220.0, 12.0, 200.0), Some(4));
    assert_eq!(workspace_swipe_target(3, 220.0, 12.0, 200.0), Some(2));
    assert_eq!(workspace_swipe_target(1, 220.0, 12.0, 200.0), None);
}

#[test]
fn short_or_vertical_workspace_swipe_is_ignored() {
    assert_eq!(workspace_swipe_target(3, 199.0, 0.0, 200.0), None);
    assert_eq!(workspace_swipe_target(3, 220.0, 300.0, 200.0), None);
}

#[test]
fn swim_advance_target_steps_by_one_each_direction() {
    assert_eq!(swim_advance_target(3, 1), (4, 1));
    assert_eq!(swim_advance_target(3, -1), (2, -1));
    assert_eq!(swim_advance_target(3, 0), (3, 0));
}

#[test]
fn swim_advance_target_refuses_to_step_down_into_the_scratchpad() {
    assert_eq!(swim_advance_target(1, -1), (1, 0));
    // A multi-step fling against the boundary lands exactly on the
    // edge, applying only the steps that fit.
    assert_eq!(swim_advance_target(2, -5), (1, -1));
}

#[test]
fn swim_advance_target_refuses_to_overflow_stepping_up() {
    assert_eq!(swim_advance_target(u32::MAX, 1), (u32::MAX, 0));
    assert_eq!(swim_advance_target(u32::MAX - 1, 3), (u32::MAX, 1));
}

#[test]
fn swim_advance_target_applies_multiple_steps_within_bounds() {
    assert_eq!(swim_advance_target(3, 3), (6, 3));
    assert_eq!(swim_advance_target(6, -3), (3, -3));
}

#[test]
fn swim_advance_target_extreme_advances_stop_at_the_boundary() {
    // M-46: a saturated gesture delta can produce an i32 extreme. The
    // old implementation looped `advances.unsigned_abs()` times, which
    // for these inputs would have taken far too long to run as a test
    // (or frozen the real event loop) instead of returning immediately.
    assert_eq!(swim_advance_target(u32::MAX - 2, i32::MAX), (u32::MAX, 2));
    assert_eq!(swim_advance_target(3, i32::MIN), (1, -2));
    // `current` implausibly close to `u32::MAX` with `advances ==
    // i32::MIN`: the defensive `i32::MAX` cap on `room` stops one step
    // short of the scratchpad boundary rather than risk overflowing
    // the `-(steps as i32)` cast: 4294967295 - i32::MAX == i32::MAX + 1.
    assert_eq!(
        swim_advance_target(u32::MAX, i32::MIN),
        (i32::MAX as u32 + 1, -(i32::MAX))
    );
}

#[test]
fn compositor_swipe_uses_the_dominant_axis() {
    assert_eq!(
        completed_swipe_direction(-240.0, 20.0, 200.0),
        Some(Direction::Left)
    );
    assert_eq!(
        completed_swipe_direction(20.0, 240.0, 200.0),
        Some(Direction::Down)
    );
    assert_eq!(completed_swipe_direction(199.0, 0.0, 200.0), None);
}

#[test]
fn consumed_pointer_press_suppresses_only_its_paired_release() {
    let mut suppressed = HashSet::new();
    let consumed = 0x110;
    let other = 0x111;

    suppressed.insert(consumed);
    assert!(!suppress_consumed_pointer_release(
        &mut suppressed,
        other,
        ButtonState::Released,
    ));
    assert!(suppress_consumed_pointer_release(
        &mut suppressed,
        consumed,
        ButtonState::Released,
    ));
    assert!(!suppress_consumed_pointer_release(
        &mut suppressed,
        consumed,
        ButtonState::Released,
    ));
}

#[test]
fn fresh_pointer_press_clears_stale_release_suppression() {
    let mut suppressed = HashSet::from([0x110]);
    assert!(!suppress_consumed_pointer_release(
        &mut suppressed,
        0x110,
        ButtonState::Pressed,
    ));
    assert!(!suppress_consumed_pointer_release(
        &mut suppressed,
        0x110,
        ButtonState::Released,
    ));
}

#[test]
fn modifier_move_commits_only_on_an_unlocked_successful_end() {
    assert!(modifier_move_completed(false, true));
    assert!(!modifier_move_completed(true, true));
    assert!(!modifier_move_completed(false, false));
    assert!(!modifier_move_completed(true, false));
}

fn parse_bind(combo: &str, action: &str) -> Keybind {
    crate::config::Config::test_keybind(combo, action)
}

#[test]
fn select_tap_hold_prefers_higher_helper_specificity() {
    let tap_plain = parse_bind("Super+Q", "close-window");
    let hold_plain = parse_bind("Super+Q:hold", "quit");
    let tap_helper = parse_bind("P+Super+Q", "toggle-floating");
    let hold_helper = parse_bind("P+Super+Q:hold", "toggle-fullscreen");

    // Tap only / hold only pass through untouched.
    let (t, h) = select_tap_hold(Some(&tap_plain), None);
    assert_eq!(t.map(|b| b.action_text.as_str()), Some("close-window"));
    assert!(h.is_none());

    let (t, h) = select_tap_hold(None, Some(&hold_plain));
    assert!(t.is_none());
    assert_eq!(h.map(|b| b.action_text.as_str()), Some("quit"));

    // Equal helper count keeps both active.
    let (t, h) = select_tap_hold(Some(&tap_plain), Some(&hold_plain));
    assert_eq!(t.map(|b| b.action_text.as_str()), Some("close-window"));
    assert_eq!(h.map(|b| b.action_text.as_str()), Some("quit"));

    let (t, h) = select_tap_hold(Some(&tap_helper), Some(&hold_helper));
    assert_eq!(t.map(|b| b.action_text.as_str()), Some("toggle-floating"));
    assert_eq!(h.map(|b| b.action_text.as_str()), Some("toggle-fullscreen"));

    // Strictly more helper keys on tap drops hold.
    let (t, h) = select_tap_hold(Some(&tap_helper), Some(&hold_plain));
    assert_eq!(t.map(|b| b.action_text.as_str()), Some("toggle-floating"));
    assert!(h.is_none());

    // Strictly more helper keys on hold drops tap.
    let (t, h) = select_tap_hold(Some(&tap_plain), Some(&hold_helper));
    assert!(t.is_none());
    assert_eq!(h.map(|b| b.action_text.as_str()), Some("toggle-fullscreen"));
}

fn mods(ctrl: bool, alt: bool, shift: bool, logo: bool) -> ModifiersState {
    ModifiersState {
        ctrl,
        alt,
        shift,
        logo,
        ..Default::default()
    }
}

fn sym(name: &str) -> smithay::input::keyboard::Keysym {
    xkb::keysym_from_name(name, xkb::KEYSYM_CASE_INSENSITIVE)
}

#[test]
fn press_matching_never_returns_a_release_bind_and_release_matching_only_does() {
    let table = [
        parse_bind("Super+P", "close-window"),
        parse_bind("Super+P:release", "toggle-floating"),
    ];
    let none = HashSet::new();
    let logo = mods(false, false, false, true);
    let press = matching_keybind(&table, sym("p"), None, &logo, &none, true, false).unwrap();
    assert_eq!(press.action_text, "close-window");
    let release = matching_release_bind(&table, sym("p"), None, &logo, &none, true, false).unwrap();
    assert_eq!(release.action_text, "toggle-floating");
    // Wrong modifiers arm nothing.
    let plain = mods(false, false, false, false);
    assert!(matching_release_bind(&table, sym("p"), None, &plain, &none, true, false).is_none());
}

#[test]
fn a_release_bind_on_a_modifier_key_ignores_extra_held_modifiers() {
    let table = [parse_bind("Alt_L:release", "close-window")];
    let none = HashSet::new();
    assert!(is_modifier_keysym(sym("Alt_L")));
    assert!(!is_modifier_keysym(sym("Tab")));
    // Pressing Alt_L makes alt true in the state; that is the key itself.
    let alt = mods(false, true, false, false);
    assert!(matching_release_bind(&table, sym("Alt_L"), None, &alt, &none, true, false).is_some());
    // Other held modifiers do not stop a bare modifier trigger from arming:
    // Shift held before Alt+Tab must still commit on the Alt release.
    let alt_shift = mods(false, true, true, false);
    assert!(
        matching_release_bind(&table, sym("Alt_L"), None, &alt_shift, &none, true, false).is_some()
    );
    // A bind that names a modifier needs it held.
    let named = [parse_bind("Super+Alt_L:release", "close-window")];
    assert!(matching_release_bind(&named, sym("Alt_L"), None, &alt, &none, true, false).is_none());
    let super_alt = mods(false, true, false, true);
    assert!(
        matching_release_bind(&named, sym("Alt_L"), None, &super_alt, &none, true, false).is_some()
    );
    // Alt_R is a different key.
    assert!(matching_release_bind(&table, sym("Alt_R"), None, &alt, &none, true, false).is_none());
}

#[test]
fn locked_only_keeps_binds_that_opted_in() {
    let table = [
        parse_bind("XF86AudioMute", "close-window"),
        parse_bind("XF86AudioRaiseVolume:locked", "toggle-floating"),
        parse_bind("XF86AudioLowerVolume:release:locked", "toggle-fullscreen"),
    ];
    let none = HashSet::new();
    let plain = mods(false, false, false, false);
    let find = |name: &str, locked_only| {
        matching_keybind_locked(
            &table,
            sym(name),
            None,
            &plain,
            &none,
            true,
            false,
            locked_only,
        )
    };
    assert!(find("XF86AudioMute", false).is_some());
    assert!(find("XF86AudioMute", true).is_none());
    assert!(find("XF86AudioRaiseVolume", true).is_some());
    // The release bind is not a press bind, locked or not.
    assert!(find("XF86AudioLowerVolume", false).is_none());
    let release = |locked_only| {
        matching_release_bind(
            &table,
            sym("XF86AudioLowerVolume"),
            None,
            &plain,
            &none,
            true,
            locked_only,
        )
    };
    assert!(release(true).is_some());
    assert!(release(false).is_some());
}
