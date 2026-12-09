use super::*;

fn at(x: f64, y: f64) -> Point<f64, Logical> {
    Point::from((x, y))
}

#[test]
fn stream_pixels_scale_and_round_to_the_nearest_pixel() {
    assert_eq!(
        stream_pixel(at(10.0, 20.0), 1.0, (100, 100)),
        Some((10, 20))
    );
    assert_eq!(
        stream_pixel(at(10.0, 20.0), 2.0, (100, 100)),
        Some((20, 40))
    );
    assert_eq!(
        stream_pixel(at(10.2, 20.6), 1.0, (100, 100)),
        Some((10, 21))
    );
    assert_eq!(stream_pixel(at(1.0, 1.0), 1.5, (100, 100)), Some((2, 2)));
}

#[test]
fn pixels_outside_the_stream_are_not_shown() {
    assert_eq!(stream_pixel(at(0.0, 0.0), 1.0, (10, 10)), Some((0, 0)));
    assert_eq!(stream_pixel(at(9.0, 9.0), 1.0, (10, 10)), Some((9, 9)));
    assert_eq!(stream_pixel(at(10.0, 5.0), 1.0, (10, 10)), None);
    assert_eq!(stream_pixel(at(5.0, 10.0), 1.0, (10, 10)), None);
    assert_eq!(stream_pixel(at(-1.0, 5.0), 1.0, (10, 10)), None);
    assert_eq!(stream_pixel(at(5.0, -0.6), 1.0, (10, 10)), None);
    // A hair below zero rounds to pixel 0.
    assert_eq!(stream_pixel(at(-0.4, 5.0), 1.0, (10, 10)), Some((0, 5)));
}

#[test]
fn non_finite_positions_are_not_shown() {
    assert_eq!(stream_pixel(at(f64::NAN, 1.0), 1.0, (10, 10)), None);
    assert_eq!(stream_pixel(at(1.0, f64::INFINITY), 1.0, (10, 10)), None);
    assert_eq!(stream_pixel(at(1.0, 1.0), f64::NAN, (10, 10)), None);
}
