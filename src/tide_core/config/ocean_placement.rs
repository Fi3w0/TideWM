//! `ocean { placement }`: where a newly mapped Ocean window goes.

use super::spatial::OceanConfig;

/// How Ocean places a window the moment it maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OceanPlacement {
    /// A free window opens beside the focused window (or its cluster) at its
    /// own size. Nothing else moves or shrinks; the canvas grows instead.
    #[default]
    Beside,
    /// The window is tiled into the nearest reef, which divides its area.
    Reef,
}

impl OceanPlacement {
    pub(super) fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "beside" | "free" | "canvas" => Some(Self::Beside),
            "reef" | "tile" | "tiled" => Some(Self::Reef),
            _ => None,
        }
    }
}

impl OceanConfig {
    /// True when new windows open as free windows beside the focused one.
    pub(crate) fn places_beside(&self) -> bool {
        self.placement == OceanPlacement::Beside
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_parses_names_and_rejects_the_rest() {
        assert_eq!(
            OceanPlacement::parse("beside"),
            Some(OceanPlacement::Beside)
        );
        assert_eq!(OceanPlacement::parse(" Reef "), Some(OceanPlacement::Reef));
        assert_eq!(OceanPlacement::parse("tiled"), Some(OceanPlacement::Reef));
        assert_eq!(OceanPlacement::parse("centre"), None);
        assert_eq!(OceanPlacement::default(), OceanPlacement::Beside);
    }

    #[test]
    fn default_config_places_beside() {
        assert!(OceanConfig::default().places_beside());
    }
}
