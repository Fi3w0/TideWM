//! The split ratio clamp shared by the Classic tiling layouts.

/// Lowest and highest ratio a split may take while a child is still visible.
const BAND: (f32, f32) = (0.05, 0.95);

/// Clamp a split `ratio` so both children get at least their minimum
/// footprint along a span of `span` pixels, when the span can satisfy both.
///
/// The result is always finite and inside `0.05..=0.95`, except when the
/// minimums can only be met outside that band (a child needs more than 95 %
/// of the span): then the minimums win and the result is the point of the
/// satisfiable range closest to the band. When the two minimums cannot share
/// the span at all, the usual 5%-95% band applies and the layout overflows
/// rather than collapsing a child. An empty span or a non-finite ratio falls
/// back to the band and an even split.
pub(crate) fn clamp_ratio(span: i32, ratio: f32, first_min: i32, second_min: i32) -> f32 {
    let (band_low, band_high) = BAND;
    let ratio = if ratio.is_finite() { ratio } else { 0.5 };
    if span <= 0 {
        return ratio.clamp(band_low, band_high);
    }
    let low = first_min.max(0) as f32 / span as f32;
    let high = 1.0 - second_min.max(0) as f32 / span as f32;
    if low > high {
        return ratio.clamp(band_low, band_high);
    }
    let (lo, hi) = (low.max(band_low), high.min(band_high));
    if lo <= hi {
        ratio.clamp(lo, hi)
    } else if low > band_high {
        // The satisfiable range sits above the band: take its nearest edge.
        low.min(1.0)
    } else {
        // It sits below the band (`high < 0.05`).
        high.max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_values_do_not_panic_and_keep_the_minimums() {
        // A window that needs 97.2 % of the span, a sibling that needs 2 %:
        // low = 0.972 and high = 0.98, so the band maximum 0.95 fell below low.
        let ratio = clamp_ratio(1000, 0.5, 972, 20);
        assert_eq!(ratio, 0.972);
        // Same from the other side.
        let ratio = clamp_ratio(1000, 0.5, 20, 972);
        assert_eq!(ratio, 1.0 - 0.972);
    }

    #[test]
    fn a_high_below_the_band_floor_does_not_panic() {
        assert!((clamp_ratio(1000, 0.9, 0, 970) - 0.03).abs() < 1e-6);
        assert_eq!(clamp_ratio(1000, 0.0, 0, 1000), 0.0);
    }

    #[test]
    fn non_finite_ratio_becomes_an_even_split() {
        assert_eq!(clamp_ratio(1000, f32::NAN, 100, 100), 0.5);
        assert_eq!(clamp_ratio(1000, f32::INFINITY, 100, 100), 0.5);
        assert_eq!(clamp_ratio(1000, f32::NEG_INFINITY, 100, 100), 0.5);
        assert_eq!(clamp_ratio(0, f32::NAN, 1, 1), 0.5);
    }

    #[test]
    fn empty_negative_and_overflowing_inputs_stay_sane() {
        for span in [i32::MIN, -1, 0, 1, 2, i32::MAX] {
            for min in [i32::MIN, -5, 0, 1, i32::MAX] {
                for ratio in [f32::NAN, -1.0, 0.0, 0.5, 1.0, 7.0] {
                    let got = clamp_ratio(span, ratio, min, min);
                    assert!(got.is_finite() && (0.0..=1.0).contains(&got), "{got}");
                }
            }
        }
    }

    #[test]
    fn grid_of_outputs_scales_and_minimums_never_panics() {
        // Logical spans from physical outputs at several scales, including 1.25.
        let mut spans = vec![1, 2, 5, 16, 100];
        for physical in [320, 800, 1366, 1920, 2560, 3840] {
            for scale in [1.0_f64, 1.25, 1.5, 2.0] {
                spans.push((f64::from(physical) / scale).round() as i32);
            }
        }
        let minimums = [0, 1, 50, 300, 640, 972, 1000, 1536, 5000, 100_000];
        let ratios = [f32::NAN, -0.5, 0.0, 0.05, 0.3, 0.5, 0.95, 1.0, 2.0];
        for &span in &spans {
            for &a in &minimums {
                for &b in &minimums {
                    for &ratio in &ratios {
                        let got = clamp_ratio(span, ratio, a, b);
                        assert!(got.is_finite(), "span {span} mins {a} {b} ratio {ratio}");
                        assert!((0.0..=1.0).contains(&got), "{got}");
                        let feasible = i64::from(a) + i64::from(b) <= i64::from(span);
                        if feasible {
                            // Both minimums are met whenever they can be.
                            let first = (span as f32 * got).round() as i64;
                            assert!(first >= i64::from(a) - 1, "span {span} {a} {b} {got}");
                            assert!(
                                i64::from(span) - first >= i64::from(b) - 1,
                                "span {span} {a} {b} {got}"
                            );
                        } else {
                            assert!((0.05..=0.95).contains(&got), "{got}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn scale_1_25_logical_span_with_a_wide_minimum() {
        // 1920 physical px at 1.25 is 1536 logical px; a 1460 px minimum is
        // 95.05 % of the span.
        let ratio = clamp_ratio(1536, 0.5, 1460, 40);
        assert!((ratio - 1460.0 / 1536.0).abs() < 1e-6);
    }
}
