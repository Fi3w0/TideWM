//! Urgency set by hand: `set-urgent`, `unset-urgent` and `toggle-urgent`.
//! Clients and xdg-activation set it the same way through `mark_urgent`.

use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

use crate::config::UrgentChange;

use super::Tide;

impl Tide {
    /// Drops `surface`'s urgent mark and tells rules and shells. `false`
    /// when it was not urgent. Focus does this for the window it lands on.
    pub(crate) fn clear_urgent(&mut self, surface: &WlSurface) -> bool {
        if !self.urgent.remove(surface) {
            return false;
        }
        if let Some(depth) = self.render.windows.window_depths.get_mut(surface) {
            depth.visual_changed();
        }
        // Mirrors `mark_urgent`'s own refresh on the way in: a rule keyed on
        // `urgent = true` must stop applying the moment urgency clears, not
        // linger until reload.
        self.refresh_window_opacity_and_glass_for(surface);
        self.emit_ipc_event(crate::ipc::IpcEvent::UrgentChanged {
            surface: surface.clone(),
            urgent: false,
        });
        true
    }

    /// Applies `change` to the window with numeric id `window`, or to the
    /// focused window when `None`. Setting or toggling on the focused window
    /// is refused: focus clears urgency, so the mark could not last.
    pub(crate) fn change_urgency(
        &mut self,
        change: UrgentChange,
        window: Option<u64>,
    ) -> Result<(), String> {
        let surface = match window {
            Some(id) => self
                .window_surface_by_id(id)
                .ok_or_else(|| format!("no live window with id {id}"))?,
            None => self
                .focused_window_surface()
                .ok_or_else(|| "no focused window".to_string())?,
        };
        let urgent = self.urgent.contains(&surface);
        let want = match change {
            UrgentChange::Set => true,
            UrgentChange::Unset => false,
            UrgentChange::Toggle => !urgent,
        };
        if want == urgent {
            return Ok(());
        }
        if !want {
            self.clear_urgent(&surface);
            return Ok(());
        }
        if self.intended_window_surface().as_ref() == Some(&surface) {
            return Err(
                "the focused window cannot be urgent; name another window, e.g. set-urgent:<id>"
                    .to_string(),
            );
        }
        self.mark_urgent(&surface);
        if self.urgent.contains(&surface) {
            Ok(())
        } else {
            Err("that window cannot be marked urgent".to_string())
        }
    }
}
