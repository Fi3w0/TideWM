//! Compositor runtime glue for pointer-button binds (`bind $mod+BTN_MIDDLE:drag { begin-move }`).
//!
//! The click/drag/release decisions live in `pointer_bind_state.rs`. This
//! module resolves which binds match a press, keeps the press out of clients,
//! runs actions through `run_action` (the path keybinds and `tidectl` use), and
//! cancels a held bind when the context it started in goes away.

use smithay::{
    desktop::Window,
    input::pointer::PointerHandle,
    utils::{Logical, Point, SERIAL_COUNTER},
};

use super::{
    pointer_bind_state::{Armed, PointerBindMachine},
    BTN_LEFT, BTN_RIGHT,
};
use crate::{
    config::{is_ocean_action, Mods, PointerAction, PointerTrigger, SpatialOwnership},
    state::{SessionLock, Tide},
};

/// The held pointer-button bind, stored in `InputState`.
pub(crate) type PointerBindRuntime = PointerBindMachine<PointerAction>;

/// Picks the binds for one button and the exact held modifier set. Binds are
/// sorted by the config, so on a duplicate flag the first one wins.
fn armed_binds<'a>(
    binds: impl IntoIterator<Item = &'a crate::config::PointerBind>,
    button: u32,
    held: Mods,
    ocean_selected: bool,
) -> Armed<PointerAction> {
    let mut armed = Armed::default();
    for bind in binds {
        if bind.button != button || bind.mods != held {
            continue;
        }
        if let PointerAction::Run(action) = &bind.action {
            if !ocean_selected && is_ocean_action(action) {
                continue;
            }
        }
        let slot = match bind.trigger {
            PointerTrigger::Click => &mut armed.click,
            PointerTrigger::Drag => &mut armed.drag,
            PointerTrigger::Release => &mut armed.release,
        };
        slot.get_or_insert_with(|| bind.action.clone());
    }
    armed
}

impl Tide {
    /// `true` while a lock, a compositor modal or the rescue table owns input,
    /// so a pointer bind must neither start nor fire.
    fn pointer_bind_blocked(&self) -> bool {
        !matches!(self.session_lock, SessionLock::Unlocked)
            || self.modal_owner().is_some()
            || self.input.rescue_keybinds_active
    }

    /// A button press that may start a pointer bind. Returns `true` when the
    /// press is consumed: the caller must not forward it to a client.
    pub(super) fn pointer_bind_press(
        &mut self,
        pointer: &PointerHandle<Tide>,
        button: u32,
        serial: smithay::utils::Serial,
        under: &Option<(Window, Point<i32, Logical>)>,
    ) -> bool {
        if self.config.pointer_binds.is_empty()
            || pointer.is_grabbed()
            || self.pointer_bind_blocked()
            || self.pointer_constraint_active(pointer)
        {
            return false;
        }
        let armed = armed_binds(
            &self.config.pointer_binds,
            button,
            self.held_modifiers(),
            self.spatial.engine.ownership() == SpatialOwnership::Ocean,
        );
        let location = pointer.current_location();
        if !self
            .input
            .pointer_bind
            .press(button, (location.x, location.y), armed)
        {
            return false;
        }
        // The bound press acts on the window it landed on, the way a click does.
        if let Some((window, _)) = under {
            let surface = window.toplevel().unwrap().wl_surface().clone();
            if !self.spatial.workspaces.layout.contains(&surface) {
                self.spatial.ocean.raise_floating(&surface);
                self.space.raise_element(window, false);
            }
            self.focus_window_from_pointer(Some(surface), serial);
        }
        true
    }

    /// Pointer motion while a bound button may be held: fires `:drag` once
    /// the pointer passes the threshold.
    pub(super) fn pointer_bind_motion(&mut self) {
        let Some(button) = self.input.pointer_bind.pending_button() else {
            return;
        };
        let pointer = self.seat.get_pointer().unwrap();
        // A grab the bind did not start (a client's, a popup's) owns the
        // pointer now; the bind is over.
        if self.pointer_bind_blocked()
            || (pointer.is_grabbed() && !self.input.pointer_bind.drag_fired())
        {
            self.cancel_pointer_bind();
            return;
        }
        let location = pointer.current_location();
        let threshold = f64::from(self.config.input.bind_drag_threshold);
        let Some(action) = self
            .input
            .pointer_bind
            .motion((location.x, location.y), threshold)
        else {
            return;
        };
        let role = match action {
            PointerAction::BeginMove => BTN_LEFT,
            PointerAction::BeginResize => BTN_RIGHT,
            PointerAction::Run(action) => {
                self.run_action(action);
                return;
            }
        };
        // The bind acts on the window the press landed on; a fast drag may
        // already be over another one, or none, by the time it crosses the
        // threshold.
        let hit = self
            .input
            .pointer_bind
            .origin()
            .map_or(location, |(x, y)| (x, y).into());
        let under = self.window_under(hit);
        self.try_drag_grab_as(&pointer, role, button, SERIAL_COUNTER.next_serial(), &under);
    }

    /// The release of `button`. Fires the click and release actions and
    /// returns `true` when the release is consumed. A release that must end a
    /// grab the bind started is not consumed, so the grab sees it.
    pub(super) fn pointer_bind_release(
        &mut self,
        pointer: &PointerHandle<Tide>,
        button: u32,
    ) -> bool {
        let Some(actions) = self.input.pointer_bind.release(button) else {
            return false;
        };
        if !self.pointer_bind_blocked() {
            for action in actions {
                if let PointerAction::Run(action) = action {
                    self.run_action(action);
                }
            }
        }
        !pointer.is_grabbed()
    }

    /// Drops a held bind without firing it (session lock, VT switch, modal UI,
    /// a foreign grab). The press never reached a client, so its release is
    /// swallowed too, unless a grab the bind started still needs it.
    pub(crate) fn cancel_pointer_bind(&mut self) {
        let Some(button) = self.input.pointer_bind.cancel() else {
            return;
        };
        let grabbed = self
            .seat
            .get_pointer()
            .is_some_and(|pointer| pointer.is_grabbed());
        if !grabbed {
            self.input.suppressed_pointer_buttons.insert(button);
        }
    }
}
