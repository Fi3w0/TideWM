use super::*;

/// A frame of one BGRA colour.
fn solid(width: u32, height: u32, bgra: [u8; 4]) -> ScreencastFrame {
    ScreencastFrame {
        pixels: bgra.repeat((width * height) as usize),
        width,
        height,
        stride: width * 4,
    }
}

fn place(x: i32, y: i32, width: i32, height: i32, scale: f64) -> Placement {
    Placement {
        x,
        y,
        width,
        height,
        scale,
    }
}

fn pixel(canvas: &Canvas, x: u32, y: u32) -> [u8; 3] {
    let at = ((y * canvas.width + x) * 3) as usize;
    [canvas.rgb[at], canvas.rgb[at + 1], canvas.rgb[at + 2]]
}

#[test]
fn one_output_keeps_its_pixels_and_swaps_bgra_to_rgb() {
    let shot = (solid(4, 2, [10, 20, 30, 0]), place(0, 0, 4, 2, 1.0));
    let canvas = compose(vec![shot]).unwrap();
    assert_eq!((canvas.width, canvas.height), (4, 2));
    assert_eq!(canvas.rgb.len(), 4 * 2 * 3);
    assert_eq!(pixel(&canvas, 3, 1), [30, 20, 10]);
}

#[test]
fn a_fractional_scale_output_is_not_resampled_alone() {
    // 1.25 scale: 8 logical columns are 10 pixels, and stay 10.
    let shot = (solid(10, 6, [1, 2, 3, 255]), place(0, 0, 8, 5, 1.25));
    let canvas = compose(vec![shot]).unwrap();
    assert_eq!((canvas.width, canvas.height), (10, 6));
}

#[test]
fn side_by_side_outputs_follow_the_layout_with_negative_origins() {
    let left = (solid(4, 2, [0, 0, 255, 255]), place(-4, 0, 4, 2, 1.0));
    let right = (solid(4, 2, [255, 0, 0, 255]), place(0, 0, 4, 2, 1.0));
    let canvas = compose(vec![right, left]).unwrap();
    assert_eq!((canvas.width, canvas.height), (8, 2));
    assert_eq!(pixel(&canvas, 0, 0), [255, 0, 0]);
    assert_eq!(pixel(&canvas, 7, 1), [0, 0, 255]);
}

#[test]
fn a_lower_scale_output_is_resampled_to_the_highest_scale() {
    let sharp = (solid(8, 8, [0, 255, 0, 255]), place(0, 0, 4, 4, 2.0));
    let plain = (solid(4, 4, [0, 0, 255, 255]), place(4, 0, 4, 4, 1.0));
    let canvas = compose(vec![sharp, plain]).unwrap();
    assert_eq!((canvas.width, canvas.height), (16, 8));
    assert_eq!(pixel(&canvas, 3, 3), [0, 255, 0]);
    assert_eq!(pixel(&canvas, 12, 4), [255, 0, 0]);
}

#[test]
fn gaps_between_outputs_are_black() {
    let top = (solid(2, 2, [9, 9, 9, 255]), place(0, 0, 2, 2, 1.0));
    let low = (solid(2, 2, [9, 9, 9, 255]), place(4, 4, 2, 2, 1.0));
    let canvas = compose(vec![top, low]).unwrap();
    assert_eq!((canvas.width, canvas.height), (6, 6));
    assert_eq!(pixel(&canvas, 3, 3), [0, 0, 0]);
    assert_eq!(pixel(&canvas, 5, 5), [9, 9, 9]);
}

#[test]
fn frames_with_a_padded_stride_are_read_row_by_row() {
    let mut frame = solid(2, 2, [1, 2, 3, 255]);
    frame.stride = 12;
    frame.pixels = vec![[1, 2, 3, 255], [1, 2, 3, 255], [7, 7, 7, 7]]
        .into_iter()
        .chain(vec![[4, 5, 6, 255], [4, 5, 6, 255], [7, 7, 7, 7]])
        .flatten()
        .collect();
    let canvas = compose(vec![(frame, place(0, 0, 2, 2, 1.0))]).unwrap();
    assert_eq!(pixel(&canvas, 1, 0), [3, 2, 1]);
    assert_eq!(pixel(&canvas, 1, 1), [6, 5, 4]);
}

