//! The spread's scene: every window of the output as a card in one flat grid.
//!
//! Like the rows, the scene is built from the same preview placements the
//! backends already draw and is rebuilt whenever it is read, so it always
//! matches the engine. Which windows it holds is the scope: every workspace
//! of the output, or only the current one. Windows of other workspaces are
//! faded, and picking one switches to its workspace.
//!
//! A card travels from where its window really is to its slot with the zoom
//! spring: the current workspace's cards from their real rectangles, the
//! other workspaces' cards from half size at their own slot, behind them,
//! and they fade in and out with the zoom (a card that has no place on the
//! real desktop would otherwise pop in or out at its ends).

use std::collections::HashSet;

use smithay::{
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle},
};

use super::{
    overview_scene::{card_throttle, CardIdentity},
    Tide,
};
use crate::{
    config::SpreadScope,
    placement::{PlacedWindow, PlacementStack},
    tide_core::{
        classic_depth_overview::parked_dim,
        overview::{
            model::{Card, OverviewScene},
            spread::{self, SpreadItem, SpreadParams},
        },
    },
};

/// Windows past this many are left out, so a runaway client cannot make the
/// grid slow.
const MAX_CARDS: usize = 256;
/// Where a card of another workspace starts, as a fraction of its slot size.
const EMERGE_SCALE: f64 = 0.5;

/// One window to lay out: its preview and which workspace it belongs to.
struct Candidate {
    preview: PlacedWindow,
    surface: WlSurface,
    workspace: u32,
    /// On the workspace the real desktop shows (pinned windows included).
    current: bool,
}

impl Tide {
    /// The windows the spread shows on `output`, the current workspace's
    /// first. A window appears once: a pinned one in the current workspace,
    /// a tab group by its visible tab only, no scratchpad window.
    #[allow(clippy::mutable_key_type)] // the dedupe set is keyed by surface handle
    fn spread_candidates(&self, output: &Output) -> Vec<Candidate> {
        let name = output.name();
        let Some(output_geo) = self.space.output_geometry(output) else {
            return Vec::new();
        };
        let area = self.output_tiling_area(output).unwrap_or(output_geo);
        let active = self.spatial.workspaces.layout.active_workspace(&name);
        let mut workspaces = match self.config.overview.spread_scope {
            SpreadScope::Workspace => vec![active],
            SpreadScope::Output => self.populated_overview_workspaces(&name),
        };
        workspaces.retain(|workspace| *workspace != active);
        workspaces.insert(0, active);

        let mut seen: HashSet<WlSurface> = HashSet::new();
        let mut result = Vec::new();
        for workspace in workspaces {
            let mut previews = Vec::new();
            if workspace == active {
                previews = self.overview_pinned_previews(output);
            }
            self.append_overview_previews(&name, workspace, area, output_geo, None, &mut previews);
            for preview in previews {
                let Some(surface) = preview.surface().cloned() else {
                    continue;
                };
                if self.group_hides_member(&surface) || !seen.insert(surface.clone()) {
                    continue;
                }
                result.push(Candidate {
                    preview,
                    surface,
                    workspace,
                    current: workspace == active,
                });
                if result.len() >= MAX_CARDS {
                    return result;
                }
            }
        }
        result
    }

    /// Whether `surface` is a member of a tab group other than the visible
    /// tab. The layout only holds the visible one; this keeps it that way if
    /// a hidden member ever shows up in a preview.
    fn group_hides_member(&self, surface: &WlSurface) -> bool {
        self.group_of(surface).is_some_and(|index| {
            let group = &self.groups[index];
            group.members.len() > 1 && &group.members[group.active].surface != surface
        })
    }

