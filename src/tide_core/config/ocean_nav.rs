//! `ocean { }` keys for moving around the canvas: camera feel, momentum,
//! touchpad and mouse navigation, edge panning and framing.
//!
//! The camera math lives in `ocean_chase.rs`; the input paths read these
//! values at event time, so every key applies on the next config reload.

use crate::config::values::{set_bool, set_f64_clamped, set_i32_clamped};

/// Defaults are comfortable out of the box; nothing here needs setting.
#[derive(Debug, Clone, PartialEq)]
pub struct OceanNavConfig {
    /// How fast the camera eases toward where input pointed it, in 1/s.
    /// Higher is snappier; about 12 settles in a quarter of a second.
    pub camera_speed: f64,
    /// Pan momentum: seconds for a released pan to lose half its speed.
    /// 0 stops dead on release.
    pub drift: f64,
    /// Two-finger scroll pans the canvas over empty space, and with the
    /// pointer modifier held anywhere, windows included.
    pub scroll_pan: bool,
    /// Gain applied to touchpad swipes and scrolls that pan the canvas.
    pub touchpad_pan_speed: f64,
    /// Fingers of the swipe that pans the canvas anywhere (3 or 4). 0 off.
    pub swipe_pan_fingers: u32,
    /// Pinch zooms the canvas around the pointer over empty space, and with
    /// the pointer modifier held anywhere.
    pub pinch_zoom: bool,
    /// The pointer modifier plus a left drag pans the canvas, over windows
    /// too; the same drag with Shift moves the window instead.
    pub modifier_drag_pans: bool,
    /// Dragging a window to the screen edge pans the canvas.
    pub edge_pan: bool,
    /// Width in pixels of the band along an edge that pans. The outer fifth
    /// of the band is a dead zone, and speed ramps up toward the edge.
    pub edge_pan_zone: i32,
    /// Panning speed in screen pixels per second at the very edge.
    pub edge_pan_speed: f64,
    /// Screen pixels of room left around windows by `ocean-fit-all` and
    /// `ocean-frame-window`.
    pub fit_padding: i32,
}

impl Default for OceanNavConfig {
    fn default() -> Self {
        Self {
            camera_speed: 12.0,
            drift: 0.5,
            scroll_pan: true,
            touchpad_pan_speed: 1.5,
            swipe_pan_fingers: 3,
            pinch_zoom: true,
            modifier_drag_pans: true,
            edge_pan: true,
            edge_pan_zone: 80,
            edge_pan_speed: 900.0,
            fit_padding: 80,
        }
    }
}

/// Applies one `ocean { key = value }` entry if `key` is a navigation key.
/// Returns false for any other key so the caller can keep matching.
pub(super) fn apply_nav_key(cfg: &mut OceanNavConfig, key: &str, value: &str) -> bool {
    match key {
        "camera_speed" => set_f64_clamped(
            &mut cfg.camera_speed,
            "ocean.camera_speed",
            value,
            1.0,
            60.0,
        ),
        "drift" => set_f64_clamped(&mut cfg.drift, "ocean.drift", value, 0.0, 5.0),
        "scroll_pan" => set_bool(&mut cfg.scroll_pan, "ocean.scroll_pan", value),
        "touchpad_pan_speed" => set_f64_clamped(
            &mut cfg.touchpad_pan_speed,
            "ocean.touchpad_pan_speed",
            value,
            0.1,
            10.0,
        ),
        "swipe_pan_fingers" => match value.trim().parse::<u32>() {
            Ok(fingers @ (0 | 3 | 4)) => cfg.swipe_pan_fingers = fingers,
            _ => tracing::warn!(
                value,
                "Expected ocean.swipe_pan_fingers 0 (off), 3 or 4, ignoring"
            ),
        },
        "pinch_zoom" => set_bool(&mut cfg.pinch_zoom, "ocean.pinch_zoom", value),
        "modifier_drag_pans" => set_bool(
            &mut cfg.modifier_drag_pans,
            "ocean.modifier_drag_pans",
            value,
        ),
        "edge_pan" => set_bool(&mut cfg.edge_pan, "ocean.edge_pan", value),
        "edge_pan_zone" => set_i32_clamped(
            &mut cfg.edge_pan_zone,
            "ocean.edge_pan_zone",
            value,
            10,
            400,
        ),
        "edge_pan_speed" => set_f64_clamped(
            &mut cfg.edge_pan_speed,
            "ocean.edge_pan_speed",
            value,
            50.0,
            6000.0,
        ),
        "fit_padding" => set_i32_clamped(&mut cfg.fit_padding, "ocean.fit_padding", value, 0, 400),
        _ => return false,
    }
    true
}

/// Every key [`apply_nav_key`] accepts (the list in `apply_ocean_block`
/// mirrors it for did-you-mean suggestions).
#[cfg(test)]
const NAV_KEYS: &[&str] = &[
    "camera_speed",
    "drift",
    "scroll_pan",
    "touchpad_pan_speed",
    "swipe_pan_fingers",
    "pinch_zoom",
    "modifier_drag_pans",
    "edge_pan",
    "edge_pan_zone",
    "edge_pan_speed",
    "fit_padding",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_parse_and_out_of_range_values_clamp() {
        let mut cfg = OceanNavConfig::default();
        assert!(apply_nav_key(&mut cfg, "camera_speed", "500"));
        assert_eq!(cfg.camera_speed, 60.0);
        assert!(apply_nav_key(&mut cfg, "drift", "-3"));
        assert_eq!(cfg.drift, 0.0);
        assert!(apply_nav_key(&mut cfg, "swipe_pan_fingers", "4"));
        assert_eq!(cfg.swipe_pan_fingers, 4);
        assert!(apply_nav_key(&mut cfg, "swipe_pan_fingers", "7"));
        assert_eq!(cfg.swipe_pan_fingers, 4, "a bad finger count is ignored");
        assert!(apply_nav_key(&mut cfg, "edge_pan_zone", "9999"));
        assert_eq!(cfg.edge_pan_zone, 400);
        assert!(apply_nav_key(&mut cfg, "edge_pan", "false"));
        assert!(!cfg.edge_pan);
        assert!(!apply_nav_key(&mut cfg, "camera_step", "100"));
    }

    #[test]
    fn every_listed_key_is_accepted() {
        let mut cfg = OceanNavConfig::default();
        for key in NAV_KEYS {
            let value = if matches!(
                *key,
                "scroll_pan" | "pinch_zoom" | "modifier_drag_pans" | "edge_pan"
            ) {
                "true"
            } else {
                "3"
            };
            assert!(apply_nav_key(&mut cfg, key, value), "{key}");
        }
    }
}
