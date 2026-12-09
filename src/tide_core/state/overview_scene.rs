//! The live overview's scene: one scaled row per workspace, built from the
//! same preview placements swim and the vertical slide use.
//!
//! Everything here is read-only. The scene is rebuilt whenever a backend, the
//! capture path or hit testing asks for it, so it always matches the engine.

use std::time::Duration;

use smithay::{
    output::Output,
    utils::{Logical, Point, Rectangle, Size},
};

use super::Tide;
use crate::{
    placement::{CardEmphasis, PlacedWindow},
    tide_core::overview::{
        geometry::{RowLayout, RowTransform},
        model::{Card, OverviewScene, RowGeometry},
    },
};

/// A card past the live budget refreshes about once a second.
const BUDGET_THROTTLE: Duration = Duration::from_secs(1);

impl Tide {
    /// The workspaces shown as rows on `output`: every populated one, plus
    /// the current one even when empty. Scratchpads stay out. With Scroll
    /// sections every workspace shares one strip, so there is one row.
    pub(crate) fn overview_workspaces(&self, output_name: &str) -> Vec<u32> {
        let sections = self.spatial.engine.projection()
            == Some(crate::config::WorkspaceProjection::Scroll)
            && self.config.scroll.workspaces == crate::scroll::WorkspaceMode::Sections;
        if sections {
            return vec![self.spatial.workspaces.layout.active_workspace(output_name)];
        }
        self.populated_overview_workspaces(output_name)
    }

    /// Every populated workspace of `output_name` and the current one, with
    /// no regard for Scroll sections. The spread lays out all of them.
    pub(super) fn populated_overview_workspaces(&self, output_name: &str) -> Vec<u32> {
        let active = self.spatial.workspaces.layout.active_workspace(output_name);
        let mut workspaces: Vec<u32> = self
            .spatial
            .workspaces
            .layout
            .populated_workspaces()
            .into_iter()
            .filter(|(name, workspace)| {
                name == output_name && !super::is_scratchpad_workspace(*workspace)
            })
            .map(|(_, workspace)| workspace)
            .collect();
        // A workspace holding only parked windows still has a row.
        workspaces.extend(
            self.spatial
                .workspaces
                .classic_depth
                .occupied_workspaces(output_name)
                .filter(|workspace| !super::is_scratchpad_workspace(*workspace)),
        );
        if !workspaces.contains(&active) {
            workspaces.push(active);
        }
        workspaces.sort_unstable();
        workspaces.dedup();
        workspaces
    }

    /// Whether the live overview can run under the current engine.
    pub(crate) fn live_overview_supported(&self) -> bool {
        self.spatial.engine.ownership() == crate::config::SpatialOwnership::Workspaces
    }

    /// Where each row of `output` sits at `progress` and `focus_row`.
    pub(crate) fn overview_row_layout(
        &self,
        output: &Output,
        rows: usize,
        active: usize,
    ) -> Option<RowLayout> {
        let size = self.space.output_geometry(output)?.size;
        Some(RowLayout {
            width: f64::from(size.w),
            height: f64::from(size.h),
            rows,
            active,
            zoom: f64::from(self.config.overview.zoom),
            gap: f64::from(self.config.overview.gap),
        })
    }

    /// The overview scene of `output` at the given zoom `progress` and
    /// `focus_row`, or `None` when no live overview owns this output.
    pub(crate) fn overview_scene(
        &self,
        output: &Output,
        progress: f64,
        focus_row: f64,
    ) -> Option<OverviewScene> {
        let overview = self.live_overview.as_ref()?;
        let output_name = output.name();
        if overview.output != output_name {
            return None;
        }
        if overview.mode == crate::config::OverviewMode::Spread {
            return self.spread_scene(output, progress);
        }
        let output_geo = self.space.output_geometry(output)?;
        let area = self.output_tiling_area(output).unwrap_or(output_geo);
        let workspaces = self.overview_workspaces(&output_name);
        let active_workspace = self
            .spatial
            .workspaces
            .layout
            .active_workspace(&output_name);
        let active_row = workspaces
            .iter()
            .position(|workspace| *workspace == active_workspace)
            .unwrap_or(0);
        let layout = self.overview_row_layout(output, workspaces.len(), active_row)?;
        let scrolling =
            self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll);
        let clip_rows = scrolling && self.config.overview.clip;

