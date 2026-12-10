//! Runtime for the key-bind flags: `:release` binds, `:repeat`, `:locked` and
//! `:cooldown=<ms>`. Matching lives in `keybind_match.rs`; `hold.rs` calls in
//! here while it resolves a press.

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use smithay::{
    input::keyboard::{FilterResult, KeysymHandle, ModifiersState},
    reexports::calloop::{
        timer::{TimeoutAction, Timer},
        RegistrationToken,
    },
};

use super::{
    cooldown::{CooldownSlot, Cooldowns},
    hold::{mods_from_state, KeyPress},
    keybind_match::keybind_syms,
};
use crate::{
    config::{Action, Keybind, Mods},
    state::{SessionLock, Tide},
};

/// What a firing key bind needs after the table borrow ends.
pub(super) struct Fired {
    pub action: Action,
    pub mods: Mods,
    pub repeat: bool,
    pub locked: bool,
    pub cooldown: Option<CooldownSlot>,
}

/// An action with its cooldown, as the hold tracker keeps it for a deferred tap.
#[derive(Debug, Clone)]
pub(super) struct Timed {
    pub action: Action,
    pub cooldown: Option<CooldownSlot>,
}

/// A `:release` bind armed by its press, waiting for that key to come up.
struct ArmedRelease {
    action: Action,
    locked: bool,
    /// Modifier keys are never swallowed; clients need their release.
    intercept: bool,
    cooldown: Option<CooldownSlot>,
}

/// The one bind that is auto-repeating: a held `:repeat` key.
struct ActiveRepeat {
    code: u32,
    action: Action,
    mods: Mods,
    locked: bool,
    cooldown: Option<CooldownSlot>,
    interval: Duration,
    token: RegistrationToken,
}

/// Cooldown clocks, armed release binds and the repeating key, in `InputState`.
#[derive(Default)]
pub(crate) struct KeyFlagRuntime {
    cooldowns: Cooldowns,
    releases: HashMap<u32, ArmedRelease>,
    /// Keys whose press a modal took: their release is the modal's too, so
    /// no client sees a key come up that it never saw go down.
    swallowed: HashSet<u32>,
    repeat: Option<ActiveRepeat>,
    /// Step accumulator of the wheel binds (see `wheel_bind.rs`).
    pub(super) wheel: super::wheel_bind_state::WheelSteps,
}

impl Keybind {
    /// The cooldown timer for this bind, if it has a cooldown. `mode` is the
    /// table it was found in.
    pub(super) fn cooldown_slot(&self, mode: Option<&str>) -> Option<CooldownSlot> {
        let ms = self.flags.cooldown_ms?;
        Some(CooldownSlot {
            key: format!(
                "key|{}|{}|{}",
                mode.unwrap_or(""),
                self.combo.to_ascii_lowercase(),
                if self.flags.release {
                    "release"
                } else {
                    "press"
                }
            ),
            ms,
        })
    }
}

impl Tide {
    fn now_ms(&self) -> u64 {
        self.start_time.elapsed().as_millis() as u64
    }

    /// Records a firing under the bind's cooldown. `false` means the cooldown
    /// is still running and the bind must not fire.
    pub(crate) fn cooldown_ready(&mut self, slot: Option<&CooldownSlot>) -> bool {
        let now = self.now_ms();
        slot.is_none_or(|slot| self.input.key_flags.cooldowns.ready(slot, now))
    }

    pub(super) fn fired_from(&self, bind: &Keybind) -> Fired {
        Fired {
            action: bind.action.clone(),
            mods: bind.mods,
            repeat: bind.flags.repeat,
            locked: bind.flags.locked,
            cooldown: bind.cooldown_slot(self.input.active_mode.as_deref()),
        }
    }

    /// Runs a press bind's gates: the cooldown, then the optional repeat. A
    /// bind the cooldown refuses only consumes the key.
    pub(super) fn fire_press(&mut self, code: u32, fired: Fired) -> KeyPress {
        if !self.cooldown_ready(fired.cooldown.as_ref()) {
            return KeyPress::Consumed;
        }
        if fired.repeat {
            self.start_repeat(code, &fired);
        }
        KeyPress::Fire(fired.action)
    }

    /// Arms a `:release` bind for the key `code` until that key comes up.
    pub(super) fn arm_release(&mut self, code: u32, fired: Fired, intercept: bool) {
        self.input
            .key_flags
            .releases
            .entry(code)
            .or_insert(ArmedRelease {
                action: fired.action,
                locked: fired.locked,
                intercept,
                cooldown: fired.cooldown,
            });
    }

    pub(super) fn release_armed(&self, code: u32) -> bool {
        self.input.key_flags.releases.contains_key(&code)
    }

