use smithay::utils::Rectangle;

#[cfg(feature = "screencast")]
#[test]
fn crop_frame_copies_only_the_rect_rows() {
    use super::crop_frame;
    // 4x3 image whose every byte of pixel (x, y) is 10 * y + x.
    let mut pixels = Vec::new();
    for y in 0..3u8 {
        for x in 0..4u8 {
            pixels.extend_from_slice(&[10 * y + x; 4]);
        }
    }
    let cropped = crop_frame(&pixels, 4, Rectangle::new((1, 1).into(), (2, 2).into())).unwrap();
    let firsts: Vec<u8> = cropped
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[0])
        .collect();
    assert_eq!(firsts, vec![11, 12, 21, 22]);
}

#[cfg(feature = "screencast")]
#[test]
fn crop_frame_rejects_a_rect_outside_the_image() {
    use super::crop_frame;
    let pixels = vec![0u8; 4 * 4 * 3];
    assert!(crop_frame(&pixels, 4, Rectangle::new((3, 0).into(), (2, 1).into())).is_none());
    assert!(crop_frame(&pixels, 4, Rectangle::new((0, 2).into(), (1, 2).into())).is_none());
    assert!(crop_frame(&pixels, 4, Rectangle::new((-1, 0).into(), (1, 1).into())).is_none());
    assert_eq!(
        crop_frame(&pixels, 4, Rectangle::from_size((4, 3).into()))
            .unwrap()
            .len(),
        pixels.len()
    );
}

#[test]
fn a_logical_region_scales_into_buffer_pixels() {
    use smithay::output::{Mode, Output, PhysicalProperties, Scale, Subpixel};
    let output = Output::new(
        "region-test".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "test".to_string(),
            model: "test".to_string(),
            serial_number: "test".to_string(),
        },
    );
    output.change_current_state(
        Some(Mode {
            size: (2000, 1000).into(),
            refresh: 60_000,
        }),
        None,
        Some(Scale::Fractional(2.0)),
        None,
    );
    assert_eq!(
        super::output_capture_rect(
            &output,
            Some(Rectangle::new((10, 20).into(), (100, 50).into()))
        ),
        Some(Rectangle::new((20, 40).into(), (200, 100).into()))
    );
    // Clamped to the 1000x500 logical output.
    assert_eq!(
        super::output_capture_rect(
            &output,
            Some(Rectangle::new((950, 0).into(), (100, 50).into()))
        ),
        Some(Rectangle::new((1900, 0).into(), (100, 100).into()))
    );
}

#[cfg(feature = "screencast")]
#[test]
fn a_region_frame_blacks_out_an_overlapping_excluded_rect() {
    use super::screencast_pixels;
    // 6x4 white output; a blocked layer covers x 0..3, y 1..3.
    let pixels = vec![255u8; 6 * 4 * 4];
    let excluded = [Rectangle::new((0, 1).into(), (3, 2).into())];
    // The region is x 2..5, y 0..3: its column 0 (output x 2) rows 1..3
    // fall under the layer.
    let region = Rectangle::new((2, 0).into(), (3, 3).into());
    let frame = screencast_pixels(&pixels, (6, 4).into(), region, &excluded).unwrap();
    assert_eq!(frame.len(), 3 * 3 * 4);
    let black: Vec<bool> = frame
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel == &[0, 0, 0, 255])
        .collect();
    #[rustfmt::skip]
    let expected = vec![
        false, false, false,
        true, false, false,
        true, false, false,
    ];
    assert_eq!(black, expected);

    // A whole-output frame blacks out the full layer.
    let full = Rectangle::from_size((6, 4).into());
    let frame = screencast_pixels(&pixels, (6, 4).into(), full, &excluded).unwrap();
    let blacked = frame
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| *pixel == &[0, 0, 0, 255])
        .count();
    assert_eq!(blacked, 6);
    // A region off the readback is no frame.
    let outside = Rectangle::new((5, 0).into(), (3, 3).into());
    assert!(screencast_pixels(&pixels, (6, 4).into(), outside, &excluded).is_none());
}
