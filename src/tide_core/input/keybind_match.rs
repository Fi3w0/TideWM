//! Keybind lookup by keysym across layouts, held-modifier state and stuck-key release.

use std::collections::HashSet;
#[cfg(feature = "accessibility")]
use std::time::Duration;

#[cfg(feature = "accessibility")]
use smithay::wayland::keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitorSeat;
use smithay::{
    backend::input::KeyState,
    input::keyboard::{FilterResult, Keysym, KeysymHandle, ModifiersState},
    utils::SERIAL_COUNTER,
};

use crate::{config::Keybind, state::Tide};

/// Resolve one key press from an authoritative Waves table. When a user has
/// both `H` and `P+H`, holding P must pick the more specific chord regardless
/// of the HashMap iteration order the config was lowered from. Additional held
/// helpers therefore select the matching bind with the largest helper set.
///
/// The active layout's keysym is tried first, then the layout-agnostic Latin
/// fallback supplied by [`keybind_syms`]. Preferring the active layout keeps
/// an explicit non-Latin bind working when that layout is selected, while the
/// fallback lets ordinary Latin binds (`Super+V`) survive a switch to a
/// Cyrillic layout, where the same physical key reports `Cyrillic_em`.
pub(super) fn matching_keybind_for_sym<'a>(
    table: &'a [Keybind],
    keysym: Keysym,
    modifiers: &ModifiersState,
    helpers: &HashSet<Keysym>,
    ocean_selected: bool,
    hold: bool,
    locked_only: bool,
) -> Option<&'a Keybind> {
    table
        .iter()
        .filter(|bind| {
            bind.hold.is_some() == hold
                && !bind.flags.release
                && (!locked_only || bind.flags.locked)
                && bind.keysym == keysym
                && bind.mods.matches(modifiers)
                && bind.held_keys_match(helpers)
                && (ocean_selected || !crate::config::is_ocean_action(&bind.action))
        })
        .max_by_key(|bind| bind.held_keysyms.len())
}

pub(super) fn matching_keybind<'a>(
    table: &'a [Keybind],
    active: Keysym,
    latin: Option<Keysym>,
    modifiers: &ModifiersState,
    helpers: &HashSet<Keysym>,
    ocean_selected: bool,
    hold: bool,
) -> Option<&'a Keybind> {
    matching_keybind_locked(
        table,
        active,
        latin,
        modifiers,
        helpers,
        ocean_selected,
        hold,
        false,
    )
}

/// `matching_keybind`, optionally limited to binds that opted in to working
/// while the session is locked (`locked_only`).
#[allow(clippy::too_many_arguments)]
pub(super) fn matching_keybind_locked<'a>(
    table: &'a [Keybind],
    active: Keysym,
    latin: Option<Keysym>,
    modifiers: &ModifiersState,
    helpers: &HashSet<Keysym>,
    ocean_selected: bool,
    hold: bool,
    locked_only: bool,
) -> Option<&'a Keybind> {
    let find = |keysym| {
        matching_keybind_for_sym(
            table,
            keysym,
            modifiers,
            helpers,
            ocean_selected,
            hold,
            locked_only,
        )
    };
    find(active).or_else(|| latin.and_then(find))
}

/// The modifier a keysym is, if it is one, as the field of `ModifiersState`.
fn own_modifier(keysym: Keysym) -> Option<fn(&mut ModifiersState)> {
    match keysym {
        Keysym::Control_L | Keysym::Control_R => Some(|m| m.ctrl = false),
        Keysym::Alt_L | Keysym::Alt_R => Some(|m| m.alt = false),
        Keysym::Shift_L | Keysym::Shift_R => Some(|m| m.shift = false),
        Keysym::Super_L | Keysym::Super_R => Some(|m| m.logo = false),
        _ => None,
    }
}

/// Whether the key is a modifier key. A release bind on one never swallows
/// the key, since clients need the modifier state.
pub(super) fn is_modifier_keysym(keysym: Keysym) -> bool {
    own_modifier(keysym).is_some()
}