    /// The key came up. Fires its armed `:release` bind and stops its repeat.
    /// Returns `true` when the release must not reach clients.
    pub(super) fn key_release_bind(&mut self, code: u32) -> bool {
        let swallowed = self.input.key_flags.swallowed.remove(&code);
        if self
            .input
            .key_flags
            .repeat
            .as_ref()
            .is_some_and(|repeat| repeat.code == code)
        {
            self.stop_repeat();
        }
        let Some(armed) = self.input.key_flags.releases.remove(&code) else {
            return swallowed;
        };
        let allowed = armed.locked || matches!(self.session_lock, SessionLock::Unlocked);
        if allowed && self.cooldown_ready(armed.cooldown.as_ref()) {
            tracing::trace!(code, "Firing release keybind action");
            self.run_action(armed.action);
        }
        armed.intercept || swallowed
    }

    /// A modal took the press of `code`: its release stays from clients.
    pub(super) fn swallow_release(&mut self, code: u32) {
        self.input.key_flags.swallowed.insert(code);
    }

    /// A modifier came up: a repeat whose chord is no longer held ends.
    pub(super) fn repeat_modifiers_changed(&mut self, modifiers: &ModifiersState) {
        let held = mods_from_state(modifiers);
        if self
            .input
            .key_flags
            .repeat
            .as_ref()
            .is_some_and(|repeat| !repeat.mods.is_held_by(held))
        {
            self.stop_repeat();
        }
    }

    pub(super) fn repeat_active(&self, code: u32) -> bool {
        self.input
            .key_flags
            .repeat
            .as_ref()
            .is_some_and(|repeat| repeat.code == code)
    }

    fn start_repeat(&mut self, code: u32, fired: &Fired) {
        self.stop_repeat();
        let (delay, rate) = (
            self.config.input.repeat_delay,
            self.config.input.repeat_rate,
        );
        // A rate of zero or less turns keyboard repeat off, for binds too.
        if rate <= 0 {
            return;
        }
        let interval = Duration::from_millis((1000 / u64::from(rate.unsigned_abs())).max(1));
        let first = Duration::from_millis(u64::from(delay.max(0).unsigned_abs()));
        let result = self.loop_handle.insert_source(
            Timer::from_duration(first),
            move |_, _, state: &mut Tide| state.repeat_tick(code),
        );
        match result {
            Ok(token) => {
                self.input.key_flags.repeat = Some(ActiveRepeat {
                    code,
                    action: fired.action.clone(),
                    mods: fired.mods,
                    locked: fired.locked,
                    cooldown: fired.cooldown.clone(),
                    interval,
                    token,
                });
            }
            Err(err) => tracing::warn!(%err, "Failed to register keybind repeat timer"),
        }
    }

    fn repeat_tick(&mut self, code: u32) -> TimeoutAction {
        let locked_session = !matches!(self.session_lock, SessionLock::Unlocked);
        let Some(active) = self
            .input
            .key_flags
            .repeat
            .as_ref()
            .filter(|repeat| repeat.code == code && (repeat.locked || !locked_session))
        else {
            // Nothing to stop: this timer is the source being dropped.
            self.input.key_flags.repeat = None;
            return TimeoutAction::Drop;
        };
        let (action, cooldown, interval) = (
            active.action.clone(),
            active.cooldown.clone(),
            active.interval,
        );
        if self.cooldown_ready(cooldown.as_ref()) {
            self.run_action(action);
        }
        TimeoutAction::ToDuration(interval)
    }

    pub(super) fn stop_repeat(&mut self) {
        if let Some(repeat) = self.input.key_flags.repeat.take() {
            self.loop_handle.remove(repeat.token);
        }
    }

    /// Lost releases (focus loss, VT switch, reload): forget armed releases and
    /// stop any repeat, firing nothing.
    pub(crate) fn clear_key_flags(&mut self) {
        self.stop_repeat();
        self.input.key_flags.releases.clear();
    }

    /// A key press while the session is locked. Only binds that opted in with
    /// `:locked` match; the lock screen keeps every other key.
    pub(super) fn locked_key_press(
        &mut self,
        handle: &KeysymHandle<'_>,
        modifiers: &ModifiersState,
    ) -> FilterResult<()> {
        let Some((keysym, latin)) = keybind_syms(handle) else {
            return FilterResult::Forward;
        };
        let code = handle.raw_code().raw();
        match self.resolve_keybind_press(keysym, latin, modifiers, code, true) {
            KeyPress::Fire(action) => {
                self.run_action(action);
                FilterResult::Intercept(())
            }
            KeyPress::Consumed => FilterResult::Intercept(()),
            KeyPress::NoMatch => FilterResult::Forward,
        }
    }
}
