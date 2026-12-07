use smithay::input::keyboard::KeyboardHandle;

use crate::Tide;

/// Turns Num Lock on from the first frame when `input { numlock = true }`.
/// Startup only, like niri; a config reload leaves the current state alone.
pub(super) fn apply_startup_numlock(keyboard: &KeyboardHandle<Tide>, enabled: bool) {
    if !enabled {
        return;
    }
    let mut modifier_state = keyboard.modifier_state();
    modifier_state.num_lock = true;
    keyboard.set_modifier_state(modifier_state);
}
