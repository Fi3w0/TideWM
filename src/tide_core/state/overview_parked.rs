//! Depth Deck windows in the live overview.
//!
//! A parked window has no tile, but it still belongs to a workspace, so its
//! row shows it: small dimmed cards in a trailing slot after the row's last
//! tile (`classic_depth_overview`). Picking one recalls the window through
//! the same path the deck's own pick takes (`select_depth_deck`), so the
//! overview adds no recall logic of its own.
//!
//! A dimmed card is its window at lower opacity over a black backing of the
//! card's own shape. The backing is the border shader filled to the middle,
//! so the card has exactly the rounding of every other card.

use smithay::{
    backend::renderer::{element::utils::CropRenderElement, gles::GlesPixelProgram},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, Scale},
};

use super::Tide;
use crate::{
    backend::udev::OutputRenderElements,
    config::{BorderConfig, BorderPlacement},
    placement::PlacedWindow,
    tide_core::classic_depth_overview::{slot_rects, SLOT_GAP},
};

impl Tide {
    /// One row's cards as previews: what `append_workspace_previews` gives,
    /// then the workspace's parked Depth Deck windows in the trailing slot.
    /// `max_right` is the model-space x the slot may reach, `None` for a
    /// clipped row, which crops the slot like any other card.
    pub(super) fn append_overview_previews(
        &self,
        output_name: &str,
        workspace: u32,
        area: Rectangle<i32, Logical>,
        output_geo: Rectangle<i32, Logical>,
        max_right: Option<i32>,
        result: &mut Vec<PlacedWindow>,
    ) {
        let first_new = result.len();
        self.append_workspace_previews(
            output_name,
            workspace,
            area,
            output_geo,
            Point::from((0.0, 0.0)),
            result,
        );
        let parked: Vec<_> = self
            .spatial
            .workspaces
            .classic_depth
            .entries_for(output_name, workspace)
            .collect();
        if parked.is_empty() {
            return;
        }
        let tiles_right = result[first_new..]
            .iter()
            .filter(|placement| !placement.is_floating())
            .map(|placement| placement.rect.loc.x + placement.rect.size.w)
            .max()
            .unwrap_or(area.loc.x);
        let sizes: Vec<_> = parked
            .iter()
            .map(|entry| entry.window.geometry().size)
            .collect();
        let rects = slot_rects(area, tiles_right, &sizes, max_right);
        result.extend(parked.iter().zip(rects).map(|(entry, rect)| {
            PlacedWindow::preview(entry.window.clone(), rect).with_parked(true)
        }));
    }

    /// The model-space x a row's trailing slot may reach: the output's right
    /// edge, less the slot's own gap, seen through the row's `scale` and
    /// `origin`. Clipped rows have no limit.
    pub(super) fn overview_slot_limit(
        output_geo: Rectangle<i32, Logical>,
        scale: f64,
        origin_x: f64,
        clipped: bool,
    ) -> Option<i32> {
        if clipped {
            return None;
        }
        let right = f64::from(output_geo.loc.x + output_geo.size.w - SLOT_GAP / 2);
        Some(((right - origin_x) / scale.max(0.01)).floor() as i32)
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

    /// The black behind a dimmed card, behind its surface and in front of its
    /// shadow: the card's rounded shape filled to the middle, as faint as the
    /// card's fade. Cropped like the card when its row clips it. `None` for a
    /// card that is not dimmed or has faded out.
    pub(crate) fn window_dim_backing(
        &self,
        output: &Output,
        placement: &PlacedWindow,
        surface: &WlSurface,
        program: GlesPixelProgram,
    ) -> Option<OutputRenderElements> {
        if placement.dim <= 0.0 || placement.fade <= 0.0 {
            return None;
        }
        let output_geo = self.space.output_geometry(output)?;
        let output_scale = output.current_scale().fractional_scale();
        let rect = Rectangle::new(placement.rect.loc - output_geo.loc, placement.rect.size);
        let mut rounding = self.rounding_config_for_surface(surface);
        if !crate::config::decoration_scale::is_identity(placement.decoration_scale) {
            rounding = rounding.scaled(placement.decoration_scale);
        }
        if !rounding.enabled {
            rounding.radii = [0.0; 4];
        }
        rounding.radii = placement.cut().square_cut_corners(rounding.radii);
        let black = [0.0, 0.0, 0.0, 1.0];
        // Wider than the card is deep: nothing is left inside the border.
        let fill = BorderConfig {
            enabled: true,
            width: 10_000.0,
            placement: BorderPlacement::Inside,
            inactive_from: black,
            inactive_to: black,
            inactive_opacity: placement.fade,
            animate: false,
            radius_offset: 0.0,
            ..BorderConfig::default()
        };
        let id = smithay::backend::renderer::element::Id::from(surface).namespaced(0x0d13);
        let element = crate::decoration::BorderElement::new(
            &id,
            rect.to_physical_precise_round(output_scale),
            output_scale,
            program,
            &rounding,
            &fill,
            false,
            false,
            0.0,
        );
        match self.placement_crop(output, placement) {
            None => Some(OutputRenderElements::Border(element)),
            Some(crop) => CropRenderElement::from_element(element, Scale::from(output_scale), crop)
                .map(OutputRenderElements::CroppedBorder),
        }
    }
}
