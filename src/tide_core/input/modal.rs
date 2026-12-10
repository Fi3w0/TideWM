//! Compositor-owned modal UI as one input intercept.
//!
//! The region drag, the screencast picker, the live overview, the Ocean
//! overview and the minimap peek are drawn and driven by the compositor, so while one is open
//! no client may see the pointer, wheel, touch or (for the drag, the picker
//! and the overview) plain keys. Each input handler asks this module once
//! instead of checking every modal itself. When several are open the
//! precedence is fixed: region drag (the picker's Region card hides the
//! picker under it), picker, overview, Ocean overview, minimap peek. A session lock and a
//! client's shortcuts inhibitor are decided by the handlers before they ask.

use smithay::{
    backend::input::{ButtonState, InputBackend, InputTime, TouchEvent},
    input::{
        keyboard::{Keysym, ModifiersState},
        pointer::MotionEvent,
    },
    utils::{Logical, Point, SERIAL_COUNTER},
};

use super::MappedInputDevice;
use crate::state::Tide;

/// Where a touchpad gesture event sits in its gesture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum GesturePhase {
    Begin,
    Update,
    End,
}

/// The modal that owns pointer, touch and wheel input right now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ModalOwner {
    RegionPick,
    #[cfg(feature = "screencast")]
    ScreencastPicker,
    Overview,
    OceanOverview,
    MinimapPeek,
}

impl ModalOwner {
    /// Picks the owner when several modals are open: region drag, picker,
    /// overview, Ocean overview, then minimap peek.
    #[cfg_attr(not(feature = "screencast"), allow(unused_variables))]
    pub(super) fn resolve(
        region: bool,
        picker: bool,
        overview: bool,
        ocean_overview: bool,
        minimap: bool,
    ) -> Option<Self> {
        if region {
            return Some(Self::RegionPick);
        }
        #[cfg(feature = "screencast")]
        if picker {
            return Some(Self::ScreencastPicker);
        }
        if overview {
            Some(Self::Overview)
        } else if ocean_overview {
            Some(Self::OceanOverview)
        } else if minimap {
            Some(Self::MinimapPeek)
        } else {
            None
        }
    }
}

impl Tide {
    pub(super) fn modal_owner(&self) -> Option<ModalOwner> {
        #[cfg(feature = "screencast")]
        let picker = self.screencast_picker.is_some();
        #[cfg(not(feature = "screencast"))]
        let picker = false;
        ModalOwner::resolve(
            self.region_pick.is_some(),
            picker,
            self.live_overview.is_some(),
            self.ocean_overview.is_some(),
            self.minimap_peek.is_some(),
        )
    }

    /// `true` while any modal is open: new touch and pen contacts go nowhere.
    pub(super) fn modal_swallows_contact(&self) -> bool {
        self.modal_owner().is_some()
    }

    /// Pointer motion while a modal is open: the real cursor moves and the
    /// modal's hover updates, nothing reaches a client. `location` is only
    /// evaluated when a modal is open. Returns `true` when the motion was
    /// consumed.
    pub(super) fn modal_pointer_motion(
        &mut self,
        location: impl FnOnce(&Tide) -> Point<f64, Logical>,
        time: InputTime,
    ) -> bool {
        // A drag whose client hung up must not dim the screen any longer.
        if self.region_pick.is_some() {
            self.region_pick_alive();
        }
        let Some(owner) = self.modal_owner() else {
            return false;
        };
        let location = location(self);
        match owner {
            ModalOwner::RegionPick => self.region_pick_pointer_to(location, time),
            #[cfg(feature = "screencast")]
            ModalOwner::ScreencastPicker => self.screencast_picker_pointer_to(location, time),
            ModalOwner::Overview => self.overview_pointer_motion(location, time),
            ModalOwner::OceanOverview => self.ocean_overview_pointer_motion(location, time),
            ModalOwner::MinimapPeek => {
                // Skips relative-motion delivery, surface-under hit testing
                // and pointer-constraint handling entirely. Still moves the
                // real cursor sprite (`pointer.motion` with no focus target)
                // so there is visual feedback while aiming a click.
                let pointer = self.seat.get_pointer().unwrap();
                self.update_minimap_pointer(location);
                pointer.motion(
                    self,
                    None,
                    &MotionEvent {
                        location,
                        serial: SERIAL_COUNTER.next_serial(),
                        time,
                    },
                );
                pointer.frame(self);
                if self.udev_gpu.is_some() {
                    self.request_redraw();
                }
            }
        }
        true
    }

