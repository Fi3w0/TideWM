//! What an Ocean output draws: the world through its camera, or while the
//! Ocean overview is up, the same windows marked for the query.

use smithay::{output::Output, utils::Point};

use super::Tide;
use crate::placement::{CardEmphasis, PlacedWindow, PlacementStack};

impl Tide {
    /// The placements of an Ocean output.
    pub(super) fn ocean_render_placements(&self, output: &Output) -> Option<Vec<PlacedWindow>> {
        let output_geo = self.space.output_geometry(output)?;
        let mut placements = self.spatial.ocean.placements(
            &output.name(),
            output_geo,
            self.config.gaps,
            self.config.bsp_split_bias,
        );
        if self.ocean_overview_owns(output) {
            // Every window is shown at its world rectangle, a fullscreen or
            // maximized one too: they would hide the rest.
            return Some(self.ocean_overview_marked(placements));
        }
        placements.retain_mut(|placement| {
            let Some(surface) = placement.surface() else {
                return true;
            };
            if let Some(fullscreen) = self.fullscreen.get(surface) {
                if fullscreen.output != output.name() {
                    return false;
                }
                placement.rect = output_geo;
                placement.view_offset = Point::from((0.0, 0.0));
                placement.view_scale = 1.0;
                placement.stack = PlacementStack::Fullscreen;
                return true;
            }
            if self
                .maximized
                .get(surface)
                .is_some_and(|entry| entry.output == output.name())
            {
                let area = self.output_tiling_area(output).unwrap_or(output_geo);
                placement.rect = crate::layout::inset(area, self.config.gaps);
                placement.view_offset = Point::from((0.0, 0.0));
                placement.view_scale = 1.0;
            }
            true
        });
        Some(placements)
    }

    /// `placements` marked for the overview: the selected window wears the
    /// active border, matches (and the window under the pointer) a faint
    /// one, and while a query is typed the windows that do not match are
    /// dimmed. Without a query nothing is dimmed.
    fn ocean_overview_marked(&self, placements: Vec<PlacedWindow>) -> Vec<PlacedWindow> {
        let Some(overview) = self.ocean_overview.as_ref() else {
            return placements;
        };
        let typed = !overview.query.is_empty();
        let dim = self.config.ocean.overview.dim;
        placements
            .into_iter()
            .map(|placement| {
                let Some(surface) = placement.surface().cloned() else {
                    return placement;
                };
                let matches = !typed || overview.matching.contains(&surface);
                let emphasis = if overview.selected.as_ref() == Some(&surface) {
                    CardEmphasis::Selected
                } else if overview.hovered.as_ref() == Some(&surface) || (typed && matches) {
                    CardEmphasis::Hovered
                } else {
                    CardEmphasis::Plain
                };
                let placement = placement.with_emphasis(emphasis);
                if matches {
                    placement
                } else {
                    placement.with_dim(dim)
                }
            })
            .collect()
    }
}
