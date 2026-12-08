//! How an overview card wears its border.
//!
//! The selected card gets the user's active border whatever the real focus
//! is, the card under the pointer a faint version of it, and every other card
//! the border an unfocused window has. When borders are off, `selection_ring`
//! still draws the stock border around the selected card so there is always
//! a mark showing what Enter will pick.

use crate::{
    config::BorderConfig,
    placement::{CardEmphasis, PlacedWindow},
};

use super::Tide;

/// How much of the active border's opacity a hovered card gets.
const HOVER_OPACITY: f32 = 0.4;

impl Tide {
    /// `Some(focused)` when the overview, not the real focus, decides how the
    /// card's border looks.
    pub(super) fn card_border_focus(&self, placement: &PlacedWindow) -> Option<bool> {
        placement
            .emphasis
            .map(|emphasis| emphasis != CardEmphasis::Plain)
    }

    /// Adjusts the border for the card's emphasis: faint on hover, and the
    /// stock ring when the selected card would otherwise have no border.
    pub(super) fn card_border_config(
        &self,
        mut border: BorderConfig,
        placement: &PlacedWindow,
    ) -> BorderConfig {
        match placement.emphasis {
            Some(CardEmphasis::Hovered) => border.opacity *= HOVER_OPACITY,
            Some(CardEmphasis::Selected) => {
                let hidden = !border.enabled
                    || border.width <= 0.0
                    || (border.floating_only && !placement.is_floating())
                    || (placement.is_fullscreen() && !border.fullscreen);
                if hidden && self.config.overview.selection_ring {
                    border = BorderConfig {
                        fullscreen: true,
                        ..BorderConfig::default()
                    }
                    .scaled(placement.decoration_scale);
                }
            }
            Some(CardEmphasis::Plain) | None => {}
        }
        border
    }
}
