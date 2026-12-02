//! Mode and scale for a monitor whose `output` block does not set them.
//!
//! Both are pure functions over facts the backend reports, so the DRM
//! backend, output transactions and config reload share one rule.
//!
//! - [`pick_default_mode`] follows KWin's
//!   `OutputConfigurationStore::chooseMode` (`src/outputconfigurationstore.cpp`):
//!   the native size, then its highest refresh rate when that is at least
//!   50 Hz, because high refresh monitors often flag a 60 Hz mode as
//!   preferred.
//! - [`auto_scale`] follows niri's `guess_monitor_scale`
//!   (`src/utils/scale.rs`, itself from Mutter's `calculate_scale` in
//!   `src/backends/meta-monitor.c`), with Mutter's aspect-ratio-as-size
//!   check and KWin's `chooseScale` clean-ups, rounded the way niri's
//!   `closest_representable_scale` does.

/// Lowest refresh rate KWin treats as usable on a PC, in millihertz.
const MIN_USABLE_REFRESH_MHZ: i32 = 50_000;

/// One mode a connector reports, with the facts [`pick_default_mode`] uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ModeCandidate {
    pub width: i32,
    pub height: i32,
    pub refresh_mhz: i32,
    /// The connector flags this mode as preferred (its EDID native mode).
    pub preferred: bool,
    pub interlaced: bool,
    /// A mode the compositor made up rather than one the display reported.
    /// TideWM adds no modes of its own today, so the DRM backend passes
    /// `false`; the flag keeps such a mode from ever becoming the default.
    pub generated: bool,
}

impl ModeCandidate {
    fn pixels(&self) -> i64 {
        i64::from(self.width) * i64::from(self.height)
    }

    /// The biggest-then-fastest order KWin's `findBiggestFastest` uses.
    fn biggest_fastest(&self) -> (i64, i32) {
        (self.pixels(), self.refresh_mhz)
    }

    fn is_32_by_9(&self) -> bool {
        if self.height <= 0 {
            return false;
        }
        let aspect = f64::from(self.width) / f64::from(self.height);
        aspect > 31.0 / 9.0 && aspect < 33.0 / 9.0
    }
}

/// The first index with the largest key. KWin uses `max_element`, which
/// keeps the first of equal elements; Rust's `max_by_key` keeps the last.
fn first_max_by_key<K: Ord>(
    indices: impl IntoIterator<Item = usize>,
    key: impl Fn(usize) -> K,
) -> Option<usize> {
    let mut best: Option<(usize, K)> = None;
    for index in indices {
        let value = key(index);
        if best.as_ref().is_none_or(|(_, known)| value > *known) {
            best = Some((index, value));
        }
    }
    best.map(|(index, _)| index)
}

