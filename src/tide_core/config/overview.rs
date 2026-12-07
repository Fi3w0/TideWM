//! `overview { }`: the live workspace overview.
//!
//! Off by default. With `live = false` the old schematic overview is what
//! `toggle-overview` opens, exactly as before.

use super::*;
use animation::spring_curve_rejection;

/// What the overview shows. Rows are one scaled live row per workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverviewMode {
    Rows,
}

/// The overview's zoom spring: mass, stiffness and damping, checked with the
/// same limits as an animation `spring(...)` curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverviewCurve {
    pub mass: f64,
    pub stiffness: f64,
    pub damping: f64,
}

impl OverviewCurve {
    /// Critically damped (`damping = 2 * sqrt(stiffness * mass)`), so the
    /// zoom settles without overshoot.
    pub const DEFAULT: Self = Self {
        mass: 1.0,
        stiffness: 800.0,
        damping: 56.6,
    };

    /// Parses `spring(mass, stiffness, damping)`.
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        if let Some(reason) = spring_curve_rejection(value) {
            return Err(reason);
        }
        let normalized = value.trim().to_ascii_lowercase();
        let numbers: Vec<f64> = normalized
            .strip_prefix("spring(")
            .and_then(|rest| rest.strip_suffix(')'))
            .map(|inner| {
                inner
                    .split(',')
                    .filter_map(|part| part.trim().parse::<f64>().ok())
                    .collect()
            })
            .unwrap_or_default();
        match numbers.as_slice() {
            [mass, stiffness, damping] => Ok(Self {
                mass: *mass,
                stiffness: *stiffness,
                damping: *damping,
            }),
            _ => Err("the overview curve is a spring: spring(mass, stiffness, damping)"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverviewConfig {
    /// Open the live overview instead of the schematic one.
    pub live: bool,
    pub mode: OverviewMode,
    /// How small a row is drawn, as a fraction of the screen.
    pub zoom: f32,
    pub curve: OverviewCurve,
}

impl Default for OverviewConfig {
    fn default() -> Self {
        Self {
            live: false,
            mode: OverviewMode::Rows,
            zoom: 0.5,
            curve: OverviewCurve::DEFAULT,
        }
    }
}

pub(super) fn apply_overview_block(cfg: &mut OverviewConfig, body: &[waves::Entry]) {
    for (entry, _source) in warnings::located(body) {
        let waves::Entry::Assign(key, value) = entry else {
            warnings::unexpected_entry(entry, "overview", &[]);
            continue;
        };
        warnings::match_names!(key.as_str(), "key", "overview", {
            "live" => set_bool(&mut cfg.live, key, value),
            "mode" => match value.as_str() {
                "rows" => cfg.mode = OverviewMode::Rows,
                _ => tracing::warn!(value, "Expected overview.mode as rows, ignoring"),
            },
            "zoom" => {
                if let Some(zoom) = parse_f32_clamped(value, 0.1, 0.75, key) {
                    cfg.zoom = zoom;
                }
            },
            "curve" => match OverviewCurve::parse(value) {
                Ok(curve) => cfg.curve = curve,
                Err(reason) => tracing::warn!(value, reason, "Invalid overview.curve, ignoring"),
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lowered(source: &str) -> OverviewConfig {
        let entries =
            crate::wave::evaluate(source, std::path::Path::new("test.wave")).expect("evaluates");
        lower_entries(&entries).overview
    }

    #[test]
    fn defaults_are_the_documented_ones() {
        let config = OverviewConfig::default();
        assert!(!config.live);
        assert_eq!(config.mode, OverviewMode::Rows);
        assert_eq!(config.zoom, 0.5);
        assert_eq!(config.curve, OverviewCurve::DEFAULT);
        // Critically damped: no overshoot out of the box.
        let critical = 2.0 * (config.curve.mass * config.curve.stiffness).sqrt();
        assert!(config.curve.damping >= critical - 0.1);
    }

    #[test]
    fn an_empty_block_keeps_every_default() {
        assert_eq!(lowered("overview {\n}\n"), OverviewConfig::default());
        assert_eq!(lowered(""), OverviewConfig::default());
    }

    #[test]
    fn the_documented_defaults_parse_to_the_defaults() {
        let written = "overview {\n live = false\n mode = rows\n zoom = 0.5\n curve = \"spring(1, 800, 56.6)\"\n}\n";
        assert_eq!(lowered(written), OverviewConfig::default());
    }

    #[test]
    fn keys_parse() {
        let config = lowered(
            "overview {\n live = true\n zoom = 0.4\n curve = \"spring(1, 500, 44.8)\"\n}\n",
        );
        assert!(config.live);
        assert_eq!(config.zoom, 0.4);
        assert_eq!(
            config.curve,
            OverviewCurve {
                mass: 1.0,
                stiffness: 500.0,
                damping: 44.8
            }
        );
    }

    #[test]
    fn zoom_is_clamped() {
        assert_eq!(lowered("overview {\n zoom = 0.01\n}\n").zoom, 0.1);
        assert_eq!(lowered("overview {\n zoom = 4\n}\n").zoom, 0.75);
    }

    #[test]
    fn bad_values_keep_the_previous_ones() {
        let config = lowered(
            "overview {\n live = maybe\n mode = spread\n zoom = wide\n curve = ease-out\n}\n",
        );
        assert_eq!(config, OverviewConfig::default());
        let config = lowered("overview {\n curve = \"spring(1, 0, 5)\"\n}\n");
        assert_eq!(config.curve, OverviewCurve::DEFAULT);
    }

    #[test]
    fn the_curve_needs_three_numbers() {
        assert!(OverviewCurve::parse("spring(1, 800)").is_err());
        assert!(OverviewCurve::parse("cubic-out").is_err());
        assert!(OverviewCurve::parse("spring(1, 800, 56.6)").is_ok());
    }
}
