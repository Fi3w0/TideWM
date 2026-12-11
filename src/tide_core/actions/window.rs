//! Window dispatchers with arguments, shared by keybinds and `tidectl`.

use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

use crate::{config::WindowAction, state::Tide};

impl Tide {
    /// Keybind path: a refusal is logged, the desktop stays as it was.
    pub(super) fn run_window_action(&mut self, action: WindowAction) {
        if let Err(reason) = self.try_window_action(action) {
            tracing::debug!(reason, "window action refused");
        }
    }

    /// The focused-window entry both paths use (an urgency action with an id
    /// names its own window). IPC hands the reason back to the caller; a
    /// keybind only logs it.
    pub(crate) fn try_window_action(&mut self, action: WindowAction) -> Result<(), String> {
        let surface = match action {
            WindowAction::Urgent {
                window: Some(id), ..
            } => self
                .window_surface_by_id(id)
                .ok_or_else(|| format!("no live window with id {id}"))?,
            _ => self
                .focused_window_surface()
                .ok_or_else(|| "no focused window".to_string())?,
        };
        self.try_window_action_on(&surface, action)
    }

    /// The one implementation, on any window: the focused one, the id's, or
    /// each window a scope picks.
    pub(crate) fn try_window_action_on(
        &mut self,
        surface: &WlSurface,
        action: WindowAction,
    ) -> Result<(), String> {
        match action {
            WindowAction::MoveTo { x, y } => self.move_floating_to(surface, x, y),
            WindowAction::ResizeTo { width, height } => {
                self.resize_floating_to(surface, width, height)
            }
            WindowAction::Signal(signal) => self.signal_window_client(surface, signal),
            WindowAction::Urgent { change, .. } => self.change_urgency(change, surface),
        }
    }
}
