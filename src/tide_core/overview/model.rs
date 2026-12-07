//! Plain data the overview passes around. Nothing here holds compositor
//! state: the engines own windows, and rows and cards are rebuilt from them
//! every frame.

use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle},
};

use crate::placement::PlacedWindow;

/// Where an overview that exists is in its life. `Open` means fully zoomed
/// out and still. A closed overview has no session at all, and the IPC
/// report names that state `closed` itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Opening,
    Open,
    Closing,
}

impl Phase {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Phase::Opening => "opening",
            Phase::Open => "open",
            Phase::Closing => "closing",
        }
    }
}

/// One card of the scene: a window drawn inside a workspace row.
#[derive(Clone)]
pub(crate) struct Card {
    pub(crate) surface: WlSurface,
    pub(crate) workspace: u32,
    /// Index of the card's row among the output's rows, top to bottom.
    pub(crate) row: usize,
    /// The part of the card that shows, after the row's clip.
    pub(crate) visible: Rectangle<i32, Logical>,
}

/// One workspace row on one output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RowGeometry {
    pub(crate) workspace: u32,
    /// The screen-sized rectangle the row occupies, scaled.
    pub(crate) rect: Rectangle<i32, Logical>,
    pub(crate) active: bool,
}

/// What one output draws while the overview is up. `placements` and `cards`
/// run in step, front to back.
pub(crate) struct OverviewScene {
    pub(crate) placements: Vec<PlacedWindow>,
    pub(crate) cards: Vec<Card>,
    pub(crate) rows: Vec<RowGeometry>,
}

/// A window the user has aimed at, on one output.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct CardRef {
    pub(crate) output: String,
    pub(crate) surface: WlSurface,
}
