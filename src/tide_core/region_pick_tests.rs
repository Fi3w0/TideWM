use super::*;

fn output() -> Rectangle<i32, Logical> {
    Rectangle::new((1920, 0).into(), (1280, 720).into())
}

fn drag(from: (f64, f64), to: (f64, f64)) -> RegionDrag {
    let mut drag = RegionDrag::start("OUT-1".into(), output(), from.into());
    drag.update(to.into());
    drag
}

#[test]
fn a_drag_gives_an_output_local_rect_in_either_direction() {
    let forward = drag((1960.0, 30.0), (2280.0, 230.0));
    assert_eq!(
        forward.rect(),
        Rectangle::new((40, 30).into(), (320, 200).into())
    );
    let backward = drag((2280.0, 230.0), (1960.0, 30.0));
    assert_eq!(backward.rect(), forward.rect());
}

#[test]
fn the_far_corner_stays_on_the_output_the_drag_started_on() {
    // Dragging off to the left output and below the bottom edge.
    let clamped = drag((2000.0, 600.0), (100.0, 5000.0));
    assert_eq!(
        clamped.rect(),
        Rectangle::new((0, 600).into(), (80, 120).into())
    );
    // The right and bottom edges take in the last pixel.
    let whole = drag((1920.0, 0.0), (9999.0, 9999.0));
    assert_eq!(
        whole.rect(),
        Rectangle::new((0, 0).into(), (1280, 720).into())
    );
}

#[test]
fn a_click_without_motion_is_not_a_region() {
    let click = drag((2000.4, 100.2), (2000.9, 100.7));
    assert_eq!(click.rect().size, (0, 0).into());
    assert!(click.picked().is_none());
    // A thin line is not a region either.
    assert!(drag((2000.0, 100.0), (2300.0, 100.5)).picked().is_none());
}

#[test]
fn non_finite_positions_fall_back_to_the_output_corner() {
    let mut odd = RegionDrag::start("OUT-1".into(), output(), (f64::NAN, 50.0).into());
    assert_eq!(odd.anchor, (1920.0, 50.0).into());
    odd.update((2020.0, f64::INFINITY).into());
    assert_eq!(odd.rect(), Rectangle::new((0, 0).into(), (100, 50).into()));
}

#[test]
fn the_reply_carries_local_and_layout_positions() {
    let picked = drag((1960.0, 30.0), (2280.0, 230.0)).picked().unwrap();
    assert_eq!(
        picked.to_json(),
        serde_json::json!({
            "output": "OUT-1",
            "x": 40, "y": 30, "width": 320, "height": 200,
            "layout_x": 1960, "layout_y": 30,
        })
    );
}