/// Index of the mode a monitor comes up in when the config names none.
///
/// Steps, as in KWin's `chooseMode`: drop generated modes; the native size
/// is the biggest preferred mode; keep only modes that match its
/// interlacing; a 32:9 panel (or one with no preferred mode) takes its
/// biggest, fastest 32:9 mode, since those often flag a smaller mode as
/// preferred; otherwise the fastest mode at the native size wins when it
/// reaches 50 Hz (VGA connectors skip this step and stay conservative);
/// otherwise the biggest, fastest mode of at least 50 Hz; otherwise the
/// biggest, fastest mode. Like KWin, the DRM backend falls back to the
/// EDID's preferred timing when the kernel flags no mode preferred
/// (`backend::native_mode`), and passes that mode in as `preferred`.
pub(crate) fn pick_default_mode(modes: &[ModeCandidate], is_vga: bool) -> Option<usize> {
    let biggest_fastest = |index: usize| modes[index].biggest_fastest();
    let all = 0..modes.len();
    let mut usable: Vec<usize> = all.clone().filter(|&i| !modes[i].generated).collect();
    if usable.is_empty() {
        return first_max_by_key(all, biggest_fastest);
    }

    let native = first_max_by_key(
        usable.iter().copied().filter(|&i| modes[i].preferred),
        biggest_fastest,
    );
    // Interlaced modes may not work where the native mode is progressive.
    let interlaced = native.is_some_and(|i| modes[i].interlaced);
    let matching: Vec<usize> = usable
        .iter()
        .copied()
        .filter(|&i| modes[i].interlaced == interlaced)
        .collect();
    if !matching.is_empty() {
        usable = matching;
    }

    if native.is_none_or(|i| modes[i].is_32_by_9()) {
        let best_32_by_9 = first_max_by_key(
            usable.iter().copied().filter(|&i| modes[i].is_32_by_9()),
            biggest_fastest,
        );
        if best_32_by_9.is_some() {
            return best_32_by_9;
        }
    }

    if let (Some(native), false) = (native, is_vga) {
        let native = modes[native];
        let fastest_native = first_max_by_key(
            usable
                .iter()
                .copied()
                .filter(|&i| modes[i].width == native.width && modes[i].height == native.height),
            |i| modes[i].refresh_mhz,
        );
        if let Some(fastest) = fastest_native {
            if modes[fastest].refresh_mhz >= MIN_USABLE_REFRESH_MHZ {
                return Some(fastest);
            }
        }
    }

    // A native size with an unusably low refresh rate gives way to a
    // smaller mode that refreshes often enough.
    first_max_by_key(
        usable
            .iter()
            .copied()
            .filter(|&i| modes[i].refresh_mhz >= MIN_USABLE_REFRESH_MHZ),
        biggest_fastest,
    )
    .or_else(|| first_max_by_key(usable.iter().copied(), biggest_fastest))
}

const MIN_SCALE: i32 = 1;
const MAX_SCALE: i32 = 4;
/// Scales are tried in quarter steps.
const SCALE_STEPS: i32 = 4;
/// Smallest logical area a scale may leave, in logical pixels.
const MIN_LOGICAL_AREA: i64 = 800 * 480;
/// Target density under 20 inches (laptops, tablets, phones).
const MOBILE_TARGET_DPI: f64 = 135.0;
/// Target density from 20 inches: people sit further from big monitors.
const LARGE_TARGET_DPI: f64 = 110.0;
const LARGE_MIN_SIZE_INCHES: f64 = 20.0;
/// KWin: a fractional scale below this looks blurrier than plain 1x.
const MIN_FRACTIONAL_SCALE: f64 = 1.20;
/// KWin: a scale this close to an integer snaps to it.
const INTEGER_SNAP: f64 = 0.06;
/// fractional-scale-v1 carries scales as N/120.
const FRACTIONAL_SCALE_DENOM: f64 = 120.0;

/// Whether the EDID encodes the aspect ratio (16:9 or 16:10) instead of a
/// size, as Mutter's `meta_monitor_has_aspect_as_size` checks.
fn aspect_ratio_as_size((width_mm, height_mm): (i32, i32)) -> bool {
    matches!(
        (width_mm, height_mm),
        (1600, 900) | (1600, 1000) | (160, 90) | (160, 100) | (16, 9) | (16, 10)
    )
}

/// Whether `scale` leaves at least [`MIN_LOGICAL_AREA`] logical pixels.
fn leaves_enough_area((width, height): (i32, i32), scale: f64) -> bool {
    let logical_w = (f64::from(width) / scale).round() as i64;
    let logical_h = (f64::from(height) / scale).round() as i64;
    logical_w * logical_h >= MIN_LOGICAL_AREA
}