#[test]
fn bad_input_is_refused() {
    assert!(compose(Vec::new()).is_err());
    let mut short = solid(4, 4, [0; 4]);
    short.pixels.truncate(10);
    assert!(compose(vec![(short, place(0, 0, 4, 4, 1.0))]).is_err());
    let bad_scale = (solid(2, 2, [0; 4]), place(0, 0, 2, 2, f64::NAN));
    assert!(compose(vec![bad_scale]).is_err());
    let empty = (solid(2, 2, [0; 4]), place(0, 0, 0, 2, 1.0));
    assert!(compose(vec![empty]).is_err());
}

#[test]
fn a_picture_past_the_limits_is_refused_before_allocating() {
    let far = place(20000, 0, 2, 2, 1.0);
    let shots = vec![
        (solid(2, 2, [0; 4]), place(0, 0, 2, 2, 1.0)),
        (solid(2, 2, [0; 4]), far),
    ];
    assert!(compose(shots)
        .unwrap_err()
        .contains("larger than the limit"));
}

#[test]
fn fractional_scale_neighbours_abut_with_no_seam() {
    // 2560x1440 at 1.5 is 1707x960 logical (1706.67 rounds up), so the
    // right-hand output starts at logical x 1707, which is 2560.5 pixels.
    let left = (solid(2560, 4, [0, 0, 255, 255]), place(0, 0, 1707, 3, 1.5));
    let right = (
        solid(2560, 4, [255, 0, 0, 255]),
        place(1707, 0, 1707, 3, 1.5),
    );
    let canvas = compose(vec![left, right]).unwrap();
    assert_eq!(canvas.width, 5121);
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let colour = pixel(&canvas, x, y);
            assert!(
                colour == [255, 0, 0] || colour == [0, 0, 255],
                "black seam at {x},{y}"
            );
        }
    }
    // The left output keeps its own pixels up to the shared edge.
    assert_eq!(pixel(&canvas, 2560, 0), [255, 0, 0]);
    assert_eq!(pixel(&canvas, 2561, 0), [0, 0, 255]);
}

#[test]
fn a_crop_keeps_the_pixels_of_its_rectangle() {
    // A 4x3 frame whose pixel (x, y) has blue `10 * y + x`.
    let mut frame = solid(4, 3, [0, 0, 0, 255]);
    for y in 0..3 {
        for x in 0..4 {
            frame.pixels[(y * 4 + x) * 4] = (10 * y + x) as u8;
        }
    }
    let canvas = crop(
        &frame,
        Crop {
            x: 1,
            y: 1,
            width: 2,
            height: 2,
        },
    )
    .unwrap();
    assert_eq!((canvas.width, canvas.height), (2, 2));
    assert_eq!(pixel(&canvas, 0, 0), [0, 0, 11]);
    assert_eq!(pixel(&canvas, 1, 1), [0, 0, 22]);
}

#[test]
fn a_crop_outside_the_frame_fails() {
    let frame = solid(4, 3, [0, 0, 0, 255]);
    for (x, y, width, height) in [
        (3, 0, 2, 1),
        (0, 2, 1, 2),
        (-1, 0, 1, 1),
        (0, 0, 0, 1),
        (0, 0, 1, 0),
        (0, 0, 5, 1),
        (i32::MAX, 0, 1, 1),
    ] {
        let region = Crop {
            x,
            y,
            width,
            height,
        };
        assert!(crop(&frame, region).is_err(), "{region:?}");
    }
    // A padded stride is walked row by row.
    let mut padded = solid(2, 2, [1, 2, 3, 255]);
    padded.stride = 12;
    padded.pixels = vec![9; 24];
    padded.pixels[12..16].copy_from_slice(&[5, 6, 7, 255]);
    let canvas = crop(
        &padded,
        Crop {
            x: 0,
            y: 1,
            width: 1,
            height: 1,
        },
    )
    .unwrap();
    assert_eq!(pixel(&canvas, 0, 0), [7, 6, 5]);
}
