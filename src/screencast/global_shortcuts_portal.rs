//! `org.freedesktop.impl.portal.GlobalShortcuts` backend (version 1),
//! served beside the ScreenCast backend at `/org/freedesktop/portal/desktop`
//! under the same `org.freedesktop.impl.portal.desktop.tidewm` name.
//!
//! This side only checks what arrives over DBus and forwards it: sessions,
//! triggers and key handling live on the compositor thread in
//! `tide_core::global_shortcuts`. There is no dialog. A shortcut whose
//! preferred trigger is free gets it, any other shortcut is returned with an
//! empty `trigger_description` and can be given a trigger from Wave.

use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};

use smithay::reexports::calloop::channel::Sender;
use zbus::interface;
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::global_shortcuts_session::{ShortcutSession, ShortcutSessions};
use super::portal::sender_of;
use super::ScreencastEvent;
use crate::tide_core::global_shortcuts::{
    shortcut_requests, valid_app_id, valid_session_handle, PortalRequest, RawShortcut, Reply,
    ShortcutReport,
};

const RESPONSE_SUCCESS: u32 = 0;
const RESPONSE_OTHER_ERROR: u32 = 2;

type Results = (u32, HashMap<String, OwnedValue>);

fn failed() -> zbus::fdo::Result<Results> {
    Ok((RESPONSE_OTHER_ERROR, HashMap::new()))
}

pub(super) struct ShortcutsPortal {
    compositor: Sender<ScreencastEvent>,
    sessions: ShortcutSessions,
}

impl ShortcutsPortal {
    pub(super) fn new(compositor: Sender<ScreencastEvent>) -> (Self, ShortcutSessions) {
        let sessions: ShortcutSessions = Arc::new(Mutex::new(HashMap::new()));
        (
            Self {
                compositor,
                sessions: sessions.clone(),
            },
            sessions,
        )
    }

    /// Hands one request to the compositor thread and waits for its answer
    /// off the DBus executor.
    async fn ask<T: Send + 'static>(
        &self,
        build: impl FnOnce(Reply<T>) -> PortalRequest,
    ) -> Result<T, String> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.compositor
            .send(ScreencastEvent::GlobalShortcuts(build(reply)))
            .map_err(|_| "compositor event loop is gone".to_string())?;
        blocking::unblock(move || answer.recv())
            .await
            .map_err(|_| "compositor dropped the request".to_string())?
    }
}

fn str_option<'a>(options: &'a HashMap<String, OwnedValue>, key: &str) -> Option<&'a str> {
    match options.get(key).map(|value| &**value) {
        Some(Value::Str(text)) => Some(text.as_str()),
        _ => None,
    }
}

fn owned_str(text: String) -> OwnedValue {
    OwnedValue::try_from(Value::from(text)).expect("a String always converts to OwnedValue")
}

/// The `a(sa{sv})` shortcut list used by results and `ShortcutsChanged`.
pub(super) fn shortcut_list(
    reports: Vec<ShortcutReport>,
) -> Vec<(String, HashMap<String, OwnedValue>)> {
    reports
        .into_iter()
        .map(|report| {
            let mut properties = HashMap::new();
            properties.insert("description".to_string(), owned_str(report.description));
            properties.insert(
                "trigger_description".to_string(),
                owned_str(report.trigger_description),
            );
            (report.id, properties)
        })
        .collect()
}

fn shortcut_results(reports: Vec<ShortcutReport>) -> Results {
    let mut results = HashMap::new();
    results.insert(
        "shortcuts".to_string(),
        OwnedValue::try_from(Value::from(shortcut_list(reports)))
            .expect("a(sa{sv}) of owned strings always converts to OwnedValue"),
    );
    (RESPONSE_SUCCESS, results)
}

