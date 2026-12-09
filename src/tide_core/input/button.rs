//! Pointer button events: session lock, modal UI, popup grabs, focus and raise, and forwarding to clients.

use std::collections::HashSet;

use smithay::{
    backend::input::{ButtonState, Event, InputBackend, PointerButtonEvent},
    input::pointer::ButtonEvent,
    utils::SERIAL_COUNTER,
    wayland::shell::wlr_layer::KeyboardInteractivity,
};

use super::{MappedInputDevice, BTN_LEFT, BTN_RIGHT};
use crate::state::{SessionLock, Tide};

/// Applies the paired-release suppression used when compositor-owned UI
/// consumes a pointer press and then disappears before that button is
/// released. A new press clears a stale entry so a release lost during a
/// device/session transition cannot poison a later click.
pub(super) fn suppress_consumed_pointer_release(
    suppressed: &mut HashSet<u32>,
    button: u32,
    state: ButtonState,
) -> bool {
    match state {
        ButtonState::Pressed => {
            suppressed.remove(&button);
            false
        }
        ButtonState::Released => suppressed.remove(&button),
    }
}

impl Tide {
    pub(super) fn handle_pointer_button<I: InputBackend>(&mut self, event: I::PointerButtonEvent)
    where
        I::Device: MappedInputDevice,
    {
        self.refresh_scroll_pointer_focus_unless_modal();
        let pointer = self.seat.get_pointer().unwrap();

        let serial = SERIAL_COUNTER.next_serial();

        let button = event.button_code();

        let button_state = event.state();

        if suppress_consumed_pointer_release(
            &mut self.input.suppressed_pointer_buttons,
            button,
            button_state,
        ) {
            return;
        }

        // Locked: forward the click to whatever `surface_under`
        // already resolved (the lock surface, via the motion path
        // that ran before this button event) and skip every WM
        // action below -- no raise, no focus-window, no grab-start.
        // Same shape as the Exclusive-layer early-return further
        // down, just unconditional.
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            let button_event = ButtonEvent {
                button,
                state: button_state,
                serial,
                time: event.time(),
            };
            self.dispatch_ending_pointer_grab(&pointer, |state| {
                pointer.button(state, &button_event);
            });
            pointer.frame(self);
            return;
        }

        // The screencast source picker is modal: a press selects a
        // source, its buttons act on release, a press outside the
        // panel cancels, and nothing reaches a client while it is open.
        #[cfg(feature = "screencast")]
        if self.screencast_picker.is_some() {
            let loc = self.seat.get_pointer().unwrap().current_location();
            let pressed = button_state == ButtonState::Pressed;
            self.handle_screencast_picker_button((loc.x, loc.y), pressed);
            return;
        }

        // The live overview takes the press: a card picks its
        // window, an empty row its workspace, outside the rows
        // closes. The release is swallowed with it.
        if self.live_overview.is_some() {
            if button_state == ButtonState::Pressed {
                self.input.suppressed_pointer_buttons.insert(button);
                let location = self.seat.get_pointer().unwrap().current_location();
                self.overview_button(button, location);
            }
            return;
        }

        // The minimap peek is compositor-owned modal chrome with no
        // client "under" it in any meaningful sense -- consume the
        // button fully rather than routing it through
        // `pointer.button()`, which is the call that runs grab
        // dispatch. This also means `minimap_click_travel`'s own
        // use of the peek's tracked `last_location` (never
        // `current_location()` from inside a grab callback) is the
        // only pointer-position read this path needs.
        if self.minimap_peek.is_some() {
            if button_state == ButtonState::Pressed {
                self.input.suppressed_pointer_buttons.insert(button);
                self.minimap_click_travel();
            }
            return;
        }

        // A waiting `pick-window` or `pick-color` owns the next
        // press: the left button answers with the window or the
        // pixel under the pointer, any other button cancels. The
        // click is consumed here, never forwarded or turned into a
        // grab, and the position was tracked by motion, not read
        // from a grab.
        if button_state == ButtonState::Pressed && self.pick_waiting() {
            self.input.suppressed_pointer_buttons.insert(button);
            self.answer_pick(button, pointer.current_location());
            return;
        }

        // A popup pointer grab still owns dispatch, but a press is
        // also an ordinary WM activation gesture. Resolve only the
        // plain focus/raise part here; move/resize/split grabs remain
        // forbidden while any pointer grab is live. Clicking a
        // different root makes the centralized focus authority
        // dismiss the popup before Smithay forwards the press.
        if button_state == ButtonState::Pressed
            && pointer.is_grabbed()
            && self.input.popup_grab.is_some()
        {
            let pos = pointer.current_location();
            if let Some(layer) = self.layer_under_pointer(pos) {
                if layer.cached_state().keyboard_interactivity != KeyboardInteractivity::None {
                    self.focus_layer(layer.wl_surface().clone(), serial);
                }
            } else if self.exclusive_layer().is_none() {
                if let Some((window, _)) = self.window_under(pos) {
                    let surface = window.toplevel().unwrap().wl_surface().clone();
                    if !self.spatial.workspaces.layout.contains(&surface) {
                        self.space.raise_element(&window, false);
                    }
                    self.focus_window_from_pointer(Some(surface), serial);
                } else {
                    self.focus_window_from_pointer(None, serial);
                }
            }
        }

