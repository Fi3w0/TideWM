use smithay::utils::Size;

use super::letterbox;

fn fit(canvas: (i32, i32), content: (i32, i32)) -> ((f64, f64), (f64, f64)) {
    let (loc, size) = letterbox(canvas.into(), Size::from(content)).unwrap();
    ((loc.x, loc.y), (size.w, size.h))
}

#[test]
fn same_aspect_fills_the_canvas() {
    // 2560x1440 onto 1920x1080: no bars.
    assert_eq!(
        fit((1920, 1080), (2560, 1440)),
        ((0.0, 0.0), (1920.0, 1080.0))
    );
}

#[test]
fn wider_canvas_gets_bars_left_and_right() {
    // A 16:9 picture on a 21:9 monitor.
    let (loc, size) = fit((3440, 1440), (1920, 1080));
    assert_eq!(size, (2560.0, 1440.0));
    assert_eq!(loc, (440.0, 0.0));
}

#[test]
fn taller_canvas_gets_bars_above_and_below() {
    // A 16:9 picture on a rotated 9:16 monitor.
    let (loc, size) = fit((1080, 1920), (1920, 1080));
    assert_eq!(size, (1080.0, 607.5));
    assert_eq!(loc.0, 0.0);
    assert_eq!(loc.1, ((1920.0 - 607.5) / 2.0_f64).round());
}

#[test]
fn small_content_scales_up_and_empty_sizes_are_refused() {
    assert_eq!(fit((1920, 1080), (960, 540)).1, (1920.0, 1080.0));
    assert!(letterbox((0, 1080).into(), Size::from((10, 10))).is_none());
    assert!(letterbox((1920, 1080).into(), Size::from((0, 10))).is_none());
}
