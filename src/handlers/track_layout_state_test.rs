//! Per-window XKB layout tracking (`input { track_layout = window }`):
//! each window remembers its own layout group across focus changes, so
//! typing Russian in one window and English in another needs no manual
//! switch when focus moves.

use super::engine_transition_test::run_isolated_in;
use super::floating_placement_test::Fixture;
use smithay::input::keyboard::Layout;

const CONFIG: &str = "engine = classic\n\
                      welcome_hint = false\n\
                      water_effects = false\n\
                      gaps = 0\n\
                      animations {\n\
                       enabled = false\n\
                      }\n\
                      input {\n\
                       xkb_layout = \"us,ru\"\n\
                       track_layout = window\n\
                      }\n";

/// The keyboard's active layout group.
fn active_layout(fixture: &mut Fixture) -> u32 {
    let keyboard = fixture.state.seat.get_keyboard().unwrap();
    keyboard.with_xkb_state(&mut fixture.state, |context| {
        context.xkb().lock().unwrap().active_layout().0
    })
}

/// Layout groups in the keymap; the test needs both configured ones.
fn layout_count(fixture: &mut Fixture) -> usize {
    let keyboard = fixture.state.seat.get_keyboard().unwrap();
    keyboard.with_xkb_state(&mut fixture.state, |context| {
        context.xkb().lock().unwrap().layouts().count()
    })
}

fn set_layout(fixture: &mut Fixture, layout: u32) {
    let keyboard = fixture.state.seat.get_keyboard().unwrap();
    keyboard.with_xkb_state(&mut fixture.state, |mut context| {
        context.set_layout(Layout(layout));
    });
}

#[test]
fn focus_changes_store_and_restore_each_windows_layout() {
    if run_isolated_in(
        module_path!(),
        "focus_changes_store_and_restore_each_windows_layout",
        CONFIG,
        "track layout restored",
    ) {
        return;
    }
    let mut fixture = super::engine_transition_test::two_output_fixture();
    assert_eq!(
        layout_count(&mut fixture),
        2,
        "the test keymap needs both configured layouts"
    );

    // Mapping focuses each window in turn, so B ends up focused.
    let a = fixture.window("a", None, (400, 300));
    let b = fixture.window("b", None, (400, 300));
    let surface_a = fixture.surface(a);
    let surface_b = fixture.surface(b);
    assert_eq!(
        fixture.state.focused_window_surface(),
        Some(surface_b.clone())
    );

    // Type Russian in B, then focus A: A starts at the first layout.
    assert_eq!(active_layout(&mut fixture), 0);
    set_layout(&mut fixture, 1);
    fixture.state.activate_toplevel(&surface_a);
    assert_eq!(
        active_layout(&mut fixture),
        0,
        "focusing A must restore A's own (never-set, first) layout"
    );

    // Back to B: its remembered Russian layout returns.
    fixture.state.activate_toplevel(&surface_b);
    assert_eq!(
        active_layout(&mut fixture),
        1,
        "focusing B must restore B's saved layout"
    );

    // The layout-changed announcement follows the focus-driven switch.
    assert!(fixture
        .state
        .input
        .keyboard_layout_state
        .as_ref()
        .is_some_and(|(group, _)| *group == 1));
    println!("track layout restored");
}

#[test]
fn focus_moving_to_no_window_keeps_the_active_layout() {
    if run_isolated_in(
        module_path!(),
        "focus_moving_to_no_window_keeps_the_active_layout",
        CONFIG,
        "track layout kept without a window",
    ) {
        return;
    }
    let mut fixture = super::engine_transition_test::two_output_fixture();
    let a = fixture.window("a", None, (400, 300));
    let b = fixture.window("b", None, (400, 300));
    let surface_a = fixture.surface(a);
    let surface_b = fixture.surface(b);

    // Russian in B, then focus leaves every window (a launcher layer, the
    // lock screen or empty focus all resolve to this): the layout stays.
    set_layout(&mut fixture, 1);
    fixture.state.forget_window_focus(&surface_b);
    fixture
        .state
        .reconcile_keyboard_focus(smithay::utils::SERIAL_COUNTER.next_serial());
    assert_eq!(fixture.state.focused_window_surface(), None);
    assert_eq!(
        active_layout(&mut fixture),
        1,
        "moving focus to no window must keep the current layout"
    );

    // The next window still gets its own layout, and B's was remembered.
    fixture.state.activate_toplevel(&surface_a);
    assert_eq!(active_layout(&mut fixture), 0);
    fixture.state.activate_toplevel(&surface_b);
    assert_eq!(active_layout(&mut fixture), 1);
    println!("track layout kept without a window");
}
