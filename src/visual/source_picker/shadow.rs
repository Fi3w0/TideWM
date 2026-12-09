//! The panel's soft drop shadow: a Gaussian blur of the panel's box, 24
//! logical pixels down, 64 wide, at half opacity, as the mockup's CSS
//! `box-shadow: 0 24px 64px rgba(0, 0, 0, 0.5)`.
//!
//! A blur that wide has no detail worth full resolution, so the shadow is
//! computed once per picker at a quarter of the logical size and the GPU
//! stretches it. It depends only on the panel's size, not on the scale.

use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    utils::Transform,
};

use super::geometry::Rect;

const OFFSET_Y: i32 = 24;
/// CSS blur radius; the Gaussian's sigma is half of it.
const BLUR: i32 = 64;
const OPACITY: f32 = 0.5;
/// Logical pixels per shadow pixel.
const STEP: i32 = 4;

/// The shadow buffer with its size in pixels, and the panel-local
/// logical rect it covers.
pub(crate) fn build(panel: (i32, i32)) -> ((MemoryRenderBuffer, (i32, i32)), Rect) {
    let area = Rect::new(
        -BLUR,
        OFFSET_Y - BLUR,
        panel.0 + BLUR * 2,
        panel.1 + BLUR * 2,
    );
    let (w, h) = ((area.w + STEP - 1) / STEP, (area.h + STEP - 1) / STEP);
    let sigma = BLUR as f32 / 2.0;
    let (half_w, half_h) = (panel.0 as f32 / 2.0, panel.1 as f32 / 2.0);
    let (cx, cy) = (half_w, half_h + OFFSET_Y as f32);
    // A box convolved with a Gaussian is separable: the product of two
    // one-dimensional edge falloffs.
    let falloff = |d: f32, half: f32| {
        let k = std::f32::consts::SQRT_2 * sigma;
        0.5 * (erf((half - d) / k) + erf((half + d) / k))
    };
    let column: Vec<f32> = (0..h)
        .map(|y| {
            falloff(
                ((area.y + y * STEP) as f32 + STEP as f32 / 2.0 - cy).abs(),
                half_h,
            )
        })
        .collect();
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for x in 0..w {
        let fx = falloff(
            ((area.x + x * STEP) as f32 + STEP as f32 / 2.0 - cx).abs(),
            half_w,
        );
        for (y, fy) in column.iter().enumerate() {
            let alpha = (OPACITY * fx * fy * 255.0).round().clamp(0.0, 255.0) as u8;
            // Premultiplied black: only alpha.
            pixels[(y * w as usize + x as usize) * 4 + 3] = alpha;
        }
    }
    let buffer = MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (w, h),
        1,
        Transform::Normal,
        None,
    );
    (
        (buffer, (w, h)),
        Rect::new(area.x, area.y, w * STEP, h * STEP),
    )
}

/// Abramowitz and Stegun 7.1.26, good to 1.5e-7: plenty for a shadow.
fn erf(x: f32) -> f32 {
    let sign = x.signum();
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let poly = t
        * (0.254_829_6
            + t * (-0.284_496_74 + t * (1.421_413_7 + t * (-1.453_152_1 + t * 1.061_405_4))));
    sign * (1.0 - poly * (-x * x).exp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erf_matches_known_values() {
        assert!(erf(0.0).abs() < 1e-6);
        assert!((erf(1.0) - 0.842_700_8).abs() < 1e-5);
        assert!((erf(-2.0) + 0.995_322_3).abs() < 1e-5);
    }

    #[test]
    fn the_shadow_covers_the_panel_with_room_for_the_blur() {
        let (_, area) = build((920, 600));
        assert!(area.x <= -BLUR && area.y <= OFFSET_Y - BLUR);
        assert!(area.right() >= 920 + BLUR && area.bottom() >= 600 + OFFSET_Y + BLUR);
    }
}
