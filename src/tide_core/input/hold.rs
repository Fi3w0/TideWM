//! Compositor runtime glue for long-press (`:hold` / `:hold=<ms>`) keybinds.

use std::{collections::HashMap, time::Duration};

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    reexports::calloop::{
        timer::{TimeoutAction, Timer},
        RegistrationToken,
    },
    wayland::keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitorSeat,
};

use super::{
    hold_state::{HoldId, HoldPress, HoldTracker, PressResult, ReleaseResult},
    key_flags::Timed,
    keybind_match::{
        is_modifier_keysym, matching_keybind_locked, matching_release_bind, select_tap_hold,
    },
};
use crate::{
    config::{Action, Mods, SpatialOwnership},
    state::{KeyboardFocusTarget, SessionLock, Tide},
};

/// Context snapshot checked lazily when a hold timer fires or a deferred tap releases.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HoldContext {
    focus: KeyboardFocusTarget,
    mode: Option<String>,
    rescue: bool,
}

/// Live hold tracker and calloop timer tokens stored inside `InputState`.
#[derive(Default)]
pub(crate) struct HoldRuntime {
    tracker: HoldTracker<Timed, HoldContext>,
    timers: HashMap<HoldId, RegistrationToken>,
}

/// Outcome of resolving a key press against the active tap and hold keybinds.
pub(super) enum KeyPress {
    Fire(Action),
    Consumed,
    NoMatch,
}

pub(super) fn mods_from_state(modifiers: &ModifiersState) -> Mods {
    Mods {
        ctrl: modifiers.ctrl,
        alt: modifiers.alt,
        shift: modifiers.shift,
        logo: modifiers.logo,
    }
}

impl Tide {
    fn hold_context(&self) -> HoldContext {
        HoldContext {
            focus: self.input.keyboard_focus.clone(),
            mode: self.input.active_mode.clone(),
            rescue: self.input.rescue_keybinds_active,
        }
    }