    /// A button event while a modal is open or a `pick-window`/`pick-color`
    /// is waiting. Returns `true` when it was consumed (the caller returns).
    /// Picker: a press selects, its buttons act on release. Overview: the
    /// press picks, the paired release is swallowed. Minimap peek: the press
    /// travels the camera, the release is swallowed; it never goes through
    /// `pointer.button()`, which runs grab dispatch, and its position comes
    /// from the peek's own tracked `last_location`. A waiting pick: the left
    /// button answers with the window or pixel under the pointer, any other
    /// button cancels; the position was tracked by motion, not read from a grab.
    pub(super) fn modal_button(&mut self, button: u32, button_state: ButtonState) -> bool {
        if self.region_pick.is_some() && !self.region_pick_alive() {
            // Its client hung up; the button goes on to whatever is next.
            return self.modal_button(button, button_state);
        }
        match self.modal_owner() {
            Some(ModalOwner::RegionPick) => {
                let location = self.seat.get_pointer().unwrap().current_location();
                let pressed = button_state == ButtonState::Pressed;
                self.region_pick_button(button, pressed, location);
                true
            }
            #[cfg(feature = "screencast")]
            Some(ModalOwner::ScreencastPicker) => {
                let loc = self.seat.get_pointer().unwrap().current_location();
                let pressed = button_state == ButtonState::Pressed;
                self.handle_screencast_picker_button((loc.x, loc.y), pressed);
                true
            }
            Some(ModalOwner::Overview) => {
                if button_state == ButtonState::Pressed {
                    self.input.suppressed_pointer_buttons.insert(button);
                    let location = self.seat.get_pointer().unwrap().current_location();
                    self.overview_button(button, location);
                }
                true
            }
            Some(ModalOwner::OceanOverview) => {
                if button_state == ButtonState::Pressed {
                    self.input.suppressed_pointer_buttons.insert(button);
                    let location = self.seat.get_pointer().unwrap().current_location();
                    self.ocean_overview_button(button, location);
                }
                true
            }
            Some(ModalOwner::MinimapPeek) => {
                if button_state == ButtonState::Pressed {
                    self.input.suppressed_pointer_buttons.insert(button);
                    self.minimap_click_travel();
                }
                true
            }
            None => {
                if button_state == ButtonState::Pressed && self.pick_waiting() {
                    self.input.suppressed_pointer_buttons.insert(button);
                    let location = self.seat.get_pointer().unwrap().current_location();
                    self.answer_pick(button, location);
                    return true;
                }
                false
            }
        }
    }

    /// A wheel event while the picker or the overview is open. The picker
    /// scrolls its grid before anything else; the overview first resolves
    /// the pointer focus a scroll may have moved, then steps its rows. The
    /// minimap peek does not take the wheel. Returns `true` when consumed.
    pub(super) fn modal_wheel<I: InputBackend>(&mut self, event: &I::PointerAxisEvent) -> bool {
        match self.modal_owner() {
            Some(ModalOwner::RegionPick | ModalOwner::OceanOverview) => true,
            #[cfg(feature = "screencast")]
            Some(ModalOwner::ScreencastPicker) => {
                self.handle_screencast_picker_wheel(event);
                true
            }
            Some(ModalOwner::Overview) => {
                self.refresh_scroll_pointer_focus();
                self.overview_wheel(super::axis::vertical_scroll_amount::<I>(event));
                true
            }
            Some(ModalOwner::MinimapPeek) | None => false,
        }
    }

    /// A touch-down while a modal is open: the picker and the minimap peek
    /// swallow it, the overview takes it as a click and the region drag
    /// starts on it. Returns `true` when consumed.
    pub(super) fn modal_touch_down<I: InputBackend>(&mut self, event: &I::TouchDownEvent) -> bool
    where
        I::Device: MappedInputDevice,
    {
        match self.modal_owner() {
            Some(ModalOwner::RegionPick) => {
                if let Some(location) = self.touch_location(event) {
                    self.region_pick_touch_down(event.slot(), location);
                }
                true
            }
            #[cfg(feature = "screencast")]
            Some(ModalOwner::ScreencastPicker) => true,
            Some(ModalOwner::Overview) => {
                if let Some(location) = self.touch_location(event) {
                    self.overview_click(location);
                }
                true
            }
            Some(ModalOwner::OceanOverview) => {
                if let Some(location) = self.touch_location(event) {
                    self.ocean_overview_touch(location);
                }
                true
            }
            Some(ModalOwner::MinimapPeek) => true,
            None => false,
        }
    }

