use super::*;

#[test]
fn a_whole_notch_is_one_step_in_its_direction() {
    let mut wheel = WheelSteps::default();
    assert_eq!(wheel.push(-120.0, 0.0, 0), vec![(WheelDirection::Up, 1)]);
    assert_eq!(wheel.push(120.0, 0.0, 10), vec![(WheelDirection::Down, 1)]);
    assert_eq!(wheel.push(0.0, 120.0, 20), vec![(WheelDirection::Right, 1)]);
    assert_eq!(wheel.push(0.0, -120.0, 30), vec![(WheelDirection::Left, 1)]);
}

#[test]
fn high_resolution_fractions_add_up_to_steps() {
    let mut wheel = WheelSteps::default();
    for t in 0..3 {
        assert!(wheel.push(-30.0, 0.0, t).is_empty());
    }
    assert_eq!(wheel.push(-30.0, 0.0, 3), vec![(WheelDirection::Up, 1)]);
    assert!(wheel.push(-30.0, 0.0, 4).is_empty());
}

#[test]
fn touchpad_pixels_count_fifteen_to_a_notch() {
    let mut wheel = WheelSteps::default();
    assert!(wheel.push(14.0 * PIXEL_TO_V120, 0.0, 0).is_empty());
    assert_eq!(
        wheel.push(1.0 * PIXEL_TO_V120, 0.0, 1),
        vec![(WheelDirection::Down, 1)]
    );
}

#[test]
fn one_big_event_yields_several_steps_up_to_the_cap() {
    let mut wheel = WheelSteps::default();
    assert_eq!(wheel.push(360.0, 0.0, 0), vec![(WheelDirection::Down, 3)]);
    assert_eq!(
        wheel.push(120.0 * 100.0, 0.0, 1),
        vec![(WheelDirection::Down, 8)]
    );
    // The excess of the capped event is gone, not queued.
    assert!(wheel.push(1.0, 0.0, 2).is_empty());
}

#[test]
fn reversing_direction_drops_the_half_step() {
    let mut wheel = WheelSteps::default();
    assert!(wheel.push(100.0, 0.0, 0).is_empty());
    assert!(wheel.push(-100.0, 0.0, 1).is_empty());
    assert_eq!(wheel.push(-20.0, 0.0, 2), vec![(WheelDirection::Up, 1)]);
}

#[test]
fn an_abandoned_half_step_goes_stale() {
    let mut wheel = WheelSteps::default();
    assert!(wheel.push(100.0, 0.0, 0).is_empty());
    assert!(wheel.push(100.0, 0.0, 5_000).is_empty());
    assert_eq!(
        wheel.push(20.0, 0.0, 5_010),
        vec![(WheelDirection::Down, 1)]
    );
}

#[test]
fn both_axes_can_step_in_one_event_and_junk_is_ignored() {
    let mut wheel = WheelSteps::default();
    assert_eq!(
        wheel.push(120.0, -120.0, 0),
        vec![(WheelDirection::Down, 1), (WheelDirection::Left, 1)]
    );
    assert!(wheel.push(f64::NAN, f64::INFINITY, 1).is_empty());
    assert!(wheel.push(0.0, 0.0, 2).is_empty());
}
