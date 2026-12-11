//! Portal sessions and the trigger each of their shortcuts ended up with.
//!
//! Triggers resolve in two passes so a working shortcut is never taken away
//! by a later app: first every shortcut keeps a trigger it already holds
//! (unless a Wave bind now claims that chord), then shortcuts still waiting
//! try their preferred trigger, oldest session first. Binding, closing a
//! session and reloading Wave all run the same resolution.

use super::trigger::Trigger;
use super::{
    Activation, ShortcutReport, ShortcutRequest, ShortcutTarget, MAX_SESSIONS, MAX_SESSIONS_PER_APP,
};
use crate::config::Mods;
use smithay::input::keyboard::Keysym;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Binding {
    /// The app's preferred trigger, matched by `GlobalShortcuts::press`.
    Preferred(Trigger),
    /// A Wave bind names this shortcut (`global-shortcut:<app>:<id>`); the
    /// keybind table matches it. Holds the combo as written.
    Wave(String),
    /// No trigger, and why, for the IPC listing.
    Unbound(String),
}

#[derive(Debug, Clone)]
pub(crate) struct Shortcut {
    pub(crate) request: ShortcutRequest,
    pub(crate) binding: Binding,
}

impl Shortcut {
    fn report(&self) -> ShortcutReport {
        ShortcutReport {
            id: self.request.id.clone(),
            description: self.request.description.clone(),
            trigger_description: match &self.binding {
                Binding::Preferred(trigger) => trigger.to_string(),
                Binding::Wave(combo) => combo.clone(),
                Binding::Unbound(_) => String::new(),
            },
        }
    }
}

#[derive(Debug)]
pub(crate) struct Session {
    pub(crate) handle: String,
    /// DBus unique name of the caller, normally the portal frontend.
    pub(crate) owner: String,
    pub(crate) app_id: String,
    pub(crate) shortcuts: Vec<Shortcut>,
}

impl Session {
    pub(crate) fn reports(&self) -> Vec<ShortcutReport> {
        self.shortcuts.iter().map(Shortcut::report).collect()
    }
}

/// What the compositor already uses, read from Wave on every resolution.
#[derive(Debug, Default)]
pub(crate) struct Claims {
    /// Chords an app may not take, with a label for the unbound reason.
    pub(crate) taken: Vec<(Trigger, String)>,
    /// Wave binds whose action is one shortcut, with their combo.
    pub(crate) overrides: Vec<(ShortcutTarget, String)>,
}

impl Claims {
    fn taken_by(&self, trigger: &Trigger) -> Option<&str> {
        self.taken
            .iter()
            .find(|(taken, _)| taken == trigger)
            .map(|(_, label)| label.as_str())
    }

    fn override_for(&self, app_id: &str, id: &str) -> Option<&str> {
        self.overrides
            .iter()
            .find(|(target, _)| target.is(app_id, id))
            .map(|(_, combo)| combo.as_str())
    }
}

#[derive(Debug, Default)]
pub(crate) struct Registry {
    /// Creation order, which is also resolution priority.
    pub(crate) sessions: Vec<Session>,
}

impl Registry {
    pub(crate) fn create(&mut self, handle: &str, owner: &str, app_id: &str) -> Result<(), String> {
        if self.sessions.iter().any(|session| session.handle == handle) {
            return Err("session handle already in use".into());
        }
        if self.sessions.len() >= MAX_SESSIONS {
            return Err(format!("at most {MAX_SESSIONS} global shortcut sessions"));
        }
        let per_app = self.sessions.iter().filter(|s| s.app_id == app_id).count();
        if per_app >= MAX_SESSIONS_PER_APP {
            return Err(format!(
                "at most {MAX_SESSIONS_PER_APP} global shortcut sessions per app"
            ));
        }
        self.sessions.push(Session {
            handle: handle.to_string(),
            owner: owner.to_string(),
            app_id: app_id.to_string(),
            shortcuts: Vec::new(),
        });
        Ok(())
    }

    fn owned_mut(&mut self, handle: &str, owner: &str) -> Result<&mut Session, String> {
        let session = self
            .sessions
            .iter_mut()
            .find(|session| session.handle == handle)
            .ok_or("unknown global shortcut session")?;
        if session.owner != owner {
            return Err("global shortcut session belongs to another DBus client".into());
        }
        Ok(session)
    }

    /// Replaces the session's shortcuts and resolves. Returns this session's
    /// report plus every other session whose triggers changed as a result.
    pub(crate) fn bind(
        &mut self,
        handle: &str,
        owner: &str,
        requests: Vec<ShortcutRequest>,
        claims: &Claims,
    ) -> Result<(Vec<ShortcutReport>, Vec<usize>), String> {
        let session = self.owned_mut(handle, owner)?;
        session.shortcuts = requests
            .into_iter()
            .map(|request| Shortcut {
                request,
                binding: Binding::Unbound(String::new()),
            })
            .collect();
        let before = self.all_reports();
        self.resolve_inner(claims);
        let index = self
            .sessions
            .iter()
            .position(|session| session.handle == handle)
            .expect("the session bound above is still registered");
        let changed = self
            .changed_since(&before)
            .into_iter()
            .filter(|&other| other != index)
            .collect();
        Ok((self.sessions[index].reports(), changed))
    }

