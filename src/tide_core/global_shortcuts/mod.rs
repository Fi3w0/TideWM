//! Global shortcuts for the `org.freedesktop.impl.portal.GlobalShortcuts`
//! backend: apps such as Discord (push-to-talk) or OBS register shortcuts
//! that fire while another window has focus.
//!
//! The compositor thread owns every session here. The DBus side
//! (`screencast::global_shortcuts_portal`, behind the `screencast` feature)
//! only forwards validated `PortalRequest`s over the calloop channel and
//! emits the `PortalSignal`s queued below. A press of a bound chord emits
//! `Activated`, its release `Deactivated`, and neither reaches the focused
//! client.

// Without the `screencast` feature there is no DBus side: no session is
// ever created, and only the IPC listing, Wave binds and tests reach this.
#![cfg_attr(not(feature = "screencast"), allow(dead_code, unused_imports))]

mod json;
mod registry;
mod target;
mod tide;
mod trigger;
mod validate;

pub(crate) use registry::Claims;
pub use target::ShortcutTarget;
pub(crate) use trigger::Trigger;
pub(crate) use validate::{shortcut_requests, valid_app_id, valid_session_handle, RawShortcut};

use std::collections::HashMap;
use std::sync::mpsc::{SyncSender, TrySendError};

pub(crate) const MAX_SESSIONS: usize = 64;
pub(crate) const MAX_SESSIONS_PER_APP: usize = 8;
pub(crate) const MAX_SHORTCUTS_PER_SESSION: usize = 64;
pub(crate) const MAX_APP_ID_BYTES: usize = 255;
pub(crate) const MAX_SESSION_HANDLE_BYTES: usize = 512;
pub(crate) const MAX_SHORTCUT_ID_BYTES: usize = 256;
pub(crate) const MAX_DESCRIPTION_BYTES: usize = 1024;
pub(crate) const MAX_TRIGGER_BYTES: usize = 128;
/// Outbound signals waiting for the DBus thread. A full queue drops the
/// signal and logs instead of blocking input.
pub(crate) const SIGNAL_QUEUE: usize = 256;

/// One shortcut as an app asked for it, after validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShortcutRequest {
    pub(crate) id: String,
    pub(crate) description: String,
    pub(crate) preferred_trigger: Option<String>,
}

/// One entry of the portal's `shortcuts` result: `trigger_description` is
/// empty while the shortcut has no trigger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShortcutReport {
    pub(crate) id: String,
    pub(crate) description: String,
    pub(crate) trigger_description: String,
}

/// Who hears about one press: the session's owner, its handle, the id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Activation {
    pub(crate) owner: String,
    pub(crate) session: String,
    pub(crate) shortcut_id: String,
}

impl Activation {
    fn new(session: &registry::Session, shortcut_id: &str) -> Self {
        Self {
            owner: session.owner.clone(),
            session: session.handle.clone(),
            shortcut_id: shortcut_id.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PortalSignal {
    Activated(Activation, u64),
    Deactivated(Activation, u64),
    ShortcutsChanged {
        owner: String,
        session: String,
        shortcuts: Vec<ShortcutReport>,
    },
}

pub(crate) type Reply<T> = SyncSender<Result<T, String>>;

/// A portal call forwarded from the DBus thread. `owner` is the caller's
/// DBus unique name; every request after `CreateSession` must come from it.
pub(crate) enum PortalRequest {
    CreateSession {
        session: String,
        owner: String,
        app_id: String,
        reply: Reply<()>,
    },
    Bind {
        session: String,
        owner: String,
        shortcuts: Vec<ShortcutRequest>,
        reply: Reply<Vec<ShortcutReport>>,
    },
    List {
        session: String,
        owner: String,
        reply: Reply<Vec<ShortcutReport>>,
    },
    Close {
        session: String,
        owner: String,
    },
    /// The DBus client disconnected; drop all of its sessions.
    OwnerGone {
        owner: String,
    },
}

#[derive(Debug, Default)]
pub struct GlobalShortcuts {
    pub(crate) registry: registry::Registry,
    /// Keys whose press fired shortcuts (or matched a shortcut Wave bind),
    /// by keycode. The release is swallowed too, and fires `Deactivated`
    /// for whoever got `Activated`, even if modifiers changed meanwhile.
    pressed: HashMap<u32, Vec<Activation>>,
    portal: Option<SyncSender<PortalSignal>>,
    #[cfg(test)]
    pub(crate) sent: Vec<PortalSignal>,
}

impl GlobalShortcuts {
    /// Connects the queue the DBus thread drains.
    pub(crate) fn attach_portal(&mut self, sender: SyncSender<PortalSignal>) {
        self.portal = Some(sender);
    }

    pub(crate) fn emit(&mut self, signal: PortalSignal) {
        #[cfg(test)]
        self.sent.push(signal.clone());
        let Some(portal) = &self.portal else {
            return;
        };
        match portal.try_send(signal) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                tracing::warn!("Global shortcut signal queue is full; dropping a signal");
            }
            Err(TrySendError::Disconnected(_)) => self.portal = None,
        }
    }

    /// Records a press that fired `activations` and emits `Activated`. A
    /// repeat of the same press (a host that sends key repeat to the nested
    /// window) changes nothing; a different press of a key still held (a
    /// lost release) ends the first.
    pub(crate) fn press(&mut self, keycode: u32, activations: Vec<Activation>, time_ms: u64) {
        if self.pressed.get(&keycode) == Some(&activations) {
            return;
        }
        self.release(keycode, time_ms);
        for activation in &activations {
            self.emit(PortalSignal::Activated(activation.clone(), time_ms));
        }
        self.pressed.insert(keycode, activations);
    }

    /// Ends a tracked press. `false` when this key started no shortcut, so
    /// the caller forwards the release as usual.
    pub(crate) fn release(&mut self, keycode: u32, time_ms: u64) -> bool {
        let Some(activations) = self.pressed.remove(&keycode) else {
            return false;
        };
        for activation in activations {
            self.emit(PortalSignal::Deactivated(activation, time_ms));
        }
        true
    }

    /// Ends every press, for releases that will never arrive (host focus
    /// loss, VT switch). A push-to-talk must not stay keyed.
    pub(crate) fn release_all(&mut self, time_ms: u64) {
        let keycodes: Vec<u32> = self.pressed.keys().copied().collect();
        for keycode in keycodes {
            self.release(keycode, time_ms);
        }
    }

    /// A press for a removed session stays tracked so its release is still
    /// swallowed, but no longer signals anyone.
    fn forget_session(&mut self, session: &str) {
        for activations in self.pressed.values_mut() {
            activations.retain(|activation| activation.session != session);
        }
    }

    /// Emits `ShortcutsChanged` for sessions whose triggers changed.
    fn announce(&mut self, changed: Vec<usize>) {
        for index in changed {
            let session = &self.registry.sessions[index];
            let signal = PortalSignal::ShortcutsChanged {
                owner: session.owner.clone(),
                session: session.handle.clone(),
                shortcuts: session.reports(),
            };
            self.emit(signal);
        }
    }
}

#[cfg(test)]
mod tests;
