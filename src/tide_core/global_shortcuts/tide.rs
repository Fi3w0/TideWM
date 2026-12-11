//! `Tide`'s side of global shortcuts: portal requests from the DBus thread,
//! key presses from the input path, Wave reloads and IPC.

use smithay::input::keyboard::{Keysym, ModifiersState};

use super::{
    Activation, Claims, GlobalShortcuts, PortalRequest, PortalSignal, ShortcutTarget, Trigger,
};
use crate::config::{Action, Config, Mods};
use crate::state::Tide;

/// Chords the compositor answers before the keybind table ever runs, so an
/// app can never hold them.
fn reserved_chords(config: &Config) -> Vec<(Trigger, String)> {
    let ctrl_alt = Mods {
        ctrl: true,
        alt: true,
        ..Mods::default()
    };
    let mut reserved = vec![(
        Trigger {
            mods: ctrl_alt,
            keysym: Keysym::Escape,
        },
        "the rescue keybind".to_string(),
    )];
    for raw in Keysym::F1.raw()..=Keysym::F12.raw() {
        reserved.push((
            Trigger {
                mods: ctrl_alt,
                keysym: Keysym::from(raw),
            },
            "VT switching".to_string(),
        ));
    }
    if config.minimap.enabled {
        reserved.push((
            Trigger {
                mods: config.minimap.mods,
                keysym: config.minimap.keysym,
            },
            "the minimap peek".to_string(),
        ));
    }
    reserved
}

/// Every Wave keybind (base table and modes) is taken; a bind whose action
/// is `global-shortcut:<app>:<id>` also becomes that shortcut's trigger.
pub(crate) fn claims_from_config(config: &Config) -> Claims {
    let mut claims = Claims {
        taken: reserved_chords(config),
        overrides: Vec::new(),
    };
    let binds = config
        .keybinds
        .iter()
        .chain(config.modes.values().flatten());
    for bind in binds {
        claims.taken.push((
            Trigger {
                mods: bind.mods,
                keysym: bind.keysym,
            },
            format!("Wave bind {}", bind.combo),
        ));
        if let Action::GlobalShortcut(target) = &bind.action {
            if !claims.overrides.iter().any(|(known, _)| known == target) {
                claims.overrides.push((target.clone(), bind.combo.clone()));
            }
        }
    }
    claims
}

impl GlobalShortcuts {
    pub(crate) fn handle_request(&mut self, request: PortalRequest, config: &Config) {
        match request {
            PortalRequest::CreateSession {
                session,
                owner,
                app_id,
                reply,
            } => {
                let result = self.registry.create(&session, &owner, &app_id);
                if result.is_ok() {
                    tracing::debug!(%session, app_id, "Global shortcut session created");
                }
                let _ = reply.send(result);
            }
            PortalRequest::Bind {
                session,
                owner,
                shortcuts,
                reply,
            } => {
                let claims = claims_from_config(config);
                let result = self.registry.bind(&session, &owner, shortcuts, &claims);
                let result = result.map(|(reports, changed)| {
                    self.log_unbound(&session);
                    self.announce(changed);
                    reports
                });
                let _ = reply.send(result);
            }
            PortalRequest::List {
                session,
                owner,
                reply,
            } => {
                let _ = reply.send(self.registry.list(&session, &owner));
            }
            PortalRequest::Close { session, owner } => {
                if self.registry.close(&session, &owner).is_some() {
                    tracing::debug!(%session, "Global shortcut session closed");
                    self.forget_session(&session);
                    self.refresh(config);
                }
            }
            PortalRequest::OwnerGone { owner } => {
                let gone = self.registry.remove_owner(&owner);
                if !gone.is_empty() {
                    for session in &gone {
                        self.forget_session(&session.handle);
                    }
                    tracing::debug!(
                        owner,
                        count = gone.len(),
                        "Dropped global shortcut sessions"
                    );
                    self.refresh(config);
                }
            }
        }
    }

    /// Re-resolves after Wave or the session list changed.
    pub(crate) fn refresh(&mut self, config: &Config) {
        let changed = self.registry.resolve(&claims_from_config(config));
        self.announce(changed);
    }

