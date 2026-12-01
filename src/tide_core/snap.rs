//! Classic floating-window edge and corner snapping.
//!
//! Detection works in global logical coordinates. Output scale and transform
//! are already reflected in Smithay's logical output geometry, so the same
//! math serves nested, HiDPI, rotated, and multi-output sessions.

use smithay::utils::{Logical, Point, Rectangle};

use crate::config::SnapConfig;
use crate::window_size::{anchored_rect, FloatingSizeConstraints, SizeAnchor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapPreset {
    Halves,
    Quarters,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapZone {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    /// A drop dead-center along the top edge, clear of the corner zones.
    /// Resizes the floater to fill the whole usable area, same as every
    /// other zone -- not real xdg-shell fullscreen protocol state.
    Fullscreen,
}

impl SnapZone {
    pub const ALL: [Self; 9] = [
        Self::Left,
        Self::Right,
        Self::Top,
        Self::Bottom,
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
        Self::Fullscreen,
    ];

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "top" | "up" => Some(Self::Top),
            "bottom" | "down" => Some(Self::Bottom),
            "top-left" => Some(Self::TopLeft),
            "top-right" => Some(Self::TopRight),
            "bottom-left" => Some(Self::BottomLeft),
            "bottom-right" => Some(Self::BottomRight),
            "fullscreen" | "full" => Some(Self::Fullscreen),
            _ => None,
        }
    }

    fn is_corner(self) -> bool {
        matches!(
            self,
            Self::TopLeft | Self::TopRight | Self::BottomLeft | Self::BottomRight
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapTarget {
    pub output: String,
    pub workspace: u32,
    pub zone: SnapZone,
    pub rect: Rectangle<i32, Logical>,
}

pub fn zone_at(
    point: Point<f64, Logical>,
    output: Rectangle<i32, Logical>,
    config: &SnapConfig,
) -> Option<SnapZone> {
    if !config.enabled || config.distance == 0 || !output.to_f64().contains(point) {
        return None;
    }

    let distance = f64::from(config.distance);
    let left_distance = point.x - f64::from(output.loc.x);
    let right_distance = f64::from(output.loc.x) + f64::from(output.size.w) - point.x;
    let top_distance = point.y - f64::from(output.loc.y);
    let bottom_distance = f64::from(output.loc.y) + f64::from(output.size.h) - point.y;
    let horizontal = [
        (SnapZone::Left, left_distance),
        (SnapZone::Right, right_distance),
    ]
    .into_iter()
    .filter(|(_, d)| *d <= distance)
    .min_by(|(_, a), (_, b)| a.total_cmp(b));
    let vertical = [
        (SnapZone::Top, top_distance),
        (SnapZone::Bottom, bottom_distance),
    ]
    .into_iter()
    .filter(|(_, d)| *d <= distance)
    .min_by(|(_, a), (_, b)| a.total_cmp(b));

    if let (Some((horizontal, _)), Some((vertical, _))) = (horizontal, vertical) {
        let corner = match (horizontal, vertical) {
            (SnapZone::Left, SnapZone::Top) => SnapZone::TopLeft,
            (SnapZone::Right, SnapZone::Top) => SnapZone::TopRight,
            (SnapZone::Left, SnapZone::Bottom) => SnapZone::BottomLeft,
            (SnapZone::Right, SnapZone::Bottom) => SnapZone::BottomRight,
            _ => unreachable!(),
        };
        if zone_enabled(corner, config) {
            return Some(corner);
        }
    }

    // Dead-center along the top edge, clear of the corner zones: the same
    // "drag to the top of the screen" affordance other WMs use for
    // maximize, scoped to the middle third so it doesn't fight the ordinary
    // top-edge half-snap on either side of it.
    if horizontal.is_none() && matches!(vertical, Some((SnapZone::Top, _))) {
        let center_x = f64::from(output.loc.x) + f64::from(output.size.w) / 2.0;
        let half_band = f64::from(output.size.w) / 6.0;
        if (point.x - center_x).abs() <= half_band && zone_enabled(SnapZone::Fullscreen, config) {
            return Some(SnapZone::Fullscreen);
        }
    }

    horizontal
        .into_iter()
        .chain(vertical)
        .filter(|(zone, _)| zone_enabled(*zone, config))
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(zone, _)| zone)
}

pub fn target_rect(
    area: Rectangle<i32, Logical>,
    zone: SnapZone,
    gap: i32,
) -> Rectangle<i32, Logical> {
    let left_width = area.size.w / 2;
    let right_width = area.size.w - left_width;
    let top_height = area.size.h / 2;
    let bottom_height = area.size.h - top_height;
    let x_mid = area.loc.x.saturating_add(left_width);
    let y_mid = area.loc.y.saturating_add(top_height);
    let raw = match zone {
        SnapZone::Left => Rectangle::new(area.loc, (left_width, area.size.h).into()),
        SnapZone::Right => Rectangle::new(
            (x_mid, area.loc.y).into(),
            (right_width, area.size.h).into(),
        ),
        SnapZone::Top => Rectangle::new(area.loc, (area.size.w, top_height).into()),
        SnapZone::Bottom => Rectangle::new(
            (area.loc.x, y_mid).into(),
            (area.size.w, bottom_height).into(),
        ),
        SnapZone::TopLeft => Rectangle::new(area.loc, (left_width, top_height).into()),
        SnapZone::TopRight => {
            Rectangle::new((x_mid, area.loc.y).into(), (right_width, top_height).into())
        }
        SnapZone::BottomLeft => Rectangle::new(
            (area.loc.x, y_mid).into(),
            (left_width, bottom_height).into(),
        ),
        SnapZone::BottomRight => {
            Rectangle::new((x_mid, y_mid).into(), (right_width, bottom_height).into())
        }
        // The whole usable area, same gap treatment as every other zone --
        // a plain resize to fill the output, not real xdg-shell fullscreen
        // protocol state.
        SnapZone::Fullscreen => area,
    };
    crate::layout::inset(raw, gap.max(0))
}

pub fn zone_enabled(zone: SnapZone, config: &SnapConfig) -> bool {
    if let Some(zones) = &config.zones {
        return zones.contains(&zone);
    }
    if zone == SnapZone::Fullscreen {
        return config.fullscreen;
    }
    match config.preset {
        SnapPreset::Halves => !zone.is_corner(),
        SnapPreset::Quarters => true,
    }
}

/// The preview and final placement share the constrained size. Keep the
/// selected output edges attached; center the axis without a selected edge.
pub(crate) fn constrained_target_rect(
    area: Rectangle<i32, Logical>,
    zone: SnapZone,
    gap: i32,
    constraints: FloatingSizeConstraints,
) -> Rectangle<i32, Logical> {
    use SizeAnchor::{Center, End, Start};
    let (horizontal, vertical) = match zone {
        SnapZone::Left => (Start, Center),
        SnapZone::Right => (End, Center),
        SnapZone::Top => (Center, Start),
        SnapZone::Bottom => (Center, End),
        SnapZone::TopLeft => (Start, Start),
        SnapZone::TopRight => (End, Start),
        SnapZone::BottomLeft => (Start, End),
        SnapZone::BottomRight => (End, End),
        SnapZone::Fullscreen => (Center, Center),
    };
    let rect = target_rect(area, zone, gap);
    anchored_rect(rect, constraints.clamp(rect.size), horizontal, vertical)
}

/// Converts a global logical preview origin into output-local physical
/// coordinates. Keeping this pure makes fractional-scale behavior testable
/// without constructing renderer state.
pub fn preview_physical_location(
    preview_location: Point<i32, Logical>,
    output_location: Point<i32, Logical>,
    scale: f64,
) -> Point<i32, smithay::utils::Physical> {
    (preview_location - output_location).to_physical_precise_round(scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constrained_snap_preserves_selected_edges_and_centers_the_other_axis() {
        let area = Rectangle::new((-101, 37).into(), (1001, 701).into());
        let limits = FloatingSizeConstraints::from_hints(
            (0, 0).into(),
            (0, 0).into(),
            &crate::config::WindowRule {
                max_width: Some(200),
                max_height: Some(100),
                ..Default::default()
            },
        );
        for zone in SnapZone::ALL {
            let target = target_rect(area, zone, 8);
            let constrained = constrained_target_rect(area, zone, 8, limits);
            assert_eq!(constrained.size, (200, 100).into());
            let x = match zone {
                SnapZone::Left | SnapZone::TopLeft | SnapZone::BottomLeft => target.loc.x,
                SnapZone::Right | SnapZone::TopRight | SnapZone::BottomRight => {
                    target.loc.x + target.size.w - 200
                }
                _ => target.loc.x + (target.size.w - 200) / 2,
            };
            let y = match zone {
                SnapZone::Top | SnapZone::TopLeft | SnapZone::TopRight => target.loc.y,
                SnapZone::Bottom | SnapZone::BottomLeft | SnapZone::BottomRight => {
                    target.loc.y + target.size.h - 100
                }
                _ => target.loc.y + (target.size.h - 100) / 2,
            };
            assert_eq!(constrained.loc, (x, y).into());
        }
    }

    #[test]
    fn unconstrained_snap_keeps_existing_geometry_and_client_minimum_can_exceed_zone() {
        let area = Rectangle::new((37, -300).into(), (701, 501).into());
        let limits = FloatingSizeConstraints::from_hints(
            (0, 0).into(),
            (0, 0).into(),
            &crate::config::WindowRule::default(),
        );
        for zone in SnapZone::ALL {
            assert_eq!(
                constrained_target_rect(area, zone, 11, limits),
                target_rect(area, zone, 11)
            );
        }
        let minimum = FloatingSizeConstraints::from_hints(
            (800, 600).into(),
            (0, 0).into(),
            &crate::config::WindowRule::default(),
        );
        let rect = constrained_target_rect(area, SnapZone::BottomRight, 0, minimum);
        assert_eq!(rect.size, (800, 600).into());
        assert_eq!(rect.loc, (-62, -399).into());
    }

    fn config() -> SnapConfig {
        SnapConfig::default()
    }

    #[test]
    fn corners_win_over_edges_and_halves_fall_back_to_nearest_edge() {
        let output = Rectangle::new((100, -50).into(), (1200, 800).into());
        assert_eq!(
            zone_at((104.0, -46.0).into(), output, &config()),
            Some(SnapZone::TopLeft)
        );

        let halves = SnapConfig {
            preset: SnapPreset::Halves,
            ..config()
        };
        assert_eq!(
            zone_at((104.0, -42.0).into(), output, &halves),
            Some(SnapZone::Left)
        );
    }

    #[test]
    fn top_center_band_fullscreens_and_the_flanks_stay_a_half_snap() {
        let output = Rectangle::new((0, 0).into(), (1200, 800).into());
        assert_eq!(
            zone_at((600.0, 2.0).into(), output, &config()),
            Some(SnapZone::Fullscreen)
        );
        assert_eq!(
            zone_at((300.0, 2.0).into(), output, &config()),
            Some(SnapZone::Top)
        );

        let no_fullscreen = SnapConfig {
            fullscreen: false,
            ..config()
        };
        assert_eq!(
            zone_at((600.0, 2.0).into(), output, &no_fullscreen),
            Some(SnapZone::Top)
        );
    }

    #[test]
    fn fullscreen_target_rect_fills_the_area_with_the_ordinary_gap() {
        let area = Rectangle::new((50, -20).into(), (1920, 1080).into());
        assert_eq!(
            target_rect(area, SnapZone::Fullscreen, 8),
            Rectangle::new((58, -12).into(), (1904, 1064).into())
        );
        assert_eq!(target_rect(area, SnapZone::Fullscreen, 0), area);
    }

    #[test]
    fn explicit_zone_list_replaces_the_preset() {
        let config = SnapConfig {
            zones: Some(vec![SnapZone::BottomRight]),
            ..config()
        };
        let output = Rectangle::new((0, 0).into(), (800, 600).into());
        assert_eq!(zone_at((1.0, 1.0).into(), output, &config), None);
        assert_eq!(
            zone_at((799.0, 599.0).into(), output, &config),
            Some(SnapZone::BottomRight)
        );
    }

    #[test]
    fn target_rect_preserves_odd_pixels_and_global_origin() {
        let area = Rectangle::new((-101, 37).into(), (1001, 701).into());
        assert_eq!(
            target_rect(area, SnapZone::TopLeft, 0),
            Rectangle::new((-101, 37).into(), (500, 350).into())
        );
        assert_eq!(
            target_rect(area, SnapZone::BottomRight, 0),
            Rectangle::new((399, 387).into(), (501, 351).into())
        );
    }

    #[test]
    fn logical_geometry_handles_rotated_outputs_without_special_cases() {
        let rotated_logical = Rectangle::new((1920, 0).into(), (720, 1280).into());
        assert_eq!(
            zone_at((2639.0, 1.0).into(), rotated_logical, &config()),
            Some(SnapZone::TopRight)
        );
        assert_eq!(
            target_rect(rotated_logical, SnapZone::Right, 8),
            Rectangle::new((2288, 8).into(), (344, 1264).into())
        );
    }

    #[test]
    fn preview_origin_converts_from_global_logical_to_fractional_physical() {
        assert_eq!(
            preview_physical_location((2050, 75).into(), (1920, -25).into(), 1.5),
            (195, 150).into()
        );
    }

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    #[test]
    fn snap_zone_parse_accepts_names_aliases_and_underscores() {
        let cases = [
            ("left", SnapZone::Left),
            ("right", SnapZone::Right),
            ("top", SnapZone::Top),
            ("up", SnapZone::Top),
            ("bottom", SnapZone::Bottom),
            ("down", SnapZone::Bottom),
            ("top-left", SnapZone::TopLeft),
            ("top_left", SnapZone::TopLeft),
            ("top-right", SnapZone::TopRight),
            ("top_right", SnapZone::TopRight),
            ("bottom-left", SnapZone::BottomLeft),
            ("bottom_left", SnapZone::BottomLeft),
            ("bottom-right", SnapZone::BottomRight),
            ("bottom_right", SnapZone::BottomRight),
            ("fullscreen", SnapZone::Fullscreen),
            ("full", SnapZone::Fullscreen),
        ];
        for (input, expected) in cases {
            assert_eq!(SnapZone::parse(input), Some(expected), "{input}");
        }
    }

    #[test]
    fn snap_zone_parse_trims_lowercases_and_rejects_unknown_names() {
        assert_eq!(SnapZone::parse("  TOP_LEFT  "), Some(SnapZone::TopLeft));
        assert_eq!(SnapZone::parse(" FullScreen "), Some(SnapZone::Fullscreen));
        assert_eq!(SnapZone::parse(""), None);
        assert_eq!(SnapZone::parse("   "), None);
        assert_eq!(SnapZone::parse("top left"), None);
        assert_eq!(SnapZone::parse("top--left"), None);
        assert_eq!(SnapZone::parse("middle"), None);
    }

    #[test]
    fn zone_at_requires_enabled_snap_and_a_positive_distance() {
        let output = rect(0, 0, 1000, 600);
        let point = (1.0, 300.0).into();
        assert_eq!(zone_at(point, output, &config()), Some(SnapZone::Left));

        let disabled = SnapConfig {
            enabled: false,
            ..config()
        };
        assert_eq!(zone_at(point, output, &disabled), None);

        let zero_distance = SnapConfig {
            distance: 0,
            ..config()
        };
        assert_eq!(zone_at(point, output, &zero_distance), None);
    }

    #[test]
    fn zone_at_rejects_points_outside_the_output_and_its_exclusive_edges() {
        let output = rect(-100, -50, 1000, 600);
        for point in [
            (-101.0, 0.0),
            (-100.0, -51.0),
            (900.0, 0.0),
            (0.0, 550.0),
        ] {
            assert_eq!(
                zone_at(point.into(), output, &config()),
                None,
                "{point:?}"
            );
        }
        assert_eq!(
            zone_at((-100.0, -50.0).into(), output, &config()),
            Some(SnapZone::TopLeft)
        );
    }

    #[test]
    fn zone_at_finds_every_edge_and_corner_zone() {
        let output = rect(0, 0, 1000, 600);
        let cases = [
            ((1.0, 300.0), SnapZone::Left),
            ((999.0, 300.0), SnapZone::Right),
            ((100.0, 1.0), SnapZone::Top),
            ((500.0, 599.0), SnapZone::Bottom),
            ((1.0, 1.0), SnapZone::TopLeft),
            ((999.0, 1.0), SnapZone::TopRight),
            ((1.0, 599.0), SnapZone::BottomLeft),
            ((999.0, 599.0), SnapZone::BottomRight),
        ];
        for (point, expected) in cases {
            assert_eq!(
                zone_at(point.into(), output, &config()),
                Some(expected),
                "{point:?}"
            );
        }
    }

    #[test]
    fn zone_at_fullscreen_band_covers_the_middle_third_of_the_top_edge() {
        let output = rect(0, 0, 1200, 800);
        for x in [400.0, 600.0, 800.0] {
            assert_eq!(
                zone_at((x, 1.0).into(), output, &config()),
                Some(SnapZone::Fullscreen),
                "{x}"
            );
        }
        for x in [399.0, 801.0] {
            assert_eq!(
                zone_at((x, 1.0).into(), output, &config()),
                Some(SnapZone::Top),
                "{x}"
            );
        }
        let no_fullscreen = SnapConfig {
            fullscreen: false,
            ..config()
        };
        assert_eq!(
            zone_at((600.0, 1.0).into(), output, &no_fullscreen),
            Some(SnapZone::Top)
        );
    }

    #[test]
    fn zone_at_prefers_an_enabled_corner_over_an_equal_edge() {
        let output = rect(0, 0, 1000, 600);
        assert_eq!(
            zone_at((1.0, 1.0).into(), output, &config()),
            Some(SnapZone::TopLeft)
        );

        let halves = SnapConfig {
            preset: SnapPreset::Halves,
            ..config()
        };
        // Left and top are both one pixel away; the horizontal candidate is
        // first in the chain, so the tie keeps Left.
        assert_eq!(
            zone_at((1.0, 1.0).into(), output, &halves),
            Some(SnapZone::Left)
        );
    }

    #[test]
    fn zone_at_handles_a_negative_output_origin() {
        let output = rect(-100, -100, 800, 600);
        assert_eq!(
            zone_at((-99.0, 200.0).into(), output, &config()),
            Some(SnapZone::Left)
        );
        assert_eq!(
            zone_at((-99.0, -99.0).into(), output, &config()),
            Some(SnapZone::TopLeft)
        );
        assert_eq!(
            zone_at((699.0, 499.0).into(), output, &config()),
            Some(SnapZone::BottomRight)
        );
    }

    #[test]
    fn zone_at_on_a_tiny_output_finds_the_nearest_corner() {
        let output = rect(0, 0, 10, 10);
        assert_eq!(
            zone_at((5.0, 5.0).into(), output, &config()),
            Some(SnapZone::TopLeft)
        );
        assert_eq!(
            zone_at((9.0, 9.0).into(), output, &config()),
            Some(SnapZone::BottomRight)
        );
    }

    #[test]
    fn zone_at_allow_list_makes_omitted_zones_unreachable() {
        let output = rect(0, 0, 1000, 600);
        let left_only = SnapConfig {
            zones: Some(vec![SnapZone::Left]),
            ..config()
        };
        assert_eq!(
            zone_at((1.0, 1.0).into(), output, &left_only),
            Some(SnapZone::Left)
        );

        let sides_only = SnapConfig {
            zones: Some(vec![SnapZone::Left, SnapZone::Right]),
            ..config()
        };
        assert_eq!(zone_at((500.0, 1.0).into(), output, &sides_only), None);
    }

    #[test]
    fn zone_enabled_allow_list_overrides_preset_and_fullscreen_flag() {
        let listed = SnapConfig {
            zones: Some(vec![SnapZone::BottomRight, SnapZone::Fullscreen]),
            preset: SnapPreset::Halves,
            fullscreen: false,
            ..config()
        };
        assert!(zone_enabled(SnapZone::BottomRight, &listed));
        assert!(zone_enabled(SnapZone::Fullscreen, &listed));
        assert!(!zone_enabled(SnapZone::Left, &listed));
        assert!(!zone_enabled(SnapZone::TopLeft, &listed));
    }

    #[test]
    fn zone_enabled_preset_decides_corners_and_fullscreen_keeps_its_flag() {
        let halves = SnapConfig {
            preset: SnapPreset::Halves,
            fullscreen: false,
            ..config()
        };
        assert!(zone_enabled(SnapZone::Left, &halves));
        assert!(zone_enabled(SnapZone::Top, &halves));
        assert!(!zone_enabled(SnapZone::TopLeft, &halves));
        assert!(!zone_enabled(SnapZone::Fullscreen, &halves));

        let quarters = SnapConfig {
            preset: SnapPreset::Quarters,
            fullscreen: false,
            ..config()
        };
        assert!(zone_enabled(SnapZone::TopLeft, &quarters));
        assert!(zone_enabled(SnapZone::BottomRight, &quarters));
        assert!(!zone_enabled(SnapZone::Fullscreen, &quarters));

        let quarters_fullscreen = SnapConfig {
            preset: SnapPreset::Quarters,
            fullscreen: true,
            ..config()
        };
        assert!(zone_enabled(SnapZone::Fullscreen, &quarters_fullscreen));
    }

    #[test]
    fn target_rect_even_area_pins_halves_quarters_and_fullscreen() {
        let area = rect(0, 0, 100, 50);
        assert_eq!(target_rect(area, SnapZone::Left, 0), rect(0, 0, 50, 50));
        assert_eq!(
            target_rect(area, SnapZone::Right, 0),
            rect(50, 0, 50, 50)
        );
        assert_eq!(target_rect(area, SnapZone::Top, 0), rect(0, 0, 100, 25));
        assert_eq!(
            target_rect(area, SnapZone::Bottom, 0),
            rect(0, 25, 100, 25)
        );
        assert_eq!(
            target_rect(area, SnapZone::TopLeft, 0),
            rect(0, 0, 50, 25)
        );
        assert_eq!(
            target_rect(area, SnapZone::TopRight, 0),
            rect(50, 0, 50, 25)
        );
        assert_eq!(
            target_rect(area, SnapZone::BottomLeft, 0),
            rect(0, 25, 50, 25)
        );
        assert_eq!(
            target_rect(area, SnapZone::BottomRight, 0),
            rect(50, 25, 50, 25)
        );
        assert_eq!(target_rect(area, SnapZone::Fullscreen, 0), area);
    }

    #[test]
    fn target_rect_odd_area_halves_keep_the_extra_pixel() {
        let area = rect(0, 0, 101, 51);
        let left = target_rect(area, SnapZone::Left, 0);
        let right = target_rect(area, SnapZone::Right, 0);
        assert_eq!(left, rect(0, 0, 50, 51));
        assert_eq!(right, rect(50, 0, 51, 51));
        assert_eq!(left.size.w + right.size.w, area.size.w);
        assert_eq!(target_rect(area, SnapZone::Top, 0), rect(0, 0, 101, 25));
        assert_eq!(
            target_rect(area, SnapZone::Bottom, 0),
            rect(0, 25, 101, 26)
        );
        assert_eq!(
            target_rect(area, SnapZone::BottomRight, 0),
            rect(50, 25, 51, 26)
        );
    }

    #[test]
    fn target_rect_applies_gaps_and_clamps_negative_and_oversized_ones() {
        let area = rect(0, 0, 100, 50);
        assert_eq!(
            target_rect(area, SnapZone::Left, 8),
            rect(8, 8, 34, 34)
        );
        assert_eq!(
            target_rect(area, SnapZone::Left, -8),
            target_rect(area, SnapZone::Left, 0)
        );
        // (min(100, 50) - 1) / 2 = 24, so a giant gap leaves 2x2.
        assert_eq!(
            target_rect(area, SnapZone::Left, 1_000),
            rect(24, 24, 2, 2)
        );

        let odd = rect(0, 0, 101, 51);
        assert_eq!(
            target_rect(odd, SnapZone::Right, 8),
            rect(58, 8, 35, 35)
        );
    }

    #[test]
    fn target_rect_keeps_a_negative_output_origin() {
        let area = rect(-100, -50, 101, 51);
        assert_eq!(
            target_rect(area, SnapZone::BottomRight, 0),
            rect(-50, -25, 51, 26)
        );
        assert_eq!(
            target_rect(area, SnapZone::Fullscreen, 8),
            rect(-92, -42, 85, 35)
        );
    }

    #[test]
    fn constrained_target_rect_shrinks_to_a_smaller_maximum() {
        let area = rect(0, 0, 100, 50);
        let limits = FloatingSizeConstraints::from_hints(
            (0, 0).into(),
            (0, 0).into(),
            &crate::config::WindowRule {
                max_width: Some(60),
                max_height: Some(20),
                ..Default::default()
            },
        );
        assert_eq!(
            constrained_target_rect(area, SnapZone::Left, 0, limits),
            rect(0, 15, 50, 20)
        );
    }

    #[test]
    fn constrained_target_rect_grows_a_minimum_past_the_area_around_the_zone() {
        let area = rect(0, 0, 100, 100);
        let limits = FloatingSizeConstraints::from_hints(
            (200, 200).into(),
            (0, 0).into(),
            &crate::config::WindowRule::default(),
        );
        assert_eq!(
            constrained_target_rect(area, SnapZone::Fullscreen, 0, limits),
            rect(-50, -50, 200, 200)
        );
        assert_eq!(
            constrained_target_rect(area, SnapZone::Right, 0, limits),
            rect(-100, -50, 200, 200)
        );
    }

    #[test]
    fn preview_physical_location_scales_and_rounds_half_away_from_zero() {
        assert_eq!(
            preview_physical_location((2050, 75).into(), (1920, -25).into(), 1.0),
            (130, 100).into()
        );
        assert_eq!(
            preview_physical_location((2050, 75).into(), (1920, -25).into(), 1.25),
            (163, 125).into()
        );
        assert_eq!(
            preview_physical_location((2050, 75).into(), (1920, -25).into(), 2.0),
            (260, 200).into()
        );
        assert_eq!(
            preview_physical_location((-101, -49).into(), (-100, -50).into(), 1.5),
            (-2, 2).into()
        );
    }
}
