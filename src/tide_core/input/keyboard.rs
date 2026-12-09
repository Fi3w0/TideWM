//! Keyboard events: accessibility monitor, session lock, shortcut inhibit, VT switch, global shortcuts and keybinds.

#[cfg(feature = "accessibility")]
use std::time::Duration;

use smithay::{
    backend::{
        input::{Event, InputBackend, KeyState, KeyboardKeyEvent},
        session::Session,
    },
    input::keyboard::{keysyms, FilterResult, KeyboardSource, Keysym},
    utils::SERIAL_COUNTER,
    wayland::keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitorSeat,
};

use super::{
    keybind_match::{all_layout_syms, keybind_sym_matches, keybind_syms, matching_keybind},
    MappedInputDevice,
};
use crate::{
    config::{Action, Keybind, Mods},
    state::{SessionLock, Tide},
    toast::{Toast, ToastKind},
};

impl Tide {
    pub(super) fn handle_keyboard<I: InputBackend>(&mut self, event: I::KeyboardKeyEvent)
    where
        I::Device: MappedInputDevice,
    {
        let device = event.device();
        let virtual_keyboard = device.virtual_keyboard();
        // A virtual keyboard brings its own keymap; a physical key
        // needs the configured one back first.
        if virtual_keyboard.is_none() {
            self.restore_configured_keymap();
        }
        // Virtual keys are tracked apart from physical ones, so an
        // input method forwarding a key that is also held on the
        // real keyboard does not release it early.
        let source = virtual_keyboard.map_or(KeyboardSource::MAIN, |device| device.source());
        let serial = SERIAL_COUNTER.next_serial();
        let time = Event::time(&event);
        let key_state = event.state();
        tracing::trace!(keycode = ?event.key_code(), ?key_state, "Raw key event");
        if key_state == KeyState::Pressed {
            if let Some(surface) = self.focused_window_surface() {
                self.note_depth_attention(&surface);
            }
        }

        // Accessibility keyboard grabs (a screen reader watching or
        // grabbing keys system-wide, `org.freedesktop.a11y.KeyboardMonitor`)
        // have to be decided *before* `keyboard.input()` runs at
        // all, not from inside its filter closure below: a grabbed
        // modifier's first press must not touch XKB state (e.g. a
        // Caps-Lock-shaped toggle), and `keyboard.input()` itself
        // is what updates that state, before the closure ever
        // runs. See `Tide::a11y_process_key`'s own doc for why
        // this mirrors niri's own `KeyboardMonitor` positioning
        // exactly. `a11y_block` (a plain `bool`, not the 3-way
        // enum) is what the closure below actually branches on, so
        // its body compiles identically regardless of whether the
        // `accessibility` feature is on.
        #[cfg(feature = "accessibility")]
        let a11y_block = {
            let block = self.a11y_process_key(
                Duration::from_micros(time.micros()),
                event.key_code(),
                key_state,
            );
            if block == crate::accessibility::KbMonBlock::ModifierFirstPress {
                return;
            }
            block != crate::accessibility::KbMonBlock::Pass
        };
        #[cfg(not(feature = "accessibility"))]
        let a11y_block = false;

        let time_ms = time.micros() / 1000;
        let keyboard = self.seat.get_keyboard().unwrap();
        keyboard.input_from_source::<(), _>(
            source,
            self,
            event.key_code(),
            key_state,
            serial,
            time,
            |data, modifiers, handle| {
                // VT-switch is the hardware/session-level escape
                // hatch and must stay reachable even if
                // accessibility (buggy or otherwise) is currently
                // grabbing everything -- checked first, before
                // `a11y_block` gets a say, same reasoning the
                // lock/inhibit gates below already use for their
                // own escape-hatch ordering. Wrapped in its own
                // press check (rather than relying on the shared
                // guard further down, which now comes after this)
                // to keep this block's own behavior byte-for-byte
                // unchanged from before.
                if key_state == KeyState::Pressed {
                    // Ctrl+Alt+F<N>: usually resolves to a distinct
                    // XF86Switch_VT_N keysym once libinput/DRM (not a host
                    // compositor) owns the keyboard -- xkbcommon's default
                    // keymap maps that combo to this range at the
                    // *modified* level, not literally "F<N> plus two held
                    // modifiers", which is why this checks
                    // `modified_sym()` rather than the `raw_syms()`
                    // keybind matching below uses. Not every keymap
                    // resolves it that way, though, so this also falls
                    // back to modifiers+base-keysym: raw_syms() for an
                    // F-key is always the plain F<N> symbol regardless of
                    // modifiers (F-keys have no shift level), so that
                    // check doesn't depend on the keymap doing anything
                    // special at all. No-op under winit, where
                    // `data.session` stays `None` -- there's a host
                    // compositor already handling VT switches there.
                    let modified = handle.modified_sym().raw();
                    let raw = handle.raw_syms().first().map(|s| s.raw());
                    tracing::debug!(
                        ?modified,
                        ?raw,
                        ?modifiers,
                        "Key pressed (checked against VT-switch)"
                    );
                    let vt_switch = (keysyms::KEY_XF86Switch_VT_1..=keysyms::KEY_XF86Switch_VT_12)
                        .contains(&modified)
                        .then(|| (modified - keysyms::KEY_XF86Switch_VT_1 + 1) as i32)
                        .or_else(|| {
                            if !(modifiers.ctrl && modifiers.alt) {
                                return None;
                            }
                            let raw = raw?;
                            (keysyms::KEY_F1..=keysyms::KEY_F12)
                                .contains(&raw)
                                .then(|| (raw - keysyms::KEY_F1 + 1) as i32)
                        });
                    if let Some(vt) = vt_switch {
                        match data.session.as_mut() {
                            Some(session) => {
                                tracing::info!(vt, "Switching VT");
                                if let Err(err) = session.change_vt(vt) {
                                    tracing::warn!(vt, %err, "Failed to switch VT");
                                }
                            }
                            None => tracing::debug!(
                                vt,
                                "VT-switch key seen but no session (winit backend)"
                            ),
                        }
                        return FilterResult::Intercept(());
                    }
                }

                if a11y_block {
                    // Mirrors niri's own workaround: forward a
                    // grabbed *modifier's* release to the client
                    // anyway, since Wayland's own
                    // wl_keyboard.enter/modifiers events can leak
                    // it to a freshly-focused client regardless
                    // (e.g. opening an a11y tool's own menu with a
                    // modifier still logically held) -- better to
                    // let that one case through than have the
                    // client's own key presses silently do
                    // nothing until the modifier is re-tapped.
                    let is_modifier = matches!(
                        handle.modified_sym(),
                        Keysym::Shift_L
                            | Keysym::Shift_R
                            | Keysym::Control_L
                            | Keysym::Control_R
                            | Keysym::Super_L
                            | Keysym::Super_R
                            | Keysym::Alt_L
                            | Keysym::Alt_R
                    );
                    if key_state != KeyState::Pressed && is_modifier {
                        return FilterResult::Forward;
                    }
                    return FilterResult::Intercept(());
                }

                if key_state != KeyState::Pressed {
                    if data.release_global_shortcut(handle.raw_code().raw(), time_ms) {
                        return FilterResult::Intercept(());
                    }
                    let released_syms = all_layout_syms(&handle);
                    let mut released_helper = false;
                    for keysym in &released_syms {
                        released_helper |= data.input.helper_keys_down.remove(keysym);
                    }
                    if released_helper {
                        return FilterResult::Intercept(());
                    }

                    // Minimap peek dismissal is state-checked, not
                    // tied to catching one specific release event:
                    // a release can go missing (host focus loss,
                    // VT switch -- the exact reasons
                    // `release_stuck_keys` exists), so this
                    // recomputes "is the chord still fully held"
                    // from `modifiers`, which XKB has already
                    // updated for this event by the time this
                    // closure runs. Covers both ways the chord can
                    // break: the trigger key itself releasing, or a
                    // required modifier releasing while the
                    // trigger key stays down.
                    let trigger_released = data.input.minimap_trigger_down
                        && released_syms.contains(&data.config.minimap.keysym);
                    if data.input.minimap_trigger_down {
                        let held = Mods {
                            ctrl: modifiers.ctrl,
                            alt: modifiers.alt,
                            shift: modifiers.shift,
                            logo: modifiers.logo,
                        };
                        if trigger_released || !data.config.minimap.mods.is_held_by(held) {
                            data.input.minimap_trigger_down = false;
                            data.close_minimap_peek();
                        }
                    }
                    if trigger_released {
                        // Symmetric with the press below: a client
                        // never sees this key release without
                        // having seen the matching press either.
                        return FilterResult::Intercept(());
                    }
                    return FilterResult::Forward;
                }

                // Locked: no WM keybind fires (Super+anything must
                // not reach `run_action` while the screen is
                // supposed to be secured), but VT-switch above
                // still works -- that's a hardware/session-level
                // escape hatch, not something a lock client can or
                // should be able to withhold. The key still
                // forwards, landing on whatever `wl_keyboard`
                // focus `reconcile_keyboard_focus` set (the lock
                // surface, or nothing yet).
                if !matches!(data.session_lock, SessionLock::Unlocked) {
                    return FilterResult::Forward;
                }

                let (keysym, latin_keysym) = match keybind_syms(&handle) {
                    Some(keysyms) => keysyms,
                    None => return FilterResult::Forward,
                };

                // Deliberately outside Waves: this is the one escape
                // hatch for a valid but unusable config (for example,
                // every normal bind was removed). It activates a
                // temporary known-safe table without rewriting the
                // file; the next successful reload/restart restores
                // the user's table. It is checked before shortcut
                // inhibition because a captured client must not be
                // able to prevent recovery from compositor config.
                if modifiers.ctrl
                    && modifiers.alt
                    && !modifiers.shift
                    && !modifiers.logo
                    && keysym == Keysym::Escape
                {
                    data.input.rescue_keybinds_active = true;
                    data.input.active_mode = None;
                    data.input.helper_keys_down.clear();
                    data.toast = Toast::new(
                        "Rescue keybinds active until config reload",
                        ToastKind::Info,
                        crate::ui_theme::UiTheme::from_config(&data.config),
                        data.toast_output_width(),
                    );
                    data.request_redraw();
                    return FilterResult::Intercept(());
                }

                // Escape ends a waiting `pick-window` or
                // `pick-color` and goes no further, so it cannot
                // also close the app in focus.
                if keysym == Keysym::Escape && data.pick_waiting() {
                    data.cancel_pick("cancelled");
                    return FilterResult::Intercept(());
                }

                // wp-keyboard-shortcuts-inhibit: the focused client
                // holds an active inhibitor (a VM or remote-desktop
                // session capturing input for its guest), so every
                // combo below -- including the WM's own Super
                // keybinds -- forwards to it instead of
                // intercepting. VT-switch and the lock gate above
                // both still win, same reasoning as the lock case:
                // a stuck or malicious guest can't take away
                // either escape hatch.
                if data
                    .keyboard_focused_surface()
                    .and_then(|surface| data.seat.keyboard_shortcuts_inhibitor_for_surface(surface))
                    .is_some_and(|inhibitor| inhibitor.is_active())
                {
                    // Only the toggle itself escapes the inhibitor,
                    // so a captured session can always be released
                    // from the keyboard (niri's allow-inhibiting).
                    let toggle = matching_keybind(
                        data.keybind_table(),
                        keysym,
                        latin_keysym,
                        modifiers,
                        &data.input.helper_keys_down,
                        data.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean,
                    )
                    .is_some_and(|bind| {
                        matches!(bind.action, Action::ToggleKeyboardShortcutsInhibit)
                    });
                    if toggle {
                        data.run_action(Action::ToggleKeyboardShortcutsInhibit);
                        return FilterResult::Intercept(());
                    }
                    return FilterResult::Forward;
                }

                tracing::trace!(?keysym, ?modifiers, "Key pressed");

                // The portal picker is compositor-owned modal UI.
                // While visible, no key press leaks into the client
                // underneath it; arrows/Tab move and Enter/Escape
                // accept/cancel.
                #[cfg(feature = "screencast")]
                if data.screencast_picker.is_some() && data.handle_screencast_picker_key(keysym) {
                    return FilterResult::Intercept(());
                }

                // The live overview is modal for plain keys: arrows
                // and Tab move the selection, Enter picks, Escape
                // closes. Chords with Ctrl, Alt or Logo fall through
                // to the keybind table.
                if data.live_overview.is_some() && data.handle_overview_key(keysym, *modifiers) {
                    return FilterResult::Intercept(());
                }

                // Hold-to-peek the whole-world minimap (spatial
                // roadmap S5's other half, alongside the compass).
                // Unlike every entry in `table` below, a chord
                // match here doesn't fire a one-shot action: it
                // opens the peek and starts tracking the trigger
                // keysym's own held state, since staying held is
                // what keeps it open. Independent of `table`
                // entirely (checked regardless of an active
                // mode/rescue-mode) so it stays reachable the
                // same way the screencast picker's own keys do.
                //
                // Only intercepted if a peek actually opened.
                // `open_minimap_peek` itself no-ops under Classic,
                // with `minimap.enabled = false`, or with no
                // resolvable output -- and this chord must fall
                // through to `table` below in all of those cases,
                // or it would silently shadow an ordinary user
                // keybind on the same combo for zero benefit
                // (exactly what a Classic-engine config, the
                // common case, would otherwise get).
                if keybind_sym_matches(keysym, latin_keysym, data.config.minimap.keysym) {
                    let held = Mods {
                        ctrl: modifiers.ctrl,
                        alt: modifiers.alt,
                        shift: modifiers.shift,
                        logo: modifiers.logo,
                    };
                    if data.config.minimap.mods.is_held_by(held) {
                        if let Some(output) = data.primary_output() {
                            data.open_minimap_peek(&output);
                        }
                        if data.minimap_peek.is_some() {
                            data.input.minimap_trigger_down = true;
                            return FilterResult::Intercept(());
                        }
                    }
                }

                // A mode fully replaces the base table rather
                // than layering on top of it (matches sway/
                // Hyprland: while "in a mode," only that mode's
                // own binds fire as compositor actions -- an
                // empty slice for an active_mode name that
                // somehow isn't in `modes` shouldn't happen
                // (reload_config clears it if the name vanishes),
                // but degrades safely to "nothing matches,
                // everything forwards" rather than panicking.
                let table: &[Keybind] = data.keybind_table();
                let action = matching_keybind(
                    table,
                    keysym,
                    latin_keysym,
                    modifiers,
                    &data.input.helper_keys_down,
                    data.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean,
                )
                .map(|bind| bind.action.clone());

                match action {
                    Some(action) => {
                        tracing::trace!("Matched keybind action");
                        let code = handle.raw_code().raw();
                        if !data.press_global_shortcut_bind(&action, code, time_ms) {
                            data.run_action(action);
                        }
                        FilterResult::Intercept(())
                    }
                    // A portal app's own trigger, when no Wave bind took the key.
                    None if data.press_global_shortcut(
                        handle.raw_code().raw(),
                        keysym,
                        latin_keysym,
                        modifiers,
                        time_ms,
                    ) =>
                    {
                        FilterResult::Intercept(())
                    }
                    None => {
                        // Helper keys are ordinary keys too, so a
                        // press in Cyrillic must be recognized as
                        // the same configured Latin helper (and
                        // stored under every layout alias so the
                        // release below can clear all of them).
                        let helper_syms = all_layout_syms(&handle);
                        if data
                            .keybind_table()
                            .iter()
                            .any(|bind| helper_syms.iter().any(|sym| bind.uses_helper_key(*sym)))
                        {
                            data.input.helper_keys_down.extend(helper_syms);
                            FilterResult::Intercept(())
                        } else {
                            FilterResult::Forward
                        }
                    }
                }
            },
        );
        // A `grp:` xkb option (Alt+Super+Space here) changes the
        // group inside `keyboard.input` with no action involved;
        // announce it once the keyboard lock is released.
        self.notify_keyboard_layout_changed();
    }
}
