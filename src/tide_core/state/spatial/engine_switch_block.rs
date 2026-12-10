//! Why a live engine switch is refused, so every caller can say so.

use super::super::{SessionLock, Tide};

/// What stands in the way of migrating to another spatial engine right now.
/// Everything except [`EngineSwitchBlock::NoLiveOutput`] is momentary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EngineSwitchBlock {
    /// The session is locked.
    Locked,
    /// A Top or Overlay layer holds exclusive keyboard focus (a launcher,
    /// a switcher); the namespace names it.
    ExclusiveLayer(String),
    /// A tile drag or touchpad gesture is in progress.
    Gesture,
    /// A pointer button is held, or a move, resize or popup grab is active.
    PointerGrab,
    /// No output is mapped.
    NoLiveOutput,
}

impl EngineSwitchBlock {
    /// One sentence for a toast, an IPC error or a log line.
    pub(crate) fn reason(&self) -> String {
        match self {
            Self::Locked => "the session is locked".to_string(),
            Self::ExclusiveLayer(namespace) => {
                format!("an exclusive-keyboard layer ({namespace}) is open")
            }
            Self::Gesture => "a drag or gesture is in progress".to_string(),
            Self::PointerGrab => "a pointer button or grab is active".to_string(),
            Self::NoLiveOutput => "no output is live".to_string(),
        }
    }
}

impl Tide {
    /// The first reason an engine switch cannot run now, if any.
    pub(crate) fn engine_switch_blocker(&self) -> Option<EngineSwitchBlock> {
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            return Some(EngineSwitchBlock::Locked);
        }
        if let Some(layer) = self.exclusive_layer() {
            return Some(EngineSwitchBlock::ExclusiveLayer(
                layer.namespace().to_string(),
            ));
        }
        if self.input.classic_tile_drag.is_some() || self.input.compositor_gesture.is_some() {
            return Some(EngineSwitchBlock::Gesture);
        }
        if self
            .seat
            .get_pointer()
            .is_some_and(|pointer| pointer.is_grabbed())
        {
            return Some(EngineSwitchBlock::PointerGrab);
        }
        if self
            .space
            .outputs()
            .all(|output| self.space.output_geometry(output).is_none())
        {
            return Some(EngineSwitchBlock::NoLiveOutput);
        }
        None
    }
}