/// The `:release` bind a press arms, if any. Same chord rules as a press bind,
/// except for a modifier key as the trigger (`Alt_L:release`): its own
/// modifier is not counted, and the other held modifiers only have to include
/// the bind's own (`Alt_L:release` also arms with Shift held, `Super+Alt_L:release`
/// needs Super). A shell's Alt+Tab commit must not depend on what else is held.
pub(super) fn matching_release_bind<'a>(
    table: &'a [Keybind],
    active: Keysym,
    latin: Option<Keysym>,
    modifiers: &ModifiersState,
    helpers: &HashSet<Keysym>,
    ocean_selected: bool,
    locked_only: bool,
) -> Option<&'a Keybind> {
    let find = |keysym: Keysym| {
        let mut others = *modifiers;
        let modifier_trigger = own_modifier(keysym)
            .map(|clear| clear(&mut others))
            .is_some();
        let others_held = crate::config::Mods {
            ctrl: others.ctrl,
            alt: others.alt,
            shift: others.shift,
            logo: others.logo,
        };
        table
            .iter()
            .filter(|bind| {
                bind.flags.release
                    && (!locked_only || bind.flags.locked)
                    && bind.keysym == keysym
                    && if modifier_trigger {
                        bind.mods.is_held_by(others_held)
                    } else {
                        bind.mods.matches(&others)
                    }
                    && bind.held_keys_match(helpers)
                    && (ocean_selected || !crate::config::is_ocean_action(&bind.action))
            })
            .max_by_key(|bind| bind.held_keysyms.len())
    };
    find(active).or_else(|| latin.and_then(find))
}

/// Resolves specificity when both a tap and a hold bind match the same press.
/// If one requires strictly more helper keys than the other, only the more
/// specific bind remains active; equal helper counts keep both active.
pub(crate) fn select_tap_hold<'a>(
    tap: Option<&'a Keybind>,
    hold: Option<&'a Keybind>,
) -> (Option<&'a Keybind>, Option<&'a Keybind>) {
    match (tap, hold) {
        (Some(t), Some(h)) => match t.held_keysyms.len().cmp(&h.held_keysyms.len()) {
            std::cmp::Ordering::Greater => (Some(t), None),
            std::cmp::Ordering::Less => (None, Some(h)),
            std::cmp::Ordering::Equal => (Some(t), Some(h)),
        },
        other => other,
    }
}

/// The keysyms a key press can match a bind against: the active layout's raw
/// keysym plus, when different, the Latin keysym the same physical key
/// produces in another configured layout. Smithay's
/// `raw_latin_sym_or_raw_current_sym` is exactly this fallback: it returns the
/// active keysym when that is already ASCII/non-printable, and otherwise finds
/// the first ASCII keysym for the same keycode in the configured layouts.
pub(super) fn keybind_syms(handle: &KeysymHandle<'_>) -> Option<(Keysym, Option<Keysym>)> {
    let active = *handle.raw_syms().first()?;
    let latin = handle
        .raw_latin_sym_or_raw_current_sym()
        .filter(|latin| *latin != active);
    Some((active, latin))
}

pub(super) fn keybind_sym_matches(active: Keysym, latin: Option<Keysym>, expected: Keysym) -> bool {
    active == expected || latin == Some(expected)
}

/// Every raw keysym this physical key produces across the configured layouts.
/// Helper-key bookkeeping needs the whole set rather than just the active/Latin
/// pair: if a helper is pressed in Cyrillic, then the layout is switched before
/// its release, removing only the release event's current aliases would leave
/// the original Cyrillic keysym stuck down in `helper_keys_down`.
pub(super) fn all_layout_syms(handle: &KeysymHandle<'_>) -> Vec<Keysym> {
    let mut syms = handle.raw_syms();
    let xkb = handle.xkb().lock().unwrap();
    for layout in xkb.layouts() {
        for &sym in xkb.raw_syms_for_key_in_layout(handle.raw_code(), layout) {
            if !syms.contains(&sym) {
                syms.push(sym);
            }
        }
    }
    syms
}

