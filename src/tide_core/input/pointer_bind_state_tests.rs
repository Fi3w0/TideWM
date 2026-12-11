use super::*;

const MIDDLE: u32 = 0x112;
const SIDE: u32 = 0x113;
const T: f64 = 8.0;

fn armed(
    click: Option<&'static str>,
    drag: Option<&'static str>,
    release: Option<&'static str>,
) -> Armed<&'static str> {
    Armed {
        click,
        drag,
        release,
    }
}

#[test]
fn empty_armed_is_not_consumed_and_leaves_no_state() {
    let mut machine: PointerBindMachine<&'static str> = PointerBindMachine::default();
    assert!(!machine.press(MIDDLE, (0.0, 0.0), Armed::default()));
    assert_eq!(machine.pending_button(), None);
    assert_eq!(machine.release(MIDDLE), None);
}

#[test]
fn click_fires_on_release_without_movement() {
    let mut machine = PointerBindMachine::default();
    assert!(machine.press(MIDDLE, (10.0, 10.0), armed(Some("click"), None, None)));
    assert_eq!(machine.motion((12.0, 13.0), T), None);
    assert_eq!(machine.release(MIDDLE), Some(vec!["click"]));
    assert_eq!(machine.pending_button(), None);
}

#[test]
fn click_is_dropped_after_moving_past_the_threshold() {
    let mut machine = PointerBindMachine::default();
    assert!(machine.press(MIDDLE, (0.0, 0.0), armed(Some("click"), None, None)));
    assert_eq!(machine.motion((20.0, 0.0), T), None);
    assert_eq!(
        machine.motion((0.0, 0.0), T),
        None,
        "coming back does not undo it"
    );
    assert_eq!(machine.release(MIDDLE), Some(vec![]));
}

#[test]
fn movement_exactly_at_the_threshold_does_not_count() {
    let mut machine = PointerBindMachine::default();
    assert!(machine.press(MIDDLE, (0.0, 0.0), armed(Some("click"), Some("drag"), None)));
    assert_eq!(machine.motion((8.0, 0.0), T), None);
    assert_eq!(
        machine.motion((6.0, 6.0), T),
        Some("drag"),
        "8.49 px is past 8"
    );
    let mut machine = PointerBindMachine::default();
    assert!(machine.press(MIDDLE, (0.0, 0.0), armed(Some("click"), None, None)));
    assert_eq!(machine.motion((0.0, 8.0), T), None);
    assert_eq!(machine.release(MIDDLE), Some(vec!["click"]));
}

#[test]
fn drag_fires_once_at_the_crossing() {
    let mut machine = PointerBindMachine::default();
    assert!(machine.press(MIDDLE, (0.0, 0.0), armed(None, Some("drag"), None)));
    assert!(!machine.drag_fired());
    assert_eq!(machine.motion((3.0, 0.0), T), None);
    assert_eq!(machine.motion((30.0, 0.0), T), Some("drag"));
    assert!(machine.drag_fired());
    assert_eq!(machine.motion((60.0, 0.0), T), None);
    assert_eq!(machine.release(MIDDLE), Some(vec![]));
}

#[test]
fn click_then_release_fire_in_that_order() {
    let mut machine = PointerBindMachine::default();
    assert!(machine.press(
        MIDDLE,
        (0.0, 0.0),
        armed(Some("click"), Some("drag"), Some("release"))
    ));
    assert_eq!(machine.release(MIDDLE), Some(vec!["click", "release"]));
}

#[test]
fn release_bind_fires_after_a_drag() {
    let mut machine = PointerBindMachine::default();
    assert!(machine.press(
        MIDDLE,
        (0.0, 0.0),
        armed(Some("click"), Some("drag"), Some("release"))
    ));
    assert_eq!(machine.motion((50.0, 0.0), T), Some("drag"));
    assert_eq!(machine.release(MIDDLE), Some(vec!["release"]));
}

#[test]
fn second_bound_press_is_not_consumed_and_does_not_disturb_the_first() {
    let mut machine = PointerBindMachine::default();
    assert!(machine.press(MIDDLE, (0.0, 0.0), armed(Some("first"), None, None)));
    assert!(!machine.press(SIDE, (5.0, 5.0), armed(Some("second"), None, None)));
    assert_eq!(machine.pending_button(), Some(MIDDLE));
    assert_eq!(machine.release(SIDE), None);
    assert_eq!(machine.release(MIDDLE), Some(vec!["first"]));
}

#[test]
fn release_of_an_unrelated_button_keeps_the_pending_press() {
    let mut machine = PointerBindMachine::default();
    assert!(machine.press(MIDDLE, (0.0, 0.0), armed(Some("click"), None, None)));
    assert_eq!(machine.release(SIDE), None);
    assert_eq!(machine.pending_button(), Some(MIDDLE));
}

#[test]
fn cancel_returns_the_button_and_drops_the_actions() {
    let mut machine = PointerBindMachine::default();
    assert!(machine.press(MIDDLE, (0.0, 0.0), armed(Some("click"), None, Some("rel"))));
    assert_eq!(machine.cancel(), Some(MIDDLE));
    assert_eq!(machine.release(MIDDLE), None);
    assert_eq!(machine.cancel(), None);
}

#[test]
fn motion_and_drag_state_without_a_press_are_inert() {
    let mut machine: PointerBindMachine<&'static str> = PointerBindMachine::default();
    assert_eq!(machine.motion((100.0, 100.0), T), None);
    assert!(!machine.drag_fired());
}