/// Scale for a monitor whose config sets none: from its physical size in
/// millimetres and the pixel size of its mode.
///
/// The ideal scale is the panel's density over a target density (135 dpi
/// under 20 inches, 110 dpi from 20). KWin's clean-ups then apply to it:
/// below 1.20 becomes 1, and within 0.06 of an integer snaps to it. The
/// result is the nearest quarter step from 1 to 4 that still leaves
/// 800x480 logical pixels, as an N/120 value. An unknown, implausibly
/// small (under 3 mm, as in KWin) or aspect-ratio size gives 1.
pub(crate) fn auto_scale(size_mm: (i32, i32), resolution: (i32, i32)) -> f64 {
    let (width_mm, height_mm) = size_mm;
    let (width, height) = resolution;
    if width_mm < 3 || height_mm < 3 || width <= 0 || height <= 0 || aspect_ratio_as_size(size_mm) {
        return 1.0;
    }

    let diagonal_inches = f64::from(width_mm).hypot(f64::from(height_mm)) / 25.4;
    let target_dpi = if diagonal_inches < LARGE_MIN_SIZE_INCHES {
        MOBILE_TARGET_DPI
    } else {
        LARGE_TARGET_DPI
    };
    let physical_dpi = f64::from(width).hypot(f64::from(height)) / diagonal_inches;
    let mut ideal = physical_dpi / target_dpi;
    if ideal < MIN_FRACTIONAL_SCALE {
        ideal = 1.0;
    } else if (ideal - ideal.round()).abs() < INTEGER_SNAP {
        ideal = ideal.round();
    }

    let scale = (MIN_SCALE * SCALE_STEPS..=MAX_SCALE * SCALE_STEPS)
        .map(|step| f64::from(step) / f64::from(SCALE_STEPS))
        .filter(|&scale| leaves_enough_area(resolution, scale))
        .map(|scale| (scale, (scale - ideal).abs()))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(1.0, |(scale, _)| scale);
    closest_representable_scale(scale)
}