#[interface(name = "org.freedesktop.impl.portal.GlobalShortcuts")]
impl ShortcutsPortal {
    // Lowercase per the interface XML, as for ScreenCast's `version`.
    // Version 2 only adds ConfigureShortcuts, which opens a settings dialog
    // TideWM does not have.
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }

    async fn create_session(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        _options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<Results> {
        let owner = sender_of(&header)?;
        if !valid_session_handle(session_handle.as_str()) || !valid_app_id(&app_id) {
            tracing::warn!("Refusing a global shortcut session with an oversized handle or app id");
            return failed();
        }
        let created = self
            .ask(|reply| PortalRequest::CreateSession {
                session: session_handle.to_string(),
                owner: owner.to_string(),
                app_id: app_id.clone(),
                reply,
            })
            .await;
        if let Err(err) = created {
            tracing::warn!(%err, app_id, "Refused a global shortcut session");
            return failed();
        }
        let object = ShortcutSession {
            path: session_handle.clone(),
            owner: owner.clone(),
            compositor: self.compositor.clone(),
            sessions: self.sessions.clone(),
        };
        self.sessions
            .lock()
            .unwrap()
            .insert(session_handle.clone(), owner.clone());
        if let Err(err) = emitter
            .connection()
            .object_server()
            .at(&session_handle, object)
            .await
        {
            tracing::warn!(%err, "Failed to register a global shortcut session object");
            self.sessions.lock().unwrap().remove(&session_handle);
            let _ = self
                .compositor
                .send(ScreencastEvent::GlobalShortcuts(PortalRequest::Close {
                    session: session_handle.to_string(),
                    owner: owner.to_string(),
                }));
            return failed();
        }
        Ok((RESPONSE_SUCCESS, HashMap::new()))
    }

    async fn bind_shortcuts(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        shortcuts: Vec<(String, HashMap<String, OwnedValue>)>,
        _parent_window: String,
        _options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
    ) -> zbus::fdo::Result<Results> {
        let owner = sender_of(&header)?;
        let raw: Vec<RawShortcut<'_>> = shortcuts
            .iter()
            .map(|(id, options)| RawShortcut {
                id,
                description: str_option(options, "description"),
                preferred_trigger: str_option(options, "preferred_trigger"),
            })
            .collect();
        let requests = match shortcut_requests(&raw) {
            Ok(requests) => requests,
            Err(err) => {
                tracing::warn!(%err, "Refused a global shortcut bind");
                return failed();
            }
        };
        let bound = self
            .ask(|reply| PortalRequest::Bind {
                session: session_handle.to_string(),
                owner: owner.to_string(),
                shortcuts: requests,
                reply,
            })
            .await;
        match bound {
            Ok(reports) => Ok(shortcut_results(reports)),
            Err(err) => {
                tracing::warn!(%err, %session_handle, "Global shortcut bind failed");
                failed()
            }
        }
    }

    async fn list_shortcuts(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        #[zbus(header)] header: Header<'_>,
    ) -> zbus::fdo::Result<Results> {
        let owner = sender_of(&header)?;
        let listed = self
            .ask(|reply| PortalRequest::List {
                session: session_handle.to_string(),
                owner: owner.to_string(),
                reply,
            })
            .await;
        match listed {
            Ok(reports) => Ok(shortcut_results(reports)),
            Err(err) => {
                tracing::debug!(%err, %session_handle, "Global shortcut list failed");
                failed()
            }
        }
    }

    #[zbus(signal)]
    pub(super) async fn activated(
        emitter: &SignalEmitter<'_>,
        session_handle: ObjectPath<'_>,
        shortcut_id: &str,
        timestamp: u64,
        options: HashMap<&str, Value<'_>>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn deactivated(
        emitter: &SignalEmitter<'_>,
        session_handle: ObjectPath<'_>,
        shortcut_id: &str,
        timestamp: u64,
        options: HashMap<&str, Value<'_>>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn shortcuts_changed(
        emitter: &SignalEmitter<'_>,
        session_handle: ObjectPath<'_>,
        shortcuts: Vec<(String, HashMap<String, OwnedValue>)>,
    ) -> zbus::Result<()>;
}

#[cfg(test)]
#[path = "global_shortcuts_portal_tests.rs"]
mod tests;