        if ButtonState::Pressed == button_state && !pointer.is_grabbed() {
            // Layer surfaces (bars, launchers, lock screens) sit
            // outside window management entirely: no raise, no
            // tiling, no grabs, just their own declared keyboard
            // interactivity. Checked first so a launcher/bar
            // visually overlapping the tiled area (most don't
            // reserve an exclusive zone) doesn't fall through into
            // window-click or split-drag handling underneath it.
            if let Some(layer) = self.layer_under_pointer(pointer.current_location()) {
                if layer.cached_state().keyboard_interactivity != KeyboardInteractivity::None {
                    self.focus_layer(layer.wl_surface().clone(), serial);
                }
                let button_event = ButtonEvent {
                    button,
                    state: button_state,
                    serial,
                    time: event.time(),
                };
                self.dispatch_ending_pointer_grab(&pointer, |state| {
                    pointer.button(state, &button_event);
                });
                pointer.frame(self);
                return;
            }

            // An Exclusive layer owns keyboard interaction for its
            // mapped lifetime. A click outside its geometry must not
            // raise, activate, resize, or start a grab on an ordinary
            // window behind it (important for lock-screen surfaces).
            if self.exclusive_layer().is_some() {
                let button_event = ButtonEvent {
                    button,
                    state: button_state,
                    serial,
                    time: event.time(),
                };
                self.dispatch_ending_pointer_grab(&pointer, |state| {
                    pointer.button(state, &button_event);
                });
                pointer.frame(self);
                return;
            }

            let under = self.window_under(pointer.current_location());

            // Depth `wake = click`: the first press on a sleeping
            // window wakes and focuses it and never reaches the app,
            // the same consumed-press pattern as `pick-window`.
            if let Some(surface) = under
                .as_ref()
                .and_then(|(window, _)| window.toplevel())
                .map(|toplevel| toplevel.wl_surface().clone())
            {
                if self.depth_wake_on_click(&surface) {
                    self.input.suppressed_pointer_buttons.insert(button);
                    self.focus_window_from_pointer(Some(surface), serial);
                    self.refresh_pointer_focus();
                    return;
                }
            }

            // Modifier-drag moves/resizes floaters and drag-swaps tiles.
            // Use physically held modifiers rather than XKB effective
            // state, which can include latched, locked, or stale host
            // state. TileMoveGrab retains pointer motion internally and
            // must not re-lock the pointer from its button callback.
            let modifier_drag = self
                .config
                .pointer_modifier
                .is_held_by(self.held_modifiers())
                && (button == BTN_LEFT || button == BTN_RIGHT);
            if modifier_drag && self.try_modifier_drag_grab(&pointer, button, serial, &under) {
                return;
            }

            if self.try_canvas_pan_grab(&pointer, button, serial, &under) {
                return;
            }

            // A plain (no-modifier) left click landing on a
            // floating window's own edge resizes it directly, the
            // same convention niri and Hyprland both use -- the
            // floating counterpart to the tiled hit_test_split drag
            // just below. Skipped entirely once `modifier_drag` above
            // already claimed the click.
            if !modifier_drag
                && button == BTN_LEFT
                && self.try_floating_edge_resize_grab(&pointer, button, serial, &under)
            {
                return;
            }

            // A plain click that hit nothing might still have
            // landed in the gap between two tiled windows -- drag
            // that to adjust the split ratio, the tiled equivalent
            // of the Super+drag floating resize above. No modifier
            // needed, matching how i3/sway let you drag borders
            // directly; a click that's genuinely on empty desktop
            // won't be within hit_test_split's threshold of any
            // split boundary.
            if under.is_none()
                && button == BTN_LEFT
                && self.try_split_resize_grab(&pointer, button, serial)
            {
                return;
            }

            if let Some((window, _loc)) = under {
                let wl_surface = window.toplevel().unwrap().wl_surface().clone();

                if !self.spatial.workspaces.layout.contains(&wl_surface) {
                    self.spatial.ocean.raise_floating(&wl_surface);
                    self.space.raise_element(&window, false);
                }
                self.focus_window_from_pointer(Some(wl_surface), serial);
            } else {
                self.focus_window_from_pointer(None, serial);
            }
        };

        let button_event = ButtonEvent {
            button,
            state: button_state,
            serial,
            time: event.time(),
        };
        self.dispatch_ending_pointer_grab(&pointer, |state| {
            pointer.button(state, &button_event);
        });
        pointer.frame(self);
    }
}