    fn log_unbound(&self, session: &str) {
        let Some(session) = self.registry.sessions.iter().find(|s| s.handle == session) else {
            return;
        };
        for shortcut in &session.shortcuts {
            if let super::registry::Binding::Unbound(reason) = &shortcut.binding {
                tracing::info!(
                    app_id = session.app_id,
                    id = shortcut.request.id,
                    reason,
                    "Global shortcut left without a trigger"
                );
            }
        }
    }

    /// Fires a shortcut once (`Activated` then `Deactivated`), for IPC and
    /// actions that have no key release to wait for.
    pub(crate) fn tap(&mut self, target: &ShortcutTarget, time_ms: u64) -> usize {
        let activations = self.registry.activations_for(target);
        let count = activations.len();
        for activation in activations {
            self.emit(PortalSignal::Activated(activation.clone(), time_ms));
            self.emit(PortalSignal::Deactivated(activation, time_ms));
        }
        count
    }
}

fn held_mods(modifiers: &ModifiersState) -> Mods {
    Mods {
        ctrl: modifiers.ctrl,
        alt: modifiers.alt,
        shift: modifiers.shift,
        logo: modifiers.logo,
    }
}

/// Milliseconds on the monotonic clock, for presses with no input event.
fn now_ms() -> u64 {
    smithay::backend::input::InputTime::now().micros() / 1000
}

impl Tide {
    /// A key press no Wave bind took. Fires the shortcut whose trigger it is;
    /// `true` means the key was consumed.
    pub(crate) fn press_global_shortcut(
        &mut self,
        keycode: u32,
        keysym: Keysym,
        latin: Option<Keysym>,
        modifiers: &ModifiersState,
        time_ms: u64,
    ) -> bool {
        let shortcuts = &mut self.global_shortcuts;
        let Some(activation) = shortcuts
            .registry
            .matching(held_mods(modifiers), keysym, latin)
        else {
            return false;
        };
        shortcuts.press(keycode, vec![activation], time_ms);
        true
    }

    /// A Wave bind matched. A `global-shortcut:` bind fires on press and
    /// ends on release like an app's own trigger; any other action is left
    /// to `run_action` (`false`).
    pub(crate) fn press_global_shortcut_bind(
        &mut self,
        action: &Action,
        keycode: u32,
        time_ms: u64,
    ) -> bool {
        let Action::GlobalShortcut(target) = action else {
            return false;
        };
        let activations: Vec<Activation> = self.global_shortcuts.registry.activations_for(target);
        self.global_shortcuts.press(keycode, activations, time_ms);
        true
    }

    pub(crate) fn release_global_shortcut(&mut self, keycode: u32, time_ms: u64) -> bool {
        self.global_shortcuts.release(keycode, time_ms)
    }

    pub(crate) fn release_global_shortcuts(&mut self) {
        self.global_shortcuts.release_all(now_ms());
    }

    pub(crate) fn activate_global_shortcut(&mut self, target: &ShortcutTarget) {
        if self.global_shortcuts.tap(target, now_ms()) == 0 {
            tracing::debug!(%target, "No live portal session holds this global shortcut");
        }
    }

    /// For IPC: an error when no live session holds the shortcut.
    pub(crate) fn unknown_global_shortcut(&self, target: &ShortcutTarget) -> Option<String> {
        self.global_shortcuts
            .registry
            .activations_for(target)
            .is_empty()
            .then(|| format!("no live portal session has global shortcut {target}"))
    }

    pub(crate) fn handle_global_shortcuts_request(&mut self, request: PortalRequest) {
        self.global_shortcuts.handle_request(request, &self.config);
    }

    pub(crate) fn refresh_global_shortcuts(&mut self) {
        self.global_shortcuts.refresh(&self.config);
    }

    /// The `global-shortcuts` IPC query.
    pub(crate) fn global_shortcuts_json(&self) -> serde_json::Value {
        super::json::sessions_json(&self.global_shortcuts.registry)
    }
}