impl Tide {
    /// Physically-pressed Ctrl/Alt/Shift/Super, ignoring XKB's *effective*
    /// latched/locked state (which a nested host can also leave stale
    /// across keyboard-focus changes) -- see the modifier-drag button
    /// handling below for why a compositor drag/move must never trigger
    /// off anything but keys actually held down right now.
    pub(super) fn held_modifiers(&self) -> crate::config::Mods {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return crate::config::Mods::default();
        };
        keyboard.with_pressed_keysyms(|keys| {
            let mut held = crate::config::Mods::default();
            for sym in keys.into_iter().flat_map(|key| key.raw_syms().into_iter()) {
                match sym {
                    Keysym::Control_L | Keysym::Control_R => held.ctrl = true,
                    Keysym::Alt_L | Keysym::Alt_R => held.alt = true,
                    Keysym::Shift_L | Keysym::Shift_R => held.shift = true,
                    Keysym::Super_L | Keysym::Super_R => held.logo = true,
                    _ => {}
                }
            }
            held
        })
    }

    /// Feeds this keystroke to the accessibility keyboard monitor (a
    /// screen reader's grab/watch registrations), if anything is
    /// listening. Must run *before* `keyboard.input()` is called for this
    /// event, not from inside its filter closure -- see the call site's
    /// own comment in `process_input_event` for why. Reads the seat's
    /// XKB state as it stands *before* this keystroke updates it (matches
    /// niri's own `a11y_process_key`), since a grab decision has to be
    /// made before Smithay's own `keyboard.input()` gets a chance to
    /// mutate that state at all.
    #[cfg(feature = "accessibility")]
    pub(super) fn a11y_process_key(
        &mut self,
        time: Duration,
        keycode: smithay::backend::input::Keycode,
        key_state: KeyState,
    ) -> crate::accessibility::KbMonBlock {
        if self.accessibility.is_none() {
            return crate::accessibility::KbMonBlock::Pass;
        }

        let keyboard = self.seat.get_keyboard().unwrap();
        let (mods, keysym, unichar) = keyboard.with_xkb_state(self, |context| {
            let xkb = context.xkb().lock().unwrap();
            // SAFETY: not changing the ref count, only reading the
            // current state through it -- same justification niri's own
            // reference implementation gives for this identical call.
            let state = unsafe { xkb.state() };
            (
                state.serialize_mods(smithay::input::keyboard::xkb::STATE_MODS_EFFECTIVE),
                state.key_get_one_sym(keycode),
                state.key_get_utf32(keycode),
            )
        });

        // A focused client with an active shortcuts inhibitor owns the
        // keyboard, so the monitor stands aside (Mutter and KWin do too).
        let inhibited = self
            .keyboard_focused_surface()
            .and_then(|surface| self.seat.keyboard_shortcuts_inhibitor_for_surface(surface))
            .is_some_and(|inhibitor| inhibitor.is_active());
        let released = key_state == KeyState::Released;
        let accessibility = self.accessibility.as_ref().unwrap();
        if accessibility.skips_inhibited_key(inhibited, released, keysym) {
            return crate::accessibility::KbMonBlock::Pass;
        }

        accessibility.process_key(
            Duration::from_millis(self.config.input.repeat_delay.max(0) as u64),
            time,
            released,
            mods,
            keysym,
            unichar,
            keycode.raw(),
        )
    }

    /// Synthesizes a key-release for every key the seat currently
    /// believes is pressed. Called when the *host* compositor takes
    /// keyboard focus away from a nested session's window: any release
    /// that happens while the host holds the keyboard is never delivered
    /// here (KDE's own `Super+L` lock mid-chord was the reproduced case),
    /// leaving xkb's modifier state -- and therefore the
    /// `wl_keyboard.modifiers` every client is told -- stuck with a
    /// phantom held modifier (kitty then decodes plain typing as CSI-u
    /// modifier sequences). Completes what `ad45af8` started: that fix
    /// stopped compositor-side drag decisions from trusting the stale
    /// state; this resets the state itself, clients included. Mirrors
    /// `wl_keyboard.leave` semantics, where a leave implies all keys
    /// released. Backend-agnostic on purpose -- a udev VT switch that
    /// eats a release mid-chord is the same shape of problem.
    pub(crate) fn release_stuck_keys(&mut self) {
        self.clear_dpms_wake_keys();
        // A held push-to-talk must not stay keyed when its release is lost.
        self.release_global_shortcuts();
        let Some(keyboard) = self.seat.get_keyboard() else {
            self.clear_key_tracking();
            return;
        };
        let pressed: Vec<_> = keyboard.pressed_keys().into_iter().collect();
        if pressed.is_empty() {
            self.clear_key_tracking();
            return;
        }
        tracing::debug!(
            count = pressed.len(),
            "Releasing keys stuck across host focus loss"
        );
        let time = smithay::backend::input::InputTime::now();
        for keycode in pressed {
            keyboard.input::<(), _>(
                self,
                keycode,
                KeyState::Released,
                SERIAL_COUNTER.next_serial(),
                time,
                |_, _, _| FilterResult::Forward,
            );
        }

        // This synthesizes releases through a no-op filter closure, not
        // the real one above -- so the minimap peek's own release-tracking
        // (which lives entirely inside that closure) never runs for these.
        // This is exactly the "stuck open" failure its state-checked
        // design exists to prevent: a lost real release is the whole
        // reason this function exists, so clear it explicitly here too.
        if self.input.minimap_trigger_down {
            self.input.minimap_trigger_down = false;
            self.close_minimap_peek();
        }
        // Helper-key presses and hold binds have filter-closure bookkeeping,
        // and the synthesized releases above bypass that closure as well.
        self.clear_key_tracking();
    }
}