    /// The grid's area: the usable part of the output less the padding.
    fn spread_area(&self, output: &Output) -> Option<Rectangle<i32, Logical>> {
        let output_geo = self.space.output_geometry(output)?;
        let usable = self.output_tiling_area(output).unwrap_or(output_geo);
        let padding = self.config.overview.spread_padding.max(0);
        let w = (usable.size.w - 2 * padding).max(1);
        let h = (usable.size.h - 2 * padding).max(1);
        Some(Rectangle::new(
            Point::from((usable.loc.x + padding, usable.loc.y + padding)),
            (w, h).into(),
        ))
    }

    /// The spread of `output` at the zoom `progress` (`0` the desktop, `1`
    /// the grid).
    pub(super) fn spread_scene(&self, output: &Output, progress: f64) -> Option<OverviewScene> {
        let name = output.name();
        let config = &self.config.overview;
        let candidates = self.spread_candidates(output);
        let items: Vec<SpreadItem> = candidates
            .iter()
            .map(|candidate| SpreadItem {
                source: candidate.preview.rect,
            })
            .collect();
        let slots = spread::layout(
            &items,
            &SpreadParams {
                area: self.spread_area(output)?,
                gap: config.gap,
                title_room: if config.spread_titles {
                    crate::overview_title::TITLE_ROOM
                } else {
                    0
                },
                max_upscale: f64::from(config.spread_max_upscale),
            },
        );
        let p = progress.max(0.0);
        let mut scene = OverviewScene {
            placements: Vec::with_capacity(slots.len()),
            cards: Vec::with_capacity(slots.len()),
            rows: Vec::new(),
        };
        let mut live_cards = 0usize;
        for (candidate, slot) in candidates.into_iter().zip(slots) {
            let source = candidate.preview.rect;
            let target = slot.rect;
            let to = f64::from(target.size.w) / f64::from(source.size.w.max(1));
            // Where the card starts: its window, or half size at its slot.
            let (from, from_loc) = if candidate.current {
                (1.0, (f64::from(source.loc.x), f64::from(source.loc.y)))
            } else {
                let from = to * EMERGE_SCALE;
                (
                    from,
                    (
                        f64::from(target.loc.x)
                            + (f64::from(target.size.w) - f64::from(source.size.w) * from) / 2.0,
                        f64::from(target.loc.y)
                            + (f64::from(target.size.h) - f64::from(source.size.h) * from) / 2.0,
                    ),
                )
            };
            let scale = from + (to - from) * p;
            let top_left = Point::<f64, Logical>::from((
                from_loc.0 + (f64::from(target.loc.x) - from_loc.0) * p,
                from_loc.1 + (f64::from(target.loc.y) - from_loc.1) * p,
            ));
            let origin = Point::from((
                top_left.x - f64::from(source.loc.x) * scale,
                top_left.y - f64::from(source.loc.y) * scale,
            ));
            let mut placement = candidate
                .preview
                .transformed(scale, origin)
                .without_lifecycle_animation()
                .with_stack(PlacementStack::Normal);
            let identity = CardIdentity {
                output: &name,
                surface: &candidate.surface,
            };
            let emphasis = self.overview_emphasis(&identity);
            let mut dim = if candidate.current {
                0.0
            } else {
                config.spread_fade * p.clamp(0.0, 1.0) as f32
            };
            if placement.parked {
                dim = dim.max(parked_dim(config.dim, p));
            }
            // A card whose window is not on the desktop (another workspace, a
            // parked one) has nowhere to land: it fades with the zoom, so it
            // is gone by the time the zoom is.
            let fade = if candidate.current && !placement.parked {
                1.0
            } else {
                p.clamp(0.0, 1.0) as f32
            };
            placement = placement
                .with_fade(fade)
                .with_dim(dim)
                .with_emphasis(emphasis)
                .with_frame_throttle(card_throttle(
                    config,
                    candidate.current,
                    emphasis,
                    &mut live_cards,
                ));
            scene.cards.push(Card {
                surface: candidate.surface,
                workspace: candidate.workspace,
                row: slot.row,
                visible: placement.rect,
            });
            scene.placements.push(placement);
        }
        Some(scene)
    }
}