    /// A finger moved while a modal is open: the region drag follows it,
    /// every other modal swallows it. Returns `true` when consumed.
    pub(super) fn modal_touch_motion<I: InputBackend>(
        &mut self,
        event: &I::TouchMotionEvent,
    ) -> bool
    where
        I::Device: MappedInputDevice,
    {
        match self.modal_owner() {
            Some(ModalOwner::RegionPick) => {
                if let Some(location) = self.touch_location(event) {
                    self.region_pick_touch_motion(event.slot(), location);
                }
                true
            }
            Some(_) => true,
            None => false,
        }
    }

    /// A finger lifted while a modal is open: it ends the region drag's
    /// rectangle, every other modal swallows it. Returns `true` when consumed.
    pub(super) fn modal_touch_up(&mut self, slot: smithay::backend::input::TouchSlot) -> bool {
        match self.modal_owner() {
            Some(ModalOwner::RegionPick) => {
                self.region_pick_touch_up(slot);
                true
            }
            Some(_) => true,
            None => false,
        }
    }

    /// Whether the region drag keeps this touchpad gesture event from every
    /// other handler: a swipe, pinch or hold that begins during the drag is
    /// dropped whole, so no client or gesture bind sees a gesture whose
    /// start it never saw. A gesture that began before the drag still ends
    /// normally.
    pub(super) fn region_pick_swallows_gesture(&mut self, phase: GesturePhase) -> bool {
        match phase {
            GesturePhase::Begin if self.region_pick.is_some() => {
                self.input.gesture_swallowed = true;
                true
            }
            GesturePhase::Begin => false,
            GesturePhase::Update => self.input.gesture_swallowed || self.region_pick.is_some(),
            GesturePhase::End => std::mem::take(&mut self.input.gesture_swallowed),
        }
    }

    /// A key press the picker or an overview may take. The picker gets every
    /// key (arrows and Tab move, Enter and Escape accept or cancel); the
    /// overview takes plain keys and lets chords with Ctrl, Alt or Logo fall
    /// through to the keybind table. The picker is asked first, and when it
    /// does not take the key the overview is still asked. Returns `true`
    /// when the key was consumed.
    pub(super) fn modal_key(
        &mut self,
        code: u32,
        keysym: Keysym,
        latin: Option<Keysym>,
        modifiers: &ModifiersState,
    ) -> bool {
        #[cfg(feature = "screencast")]
        if self.screencast_picker.is_some() && self.handle_screencast_picker_key(keysym) {
            return true;
        }
        if self.ocean_overview.is_some() {
            let taken = self.ocean_overview_key(keysym, latin, modifiers);
            // A modifier's release always goes on: clients track those.
            if taken && !super::keybind_match::is_modifier_keysym(keysym) {
                self.swallow_release(code);
            }
            return taken;
        }
        self.live_overview.is_some() && self.handle_overview_key(keysym, *modifiers)
    }

    /// A key while the Ocean overview is up. It types into the query, and a
    /// chord is taken too, so no bind moves the camera under it, except the
    /// one that toggles the overview itself.
    fn ocean_overview_key(
        &mut self,
        keysym: Keysym,
        latin: Option<Keysym>,
        modifiers: &ModifiersState,
    ) -> bool {
        if !(modifiers.ctrl || modifiers.alt || modifiers.logo) {
            return self.handle_ocean_overview_key(keysym);
        }
        let toggle = super::keybind_match::matching_keybind(
            self.keybind_table(),
            keysym,
            latin,
            modifiers,
            &self.input.helper_keys_down,
            true,
            false,
        )
        .is_some_and(|bind| matches!(bind.action, crate::config::Action::OceanOverview));
        !toggle
    }
}

#[cfg(test)]
#[path = "modal_tests.rs"]
mod tests;