    pub(crate) fn list(
        &mut self,
        handle: &str,
        owner: &str,
    ) -> Result<Vec<ShortcutReport>, String> {
        Ok(self.owned_mut(handle, owner)?.reports())
    }

    /// Removes one session. `None` when it did not exist or is not the
    /// caller's.
    pub(crate) fn close(&mut self, handle: &str, owner: &str) -> Option<Session> {
        let index = self
            .sessions
            .iter()
            .position(|session| session.handle == handle && session.owner == owner)?;
        Some(self.sessions.remove(index))
    }

    /// Drops every session a vanished DBus client created.
    pub(crate) fn remove_owner(&mut self, owner: &str) -> Vec<Session> {
        let (gone, kept) = std::mem::take(&mut self.sessions)
            .into_iter()
            .partition(|session| session.owner == owner);
        self.sessions = kept;
        gone
    }

    /// Re-resolves every trigger; returns the sessions whose reports changed.
    pub(crate) fn resolve(&mut self, claims: &Claims) -> Vec<usize> {
        let before = self.all_reports();
        self.resolve_inner(claims);
        self.changed_since(&before)
    }

    fn all_reports(&self) -> Vec<(String, Vec<ShortcutReport>)> {
        self.sessions
            .iter()
            .map(|session| (session.handle.clone(), session.reports()))
            .collect()
    }

    fn changed_since(&self, before: &[(String, Vec<ShortcutReport>)]) -> Vec<usize> {
        self.sessions
            .iter()
            .enumerate()
            .filter(|(_, session)| {
                before
                    .iter()
                    .find(|(handle, _)| *handle == session.handle)
                    .is_none_or(|(_, reports)| *reports != session.reports())
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn resolve_inner(&mut self, claims: &Claims) {
        let mut claimed: Vec<(Trigger, String)> = Vec::new();
        // Pass 1: Wave overrides win, and held triggers stay held.
        for session in &mut self.sessions {
            for shortcut in &mut session.shortcuts {
                if let Some(combo) = claims.override_for(&session.app_id, &shortcut.request.id) {
                    shortcut.binding = Binding::Wave(combo.to_string());
                    continue;
                }
                match shortcut.binding {
                    Binding::Preferred(trigger)
                        if claims.taken_by(&trigger).is_none()
                            && !claimed.iter().any(|(held, _)| *held == trigger) =>
                    {
                        claimed.push((trigger, owner_label(&session.app_id, &shortcut.request.id)));
                    }
                    Binding::Preferred(_) | Binding::Wave(_) => {
                        shortcut.binding = Binding::Unbound(String::new());
                    }
                    Binding::Unbound(_) => {}
                }
            }
        }
        // Pass 2: everything still waiting tries its preferred trigger.
        for session in &mut self.sessions {
            for shortcut in &mut session.shortcuts {
                if !matches!(shortcut.binding, Binding::Unbound(_)) {
                    continue;
                }
                shortcut.binding = preferred_binding(&shortcut.request, claims, &claimed);
                if let Binding::Preferred(trigger) = shortcut.binding {
                    claimed.push((trigger, owner_label(&session.app_id, &shortcut.request.id)));
                }
            }
        }
    }

    /// The shortcut whose own trigger matches a key press. Resolution keeps
    /// triggers unique, so there is at most one.
    pub(crate) fn matching(
        &self,
        held: Mods,
        keysym: Keysym,
        latin: Option<Keysym>,
    ) -> Option<Activation> {
        self.sessions.iter().find_map(|session| {
            session
                .shortcuts
                .iter()
                .find_map(|shortcut| match shortcut.binding {
                    Binding::Preferred(trigger) if trigger.matches(held, keysym, latin) => {
                        Some(Activation::new(session, &shortcut.request.id))
                    }
                    _ => None,
                })
        })
    }

    /// Every live session holding this shortcut, for a Wave bind or IPC.
    pub(crate) fn activations_for(&self, target: &ShortcutTarget) -> Vec<Activation> {
        self.sessions
            .iter()
            .filter(|session| session.app_id == target.app_id)
            .filter(|session| {
                session
                    .shortcuts
                    .iter()
                    .any(|shortcut| shortcut.request.id == target.shortcut_id)
            })
            .map(|session| Activation::new(session, &target.shortcut_id))
            .collect()
    }
}

fn owner_label(app_id: &str, id: &str) -> String {
    format!("global shortcut {app_id}:{id}")
}

fn preferred_binding(
    request: &ShortcutRequest,
    claims: &Claims,
    claimed: &[(Trigger, String)],
) -> Binding {
    let Some(text) = request.preferred_trigger.as_deref() else {
        return Binding::Unbound("no preferred trigger".into());
    };
    let trigger = match Trigger::parse(text) {
        Ok(trigger) => trigger,
        Err(err) => return Binding::Unbound(format!("preferred trigger {text:?}: {err}")),
    };
    if !trigger.safe_to_auto_bind() {
        return Binding::Unbound(format!(
            "{trigger} would capture typing; assign a trigger in Wave"
        ));
    }
    if let Some(label) = claims.taken_by(&trigger) {
        return Binding::Unbound(format!("{trigger} is taken by {label}"));
    }
    if let Some((_, label)) = claimed.iter().find(|(held, _)| *held == trigger) {
        return Binding::Unbound(format!("{trigger} is taken by {label}"));
    }
    Binding::Preferred(trigger)
}