    fn hold_context_valid(&self, recorded: &HoldContext) -> bool {
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            return false;
        }
        if &self.hold_context() != recorded {
            return false;
        }
        !self
            .keyboard_focused_surface()
            .and_then(|surface| self.seat.keyboard_shortcuts_inhibitor_for_surface(surface))
            .is_some_and(|inhibitor| inhibitor.is_active())
    }

    fn arm_hold_timer(&mut self, id: HoldId, delay: Duration) {
        let result = self.loop_handle.insert_source(
            Timer::from_duration(delay),
            move |_, _, state: &mut Tide| {
                state.fire_hold(id);
                TimeoutAction::Drop
            },
        );
        match result {
            Ok(token) => {
                self.input.hold.timers.insert(id, token);
            }
            Err(err) => {
                tracing::warn!(id, %err, "Failed to register long-press keybind timer");
                self.input.hold.tracker.cancel_entry(id);
            }
        }
    }

    fn remove_hold_timer(&mut self, id: HoldId) {
        if let Some(token) = self.input.hold.timers.remove(&id) {
            self.loop_handle.remove(token);
        }
    }

    /// Resolves a key press against tap, hold and `:release` keybinds, arming
    /// a hold timer or a release when needed. `locked` limits the table to
    /// binds that opted in to working while the session is locked.
    pub(super) fn resolve_keybind_press(
        &mut self,
        keysym: Keysym,
        latin_keysym: Option<Keysym>,
        modifiers: &ModifiersState,
        code: u32,
        locked: bool,
    ) -> KeyPress {
        if self.input.hold.tracker.is_tracked(code) || self.repeat_active(code) {
            return KeyPress::Consumed;
        }
        let ocean_selected = self.spatial.engine.ownership() == SpatialOwnership::Ocean;
        let table = self.keybind_table();
        let find = |hold| {
            matching_keybind_locked(
                table,
                keysym,
                latin_keysym,
                modifiers,
                &self.input.helper_keys_down,
                ocean_selected,
                hold,
                locked,
            )
        };
        let (tap, hold) = select_tap_hold(find(false), find(true));
        let release = (!self.release_armed(code))
            .then(|| {
                matching_release_bind(
                    table,
                    keysym,
                    latin_keysym,
                    modifiers,
                    &self.input.helper_keys_down,
                    ocean_selected,
                    locked,
                )
            })
            .flatten();
        let tap_fired = tap.map(|bind| self.fired_from(bind));
        let release_fired = release.map(|bind| self.fired_from(bind));
        let hold_press = hold.map(|hold_bind| {
            let delay_ms = hold_bind
                .effective_hold_ms(self.config.input.hold_delay)
                .unwrap_or(self.config.input.hold_delay);
            HoldPress {
                code,
                hold: Timed {
                    action: hold_bind.action.clone(),
                    cooldown: None,
                },
                // A deferred tap keeps its cooldown; the release checks it.
                tap: tap_fired.as_ref().map(|fired| Timed {
                    action: fired.action.clone(),
                    cooldown: fired.cooldown.clone(),
                }),
                mods: hold_bind.mods,
                helpers: hold_bind.held_keysyms.clone(),
                delay: Duration::from_millis(u64::from(delay_ms)),
                ctx: self.hold_context(),
            }
        });
        // The trigger of a release bind that is a modifier key stays visible
        // to clients; any other trigger is swallowed along with its release.
        let swallow_release = !is_modifier_keysym(keysym);
        let armed_release = release_fired.is_some();
        if let Some(fired) = release_fired {
            self.arm_release(code, fired, swallow_release);
        }
        let Some(press) = hold_press else {
            return match tap_fired {
                Some(fired) => self.fire_press(code, fired),
                None if armed_release && swallow_release => KeyPress::Consumed,
                None => KeyPress::NoMatch,
            };
        };
        match self.input.hold.tracker.press(press) {
            PressResult::Started { id, delay } => {
                self.arm_hold_timer(id, delay);
                KeyPress::Consumed
            }
            PressResult::Repeat => KeyPress::Consumed,
        }
    }

    /// Updates pending holds on a key release. Returns `true` when the release is consumed.
    pub(super) fn hold_release(
        &mut self,
        code: u32,
        modifiers: &ModifiersState,
        released_syms: &[Keysym],
    ) -> bool {
        let held = mods_from_state(modifiers);
        let mut cancelled = self.input.hold.tracker.modifiers_changed(held);
        cancelled.extend(self.input.hold.tracker.helper_released(released_syms));
        for id in cancelled {
            self.remove_hold_timer(id);
        }
        self.repeat_modifiers_changed(modifiers);
        match self.input.hold.tracker.release(code) {
            ReleaseResult::Untracked => false,
            ReleaseResult::Swallow { id } => {
                self.remove_hold_timer(id);
                true
            }
            ReleaseResult::Tap { id, action, ctx } => {
                self.remove_hold_timer(id);
                if self.hold_context_valid(&ctx) && self.cooldown_ready(action.cooldown.as_ref()) {
                    tracing::trace!(id, "Firing deferred tap keybind action on release");
                    self.run_action(action.action);
                }
                true
            }
        }
    }

    /// Fires a pending hold action when its timer elapses and its context is still valid.
    pub(crate) fn fire_hold(&mut self, id: HoldId) {
        self.input.hold.timers.remove(&id);
        let Some((action, ctx)) = self.input.hold.tracker.fire(id) else {
            return;
        };
        if !self.hold_context_valid(&ctx) {
            self.input.hold.tracker.cancel_entry(id);
            return;
        }
        tracing::trace!(id, "Firing long-press keybind action");
        self.run_action(action.action);
    }

    /// Cancels all pending holds while keeping them tracked so their releases are swallowed.
    pub(crate) fn cancel_pending_holds(&mut self) {
        for id in self.input.hold.tracker.cancel_pending() {
            self.remove_hold_timer(id);
        }
    }

    /// Clears held helper keys and all hold tracking plus timers (lost releases or reload).
    pub(crate) fn clear_key_tracking(&mut self) {
        self.input.helper_keys_down.clear();
        self.clear_key_flags();
        for id in self.input.hold.tracker.clear() {
            self.remove_hold_timer(id);
        }
    }

    /// Clears pending input state across a udev VT pause.
    pub(crate) fn input_session_paused(&mut self) {
        self.clear_dpms_wake_keys();
        self.clear_key_tracking();
        self.cancel_pointer_bind();
    }

    /// Clears held input after the nested host window loses focus: it
    /// swallows the key and button releases that happen while it does.
    pub(crate) fn input_host_focus_lost(&mut self) {
        self.release_stuck_keys();
        self.cancel_pointer_bind();
    }
}
