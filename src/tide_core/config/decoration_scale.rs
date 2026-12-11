//! Scaling of decoration geometry with a scaled placement.
//!
//! A window drawn at a fraction of its size (a live overview card) must
//! carry a border, corner radius and shadow in the same proportion, or the
//! decoration stays at full size around a small window. Only distances in
//! logical pixels scale. Colors, opacity, exponents and the antialias width
//! (physical pixels) do not.

use super::{BorderConfig, RoundingConfig, ShadowConfig};

/// True when `factor` changes nothing, so callers can skip the clone.
pub(crate) fn is_identity(factor: f64) -> bool {
    (factor - 1.0).abs() < 1e-6
}

impl BorderConfig {
    pub(crate) fn scaled(&self, factor: f64) -> Self {
        let factor = factor as f32;
        Self {
            width: self.width * factor,
            radius_offset: self.radius_offset * factor,
            ..self.clone()
        }
    }
}

impl RoundingConfig {
    pub(crate) fn scaled(&self, factor: f64) -> Self {
        let factor = factor as f32;
        Self {
            radii: self.radii.map(|radius| radius * factor),
            ..self.clone()
        }
    }
}

impl ShadowConfig {
    pub(crate) fn scaled(&self, factor: f64) -> Self {
        let factor = factor as f32;
        Self {
            softness: self.softness * factor,
            spread: self.spread * factor,
            offset: (self.offset.0 * factor, self.offset.1 * factor),
            corner_radius: self.corner_radius * factor,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_scale_is_the_identity() {
        assert!(is_identity(1.0));
        assert!(!is_identity(0.5));
        let border = BorderConfig::default();
        assert_eq!(border.scaled(1.0).width, border.width);
        let rounding = RoundingConfig::default();
        assert_eq!(rounding.scaled(1.0).radii, rounding.radii);
        let shadow = ShadowConfig::default();
        assert_eq!(shadow.scaled(1.0).softness, shadow.softness);
    }

    #[test]
    fn border_width_and_radius_scale_linearly() {
        let border = BorderConfig {
            width: 4.0,
            radius_offset: 2.0,
            ..BorderConfig::default()
        };
        let scaled = border.scaled(0.5);
        assert_eq!(scaled.width, 2.0);
        assert_eq!(scaled.radius_offset, 1.0);
        assert_eq!(scaled.active_from, border.active_from);
        assert_eq!(scaled.antialias, border.antialias);
    }

    #[test]
    fn rounding_radii_scale_and_keep_the_shape() {
        let rounding = RoundingConfig {
            radii: [12.0, 8.0, 4.0, 0.0],
            ..RoundingConfig::default()
        };
        let scaled = rounding.scaled(0.25);
        assert_eq!(scaled.radii, [3.0, 2.0, 1.0, 0.0]);
        assert_eq!(scaled.power, rounding.power);
        assert_eq!(scaled.antialias, rounding.antialias);
    }

    #[test]
    fn shadow_geometry_scales_but_color_and_opacity_do_not() {
        let shadow = ShadowConfig {
            softness: 32.0,
            spread: -4.0,
            offset: (0.0, 10.0),
            corner_radius: 12.0,
            ..ShadowConfig::default()
        };
        let scaled = shadow.scaled(0.5);
        assert_eq!(scaled.softness, 16.0);
        assert_eq!(scaled.spread, -2.0);
        assert_eq!(scaled.offset, (0.0, 5.0));
        assert_eq!(scaled.corner_radius, 6.0);
        assert_eq!(scaled.color, shadow.color);
        assert_eq!(scaled.opacity, shadow.opacity);
        assert_eq!(scaled.render_power, shadow.render_power);
    }

    /// The border element rounds `width * output_scale` to whole physical
    /// pixels (at least one). A scaled width has to land on the same pixel
    /// count as the proportional full-size one at every fractional scale.
    #[test]
    fn scaled_borders_round_to_whole_physical_pixels_at_fractional_scales() {
        let border = BorderConfig {
            width: 4.0,
            ..BorderConfig::default()
        };
        for (output_scale, zoom, expected) in [
            (1.25, 0.5, 3.0),
            (1.5, 0.5, 3.0),
            (1.75, 0.5, 4.0),
            (1.25, 0.25, 1.0),
            (1.5, 0.25, 2.0),
            (1.75, 0.25, 2.0),
            (1.75, 0.05, 1.0),
        ] {
            let width = (border.scaled(zoom).width * output_scale as f32)
                .round()
                .max(1.0);
            assert_eq!(width, expected, "scale {output_scale}, zoom {zoom}");
        }
    }

    #[test]
    fn scaled_radii_stay_proportional_in_physical_pixels() {
        let rounding = RoundingConfig::default();
        for output_scale in [1.25_f32, 1.5, 1.75] {
            let full = rounding.radii[0] * output_scale;
            let card = rounding.scaled(0.5).radii[0] * output_scale;
            assert!((card * 2.0 - full).abs() < 1e-4);
        }
    }
}
