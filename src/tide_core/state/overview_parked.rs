//! Depth Deck windows in the live overview.
//!
//! A parked window has no tile, but it still belongs to a workspace, so its
//! row shows it: a dimmed card in a tray along the row's bottom edge
//! (`classic_depth_overview`). Picking the card recalls the window through
//! the same path the deck's own pick takes (`select_depth_deck`), so the
//! overview adds no recall logic of its own.

use std::time::Instant;

use smithay::{
    backend::renderer::element::{
        solid::{SolidColorBuffer, SolidColorRenderElement},
        Kind,
    },
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, Scale},
};

use super::Tide;
use crate::{backend::udev::OutputRenderElements, placement::PlacedWindow};

/// How dark a parked card is. It is the overview's flat dim, applied to the
/// card itself, and stays visible even with `overview { dim = 0 }` so a
/// parked window never looks like one on the desktop.
const PARKED_DIM: f32 = 0.55;

impl Tide {
    /// One row's cards as previews, frontmost first: the workspace's parked
    /// Depth Deck windows, then what `append_workspace_previews` gives.
    pub(super) fn append_overview_previews(
        &self,
        output_name: &str,
        workspace: u32,
        area: Rectangle<i32, Logical>,
        output_geo: Rectangle<i32, Logical>,
        result: &mut Vec<PlacedWindow>,
    ) {
        let parked: Vec<_> = self
            .spatial
            .workspaces
            .classic_depth
            .entries_for(output_name, workspace)
            .collect();
        let sizes: Vec<_> = parked
            .iter()
            .map(|entry| entry.window.geometry().size)
            .collect();
        let rects = crate::tide_core::classic_depth_overview::tray_rects(area, &sizes);
        result.extend(parked.iter().zip(rects).map(|(entry, rect)| {
            PlacedWindow::preview(entry.window.clone(), rect).with_parked(true)
        }));
        self.append_workspace_previews(
            output_name,
            workspace,
            area,
            output_geo,
            Point::from((0.0, 0.0)),
            result,
        );
    }

    /// Whether the overview on `output_name` draws `surface` as a parked card.
    pub(super) fn overview_shows_parked(&self, surface: &WlSurface, output_name: &str) -> bool {
        self.spatial
            .workspaces
            .classic_depth
            .entry(surface)
            .is_some_and(|entry| entry.output == output_name)
    }

    /// Recalls a parked window the way the deck's own pick does: select its
    /// slot, then run `select_depth_deck`. Returns whether it left the deck.
    pub(crate) fn recall_parked_window(&mut self, surface: &WlSurface) -> bool {
        let deck = &mut self.spatial.workspaces.classic_depth;
        let Some((output, workspace)) = deck
            .entry(surface)
            .map(|entry| (entry.output.clone(), entry.workspace))
        else {
            return false;
        };
        let Some(slot) = deck
            .entries_for(&output, workspace)
            .position(|entry| &entry.surface == surface)
        else {
            return false;
        };
        if !deck.open(output, workspace) {
            return false;
        }
        deck.cycle(slot as isize);
        self.select_depth_deck();
        let recalled = self
            .spatial
            .workspaces
            .classic_depth
            .entry(surface)
            .is_none();
        if !recalled {
            self.close_depth_deck();
        }
        recalled
    }

    /// The flat dim over every parked card in `placements`.
    pub(crate) fn overview_parked_dims(
        &mut self,
        output: &Output,
        placements: &[PlacedWindow],
    ) -> Vec<OutputRenderElements> {
        if !self.live_overview_owns(output) || !placements.iter().any(|p| p.parked) {
            return Vec::new();
        }
        let Some(output_geo) = self.space.output_geometry(output) else {
            return Vec::new();
        };
        let scale = Scale::from(output.current_scale().fractional_scale());
        let Some(overview) = self.live_overview.as_mut() else {
            return Vec::new();
        };
        let alpha = PARKED_DIM * overview.progress(Instant::now()).clamp(0.0, 1.0) as f32;
        let parked: Vec<Rectangle<i32, Logical>> = placements
            .iter()
            .filter(|placement| placement.parked)
            .map(|placement| {
                placement
                    .clip
                    .and_then(|clip| clip.intersection(placement.rect))
                    .unwrap_or(placement.rect)
            })
            .collect();
        overview
            .parked_buffers
            .resize_with(parked.len().max(overview.parked_buffers.len()), || {
                SolidColorBuffer::new((0, 0), [0.0, 0.0, 0.0, 1.0])
            });
        parked
            .iter()
            .enumerate()
            .map(|(index, rect)| {
                let buffer = &mut overview.parked_buffers[index];
                buffer.update(rect.size, [0.0, 0.0, 0.0, 1.0]);
                OutputRenderElements::Dim(SolidColorRenderElement::from_buffer(
                    buffer,
                    (rect.loc - output_geo.loc).to_physical_precise_round(scale),
                    scale,
                    alpha,
                    Kind::Unspecified,
                ))
            })
            .collect()
    }
}