        let mut scene = OverviewScene {
            placements: Vec::new(),
            cards: Vec::new(),
            rows: Vec::new(),
        };
        // Rows nearest the focus draw in front, so a row that spills over
        // its neighbour (`clip = false`) is the one being looked at.
        let mut order: Vec<usize> = (0..workspaces.len()).collect();
        order.sort_by(|a, b| {
            (*a as f64 - focus_row)
                .abs()
                .total_cmp(&(*b as f64 - focus_row).abs())
        });
        let mut live_cards = 0usize;
        for index in order {
            let workspace = workspaces[index];
            let transform = layout.transform(index, focus_row, progress);
            if !layout.visible(transform) {
                continue;
            }
            let row_rect = row_rect(output_geo, layout, transform);
            scene.rows.push(RowGeometry {
                workspace,
                rect: row_rect,
                active: index == active_row,
            });
            // `p -> origin + p * scale` in global coordinates.
            let origin = Point::<f64, Logical>::from((
                f64::from(output_geo.loc.x) * (1.0 - transform.scale) + transform.origin.x,
                f64::from(output_geo.loc.y) * (1.0 - transform.scale) + transform.origin.y,
            ));
            let mut previews = Vec::new();
            self.append_overview_previews(
                &output_name,
                workspace,
                area,
                output_geo,
                Self::overview_slot_limit(output_geo, transform.scale, origin.x, clip_rows),
                &mut previews,
            );
            if index == active_row {
                let mut pinned = self.overview_pinned_previews(output);
                pinned.append(&mut previews);
                previews = pinned;
            }
            for preview in previews {
                let Some(surface) = preview.surface().cloned() else {
                    continue;
                };
                let mut placement = preview
                    .transformed(transform.scale, origin)
                    .without_lifecycle_animation();
                let visible = if clip_rows {
                    placement.rect.intersection(row_rect)
                } else {
                    Some(placement.rect)
                };
                let Some(visible) = visible else {
                    continue;
                };
                // Every card of a clipped row is cropped to the row, whole
                // or cut, so a cut card's border and shadow end where its
                // neighbour's do. The renderer draws the card's own rounding,
                // border and shadow and crops them to this region.
                if clip_rows {
                    placement = placement.with_clip(Some(row_rect));
                }
                let card = CardIdentity {
                    output: &output_name,
                    surface: &surface,
                };
                let emphasis = self.overview_emphasis(&card);
                if placement.parked {
                    placement =
                        placement.with_dim(crate::tide_core::classic_depth_overview::parked_dim(
                            self.config.overview.dim,
                            progress,
                        ));
                }
                placement = placement
                    .with_emphasis(emphasis)
                    .with_frame_throttle(card_throttle(
                        &self.config.overview,
                        index == active_row,
                        emphasis,
                        &mut live_cards,
                    ));
                scene.cards.push(Card {
                    surface,
                    workspace,
                    row: index,
                    visible,
                });
                scene.placements.push(placement);
            }
        }
        Some(scene)
    }

    /// Pinned windows follow the real desktop onto every workspace, so the
    /// overview shows each once, in the current workspace's row.
    pub(super) fn overview_pinned_previews(&self, output: &Output) -> Vec<PlacedWindow> {
        let output_name = output.name();
        let mut result = Vec::new();
        for surface in &self.spatial.workspaces.pinned {
            let Some(tag) = self.spatial.workspaces.floating_workspace.get(surface) else {
                continue;
            };
            if tag.output != output_name {
                continue;
            }
            let rect = self
                .space
                .element_location(&tag.window)
                .map(|location| Rectangle::new(location, tag.window.geometry().size))
                .unwrap_or(tag.rect);
            result.push(
                PlacedWindow::preview(tag.window.clone(), rect)
                    .with_kind(crate::placement::PlacementKind::Floating)
                    .with_pin_mark(true),
            );
        }
        result
    }

    pub(super) fn overview_emphasis(&self, card: &CardIdentity<'_>) -> CardEmphasis {
        let Some(overview) = self.live_overview.as_ref() else {
            return CardEmphasis::Plain;
        };
        let is = |target: &Option<crate::tide_core::overview::model::CardRef>| {
            target
                .as_ref()
                .is_some_and(|t| t.output == card.output && &t.surface == card.surface)
        };
        if is(&overview.selected) {
            CardEmphasis::Selected
        } else if overview.pointer_leads && is(&overview.hovered) {
            CardEmphasis::Hovered
        } else {
            CardEmphasis::Plain
        }
    }
}

pub(super) struct CardIdentity<'a> {
    pub(super) output: &'a str,
    pub(super) surface: &'a smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
}

/// The screen rectangle a row occupies.
fn row_rect(
    output_geo: Rectangle<i32, Logical>,
    layout: RowLayout,
    transform: RowTransform,
) -> Rectangle<i32, Logical> {
    let left = (f64::from(output_geo.loc.x) + transform.origin.x).round() as i32;
    let top = (f64::from(output_geo.loc.y) + transform.origin.y).round() as i32;
    let right = (f64::from(output_geo.loc.x) + transform.origin.x + layout.width * transform.scale)
        .round() as i32;
    let bottom = (f64::from(output_geo.loc.y)
        + transform.origin.y
        + layout.height * transform.scale)
        .round() as i32;
    Rectangle::new(
        Point::from((left, top)),
        Size::from(((right - left).max(1), (bottom - top).max(1))),
    )
}

/// How often a card's window is asked for a new frame.
///
/// Windows on the current workspace are on screen on the real desktop too,
/// so they keep the output's full rate, and so does the card being aimed at.
/// Every other card is paced at `live_fps` (`0` leaves it unpaced). Past
/// `max_live` such cards, taken nearest the focus first, the rest drop to a
/// refresh about once a second.
pub(super) fn card_throttle(
    config: &crate::config::OverviewConfig,
    in_active_row: bool,
    emphasis: CardEmphasis,
    live_cards: &mut usize,
) -> Option<Duration> {
    if in_active_row || emphasis != CardEmphasis::Plain {
        return None;
    }
    *live_cards += 1;
    if *live_cards > config.max_live_cards as usize {
        return Some(BUDGET_THROTTLE);
    }
    (config.live_fps > 0).then(|| Duration::from_secs_f64(1.0 / f64::from(config.live_fps)))
}
