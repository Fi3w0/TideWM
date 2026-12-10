//! Window dispatchers with arguments, shared by keybinds and `tidectl`.

use crate::{config::WindowAction, state::Tide};

impl Tide {
    /// Keybind path: a refusal is logged, the desktop stays as it was.
    pub(super) fn run_window_action(&mut self, action: WindowAction) {
        if let Err(reason) = self.try_window_action(action) {
            tracing::debug!(reason, "window action refused");
        }
    }

    /// The one implementation both paths use. IPC hands the reason back to
    /// the caller; a keybind only logs it.
    pub(crate) fn try_window_action(&mut self, action: WindowAction) -> Result<(), String> {
        match action {
            WindowAction::MoveTo { x, y } => self.move_floating_to(x, y),
            WindowAction::ResizeTo { width, height } => self.resize_floating_to(width, height),
            WindowAction::Signal(signal) => self.signal_focused_client(signal),
            WindowAction::Urgent { change, window } => self.change_urgency(change, window),
        }
    }
}