/// The nearest scale fractional-scale-v1 can carry (N/120).
pub(crate) fn closest_representable_scale(scale: f64) -> f64 {
    (scale * FRACTIONAL_SCALE_DENOM).round() / FRACTIONAL_SCALE_DENOM
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(size_mm: (i32, i32), resolution: (i32, i32)) -> f64 {
        auto_scale(size_mm, resolution)
    }

    /// niri's `test_guess_monitor_scale` table (from Mutter's tests).
    #[test]
    fn scale_follows_the_niri_and_mutter_table() {
        let cases = [
            (
                "Librem 5, not enough logical area",
                (65, 129),
                (720, 1440),
                1.5,
            ),
            ("OnePlus 6", (68, 144), (1080, 2280), 2.5),
            ("Google Pixel 6a", (64, 142), (1080, 2400), 2.5),
            ("13 inch MacBook Retina", (286, 179), (2560, 1600), 1.75),
            ("Surface Laptop Studio", (303, 202), (2400, 1600), 1.5),
            ("Dell XPS 9320", (290, 180), (3840, 2400), 2.5),
            ("ThinkPad X1 Yoga Gen 6", (300, 190), (3840, 2400), 2.5),
            ("23 inch 1080p", (509, 286), (1920, 1080), 1.0),
            ("23 inch 4K", (509, 286), (3840, 2160), 1.75),
            ("27 inch 4K", (598, 336), (3840, 2160), 1.5),
            ("32 inch 4K", (708, 398), (3840, 2160), 1.25),
            ("25 inch 4K, ideal 1.60", (554, 312), (3840, 2160), 1.5),
            ("23.5 inch 4K, ideal 1.70", (522, 294), (3840, 2160), 1.75),
            ("Legion 7 Gen 7 16 inch", (340, 210), (2560, 1600), 1.5),
            (
                "Acer XV320QU 31.5 inch 1440p",
                (700, 390),
                (2560, 1440),
                1.0,
            ),
            ("Surface Pro 6", (260, 170), (2736, 1824), 2.0),
        ];
        for (name, size, resolution, expected) in cases {
            assert_eq!(check(size, resolution), expected, "{name}");
        }
    }

    #[test]
    fn common_desktop_monitors_stay_at_one() {
        // 24 inch 1080p and 27 inch 1440p.
        assert_eq!(check((531, 299), (1920, 1080)), 1.0);
        assert_eq!(check((597, 336), (2560, 1440)), 1.0);
        // 14 inch 2880x1800 laptop panel.
        assert_eq!(check((302, 189), (2880, 1800)), 1.75);
    }

    #[test]
    fn unknown_or_fake_sizes_give_one() {
        assert_eq!(check((0, 0), (1920, 1080)), 1.0);
        assert_eq!(check((0, 300), (3840, 2160)), 1.0);
        assert_eq!(check((2, 2), (3840, 2160)), 1.0);
        for size in [
            (1600, 900),
            (1600, 1000),
            (160, 90),
            (160, 100),
            (16, 9),
            (16, 10),
        ] {
            assert_eq!(check(size, (3840, 2160)), 1.0, "{size:?}");
        }
        assert_eq!(check((300, 190), (0, 0)), 1.0);
    }

    #[test]
    fn kwin_clean_ups_apply_to_the_ideal_scale() {
        // 15.6 inch 1920x1080: ideal about 1.04, a plain 1 not 1.25.
        assert_eq!(check((344, 194), (1920, 1080)), 1.0);
        // 21.5 inch 2560x1440: ideal about 1.24, stays fractional.
        assert_eq!(check((476, 268), (2560, 1440)), 1.25);
        // 22.8 inch 2560x1440: ideal about 1.17, nearer 1.25 than 1, but
        // under 1.20 so it is a plain 1 (niri alone would pick 1.25).
        assert_eq!(check((505, 284), (2560, 1440)), 1.0);
    }

    #[test]
    fn scales_round_to_n_over_120() {
        assert_eq!(closest_representable_scale(1.3), 1.3);
        assert_eq!(closest_representable_scale(1.31), 157.0 / 120.0);
        assert_eq!(closest_representable_scale(1.32), 158.0 / 120.0);
        assert_eq!(closest_representable_scale(1.33), 160.0 / 120.0);
        assert_eq!(closest_representable_scale(1.34), 161.0 / 120.0);
        assert_eq!(closest_representable_scale(1.35), 1.35);
    }

    fn mode(width: i32, height: i32, hz: i32, preferred: bool) -> ModeCandidate {
        ModeCandidate {
            width,
            height,
            refresh_mhz: hz * 1000,
            preferred,
            interlaced: false,
            generated: false,
        }
    }

    fn picked(modes: &[ModeCandidate]) -> (i32, i32, i32) {
        let mode = modes[pick_default_mode(modes, false).expect("a mode")];
        (mode.width, mode.height, mode.refresh_mhz / 1000)
    }

    #[test]
    fn a_preferred_60_hz_mode_gives_way_to_the_fastest_native_mode() {
        let modes = [
            mode(2560, 1440, 60, true),
            mode(2560, 1440, 180, false),
            mode(2560, 1440, 165, false),
            mode(2560, 1440, 144, false),
            mode(1920, 1080, 240, false),
            mode(3840, 2160, 30, false),
        ];
        assert_eq!(picked(&modes), (2560, 1440, 180));
    }

    #[test]
    fn vga_keeps_away_from_unusual_native_modes() {
        let modes = [mode(1920, 1080, 60, true), mode(1920, 1080, 75, false)];
        // The 50 Hz step still prefers the biggest, fastest mode.
        assert_eq!(
            modes[pick_default_mode(&modes, true).unwrap()].refresh_mhz,
            75_000
        );
        let modes = [mode(1280, 1024, 60, true), mode(1920, 1080, 60, false)];
        assert_eq!(modes[pick_default_mode(&modes, true).unwrap()].width, 1920);
    }

    #[test]
    fn interlacing_follows_the_native_mode() {
        let mut interlaced = mode(1920, 1080, 120, false);
        interlaced.interlaced = true;
        let modes = [mode(1920, 1080, 60, true), interlaced];
        assert_eq!(picked(&modes), (1920, 1080, 60));

        // An interlaced native mode keeps only interlaced ones.
        let mut native = mode(1920, 1080, 60, true);
        native.interlaced = true;
        let modes = [native, mode(1920, 1080, 75, false)];
        assert_eq!(pick_default_mode(&modes, false), Some(0));
    }

    #[test]
    fn a_native_size_below_50_hz_falls_back_to_a_usable_rate() {
        let modes = [
            mode(3840, 2160, 30, true),
            mode(3840, 2160, 24, false),
            mode(2560, 1440, 60, false),
            mode(1920, 1080, 60, false),
        ];
        assert_eq!(picked(&modes), (2560, 1440, 60));
        // Nothing usable: the biggest, fastest mode.
        let modes = [mode(3840, 2160, 30, true), mode(1920, 1080, 30, false)];
        assert_eq!(picked(&modes), (3840, 2160, 30));
    }

    #[test]
    fn super_ultrawide_panels_take_their_biggest_32_by_9_mode() {
        let modes = [
            mode(3840, 1080, 60, true),
            mode(5120, 1440, 120, false),
            mode(5120, 1440, 240, false),
            mode(2560, 1440, 144, false),
        ];
        assert_eq!(picked(&modes), (5120, 1440, 240));
    }

    #[test]
    fn without_a_preferred_mode_the_biggest_usable_mode_wins() {
        let modes = [
            mode(1920, 1080, 144, false),
            mode(2560, 1440, 60, false),
            mode(2560, 1440, 30, false),
        ];
        assert_eq!(picked(&modes), (2560, 1440, 60));
        // A 32:9 panel with no preferred mode still gets 32:9.
        let modes = [mode(5120, 1440, 60, false), mode(5120, 2160, 60, false)];
        assert_eq!(picked(&modes), (5120, 1440, 60));
        assert_eq!(pick_default_mode(&[], false), None);
    }

    #[test]
    fn generated_modes_are_never_the_default() {
        let mut generated = mode(2560, 1440, 240, false);
        generated.generated = true;
        let modes = [mode(2560, 1440, 60, true), generated];
        assert_eq!(picked(&modes), (2560, 1440, 60));
        // Only generated modes: the biggest, fastest one.
        let mut only = mode(1920, 1080, 60, false);
        only.generated = true;
        assert_eq!(pick_default_mode(&[only], false), Some(0));
    }

    #[test]
    fn equal_modes_keep_the_first() {
        let modes = [mode(1920, 1080, 60, true), mode(1920, 1080, 60, false)];
        assert_eq!(pick_default_mode(&modes, false), Some(0));
    }

    #[test]
    fn a_single_mode_is_always_picked() {
        assert_eq!(
            pick_default_mode(&[mode(800, 600, 60, false)], false),
            Some(0)
        );
        assert_eq!(
            pick_default_mode(&[mode(800, 600, 60, true)], false),
            Some(0)
        );
        assert_eq!(
            pick_default_mode(&[mode(800, 600, 30, true)], true),
            Some(0)
        );
    }

    #[test]
    fn all_generated_modes_fall_back_to_the_largest_fastest() {
        let mut first = mode(1920, 1080, 60, false);
        first.generated = true;
        let mut second = mode(2560, 1440, 30, false);
        second.generated = true;
        let mut third = mode(2560, 1440, 60, false);
        third.generated = true;
        assert_eq!(pick_default_mode(&[first, second, third], false), Some(2));
        assert_eq!(pick_default_mode(&[third, second, first], false), Some(0));
    }

    #[test]
    fn a_usable_preferred_mode_beats_a_larger_one() {
        let modes = [mode(1920, 1080, 60, true), mode(2560, 1440, 60, false)];
        assert_eq!(picked(&modes), (1920, 1080, 60));
    }

    #[test]
    fn a_preferred_mode_under_50_hz_gives_way_to_a_usable_mode() {
        let modes = [mode(1920, 1080, 30, true), mode(2560, 1440, 60, false)];
        assert_eq!(picked(&modes), (2560, 1440, 60));
    }

    #[test]
    fn without_a_preferred_mode_progressive_modes_filter_out_interlaced_ones() {
        let mut interlaced = mode(1920, 1080, 75, false);
        interlaced.interlaced = true;
        let modes = [mode(1920, 1080, 60, false), interlaced];
        assert_eq!(picked(&modes), (1920, 1080, 60));
    }

    #[test]
    fn a_non_32_by_9_native_mode_does_not_jump_to_a_32_by_9_mode() {
        let modes = [mode(2560, 1440, 60, true), mode(5120, 1440, 120, false)];
        assert_eq!(picked(&modes), (2560, 1440, 60));
    }

    #[test]
    fn a_preferred_mode_with_zero_height_does_not_panic() {
        assert_eq!(
            pick_default_mode(&[mode(1920, 0, 60, true)], false),
            Some(0)
        );
    }

    #[test]
    fn vga_skips_the_native_refresh_step() {
        let modes = [
            mode(1920, 1080, 60, true),
            mode(1920, 1080, 75, false),
            mode(3840, 2160, 60, false),
        ];
        assert_eq!(picked(&modes), (1920, 1080, 75));

        let vga = modes[pick_default_mode(&modes, true).expect("a mode")];
        assert_eq!(
            (vga.width, vga.height, vga.refresh_mhz),
            (3840, 2160, 60_000)
        );
    }

    #[test]
    fn equal_modes_without_a_preference_keep_the_first_index() {
        let modes = [mode(2560, 1440, 60, false), mode(2560, 1440, 60, false)];
        assert_eq!(pick_default_mode(&modes, false), Some(0));
    }

    #[test]
    fn auto_scale_rejects_under_three_millimetres_and_zero_resolution_axes() {
        assert_eq!(check((2, 300), (3840, 2160)), 1.0);
        assert_eq!(check((300, 2), (3840, 2160)), 1.0);
        assert_eq!(check((300, 190), (1920, 0)), 1.0);
        assert_eq!(check((300, 190), (0, 1080)), 1.0);
    }

    #[test]
    fn auto_scale_more_laptop_and_desktop_panels() {
        // 27 inch 4K.
        assert_eq!(check((597, 336), (3840, 2160)), 1.5);
        // 15.6 inch 1080p: ideal about 1.05, the KWin clean-up keeps 1.
        assert_eq!(check((344, 193), (1920, 1080)), 1.0);
        // 13 inch 2560x1600.
        assert_eq!(check((300, 190), (2560, 1600)), 1.5);
        // 14 inch 1920x1200: ideal just below 1.20, so plain 1.
        assert_eq!(check((300, 190), (1920, 1200)), 1.0);
    }

    #[test]
    fn auto_scale_stays_on_the_fractional_scale_grid_and_within_bounds() {
        let cases = [
            ((344, 193), (1920, 1080)),
            ((300, 190), (2560, 1600)),
            ((300, 190), (1920, 1200)),
            ((597, 336), (3840, 2160)),
            ((10, 10), (3840, 2160)),
            ((65, 129), (720, 1440)),
        ];
        for (size, resolution) in cases {
            let scale = check(size, resolution);
            assert!((1.0..=4.0).contains(&scale), "{size:?} {resolution:?}");
            let steps = scale * 120.0;
            assert!((steps - steps.round()).abs() < 1e-9, "{scale}");
        }
    }

    #[test]
    fn extreme_density_stays_at_the_four_x_cap() {
        assert_eq!(check((10, 10), (3840, 2160)), 4.0);
    }

    #[test]
    fn closest_representable_scale_pins_common_and_tiny_values() {
        assert_eq!(closest_representable_scale(1.25), 1.25);
        assert_eq!(closest_representable_scale(1.3333333), 160.0 / 120.0);
        assert_eq!(closest_representable_scale(1.5), 1.5);
        assert_eq!(closest_representable_scale(0.0), 0.0);
        assert_eq!(closest_representable_scale(1.004), 120.0 / 120.0);
    }
}
