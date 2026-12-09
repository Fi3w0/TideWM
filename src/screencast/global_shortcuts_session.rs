//! Session objects, disconnect cleanup and signal delivery for
//! `global_shortcuts_portal.rs`.

use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};

use futures_util::StreamExt;
use smithay::reexports::calloop::channel::Sender;
use zbus::interface;
use zbus::message::Header;
use zbus::names::{BusName, OwnedUniqueName, UniqueName};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{NoneValue, ObjectPath, OwnedObjectPath};

use super::global_shortcuts_portal::{shortcut_list, ShortcutsPortal};
use super::portal::sender_of;
use super::ScreencastEvent;
use crate::tide_core::global_shortcuts::{PortalRequest, PortalSignal};

const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";

/// Registered session objects and the DBus client that created each, so a
/// disconnect can find and remove them.
pub(super) type ShortcutSessions = Arc<Mutex<HashMap<OwnedObjectPath, OwnedUniqueName>>>;

/// `org.freedesktop.impl.portal.Session` for one global shortcut session.
/// The frontend calls `Close` when the app closes the session or leaves
/// the bus.
pub(super) struct ShortcutSession {
    pub(super) path: OwnedObjectPath,
    pub(super) owner: OwnedUniqueName,
    pub(super) compositor: Sender<ScreencastEvent>,
    pub(super) sessions: ShortcutSessions,
}

#[interface(name = "org.freedesktop.impl.portal.Session")]
impl ShortcutSession {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }

    async fn close(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        if sender_of(&header)? != self.owner {
            return Err(zbus::fdo::Error::AccessDenied(
                "global shortcut session belongs to another D-Bus client".into(),
            ));
        }
        self.sessions.lock().unwrap().remove(&self.path);
        let _ = self
            .compositor
            .send(ScreencastEvent::GlobalShortcuts(PortalRequest::Close {
                session: self.path.to_string(),
                owner: self.owner.to_string(),
            }));
        // This call holds the object's lock; remove it once it returns.
        let connection = emitter.connection().clone();
        let path = self.path.clone();
        let task = emitter.connection().executor().spawn(
            async move {
                let _ = connection
                    .object_server()
                    .remove::<ShortcutSession, _>(&path)
                    .await;
            },
            "remove closed global shortcut session",
        );
        task.detach();
        Ok(())
    }

    // Part of the interface; TideWM never ends a session on its own, so it
    // has no sender yet.
    #[allow(dead_code)]
    #[zbus(signal)]
    async fn closed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Drops the sessions of a DBus client that left the bus without closing
/// them (the portal frontend restarting, or a direct caller exiting).
async fn watch_disconnects(
    connection: &zbus::Connection,
    sessions: ShortcutSessions,
    compositor: Sender<ScreencastEvent>,
) -> zbus::Result<()> {
    let proxy = zbus::fdo::DBusProxy::new(connection).await?;
    let mut stream = proxy
        .receive_name_owner_changed_with_args(&[(2, UniqueName::null_value())])
        .await?;
    while let Some(signal) = stream.next().await {
        let args = signal.args()?;
        let Some(name) = &**args.old_owner() else {
            continue;
        };
        let owner = OwnedUniqueName::from(name.to_owned());
        let stale: Vec<OwnedObjectPath> = {
            let mut sessions = sessions.lock().unwrap();
            let stale: Vec<_> = sessions
                .iter()
                .filter(|(_, session_owner)| **session_owner == owner)
                .map(|(path, _)| path.clone())
                .collect();
            for path in &stale {
                sessions.remove(path);
            }
            stale
        };
        if stale.is_empty() {
            continue;
        }
        let _ = compositor.send(ScreencastEvent::GlobalShortcuts(PortalRequest::OwnerGone {
            owner: owner.to_string(),
        }));
        for path in stale {
            let _ = connection
                .object_server()
                .remove::<ShortcutSession, _>(&path)
                .await;
            tracing::debug!(%path, "Removed abandoned global shortcut session");
        }
    }
    Ok(())
}

/// Outbound signals queued by the compositor thread.
pub(super) type Signals = mpsc::Receiver<PortalSignal>;

/// Starts disconnect cleanup on the connection's executor, then delivers
/// signals on the calling (DBus service) thread until the compositor's
/// queue closes.
pub(super) fn serve(
    connection: &zbus::blocking::Connection,
    (sessions, compositor, signals): (ShortcutSessions, Sender<ScreencastEvent>, Signals),
) {
    let watcher = connection.inner().clone();
    let task = connection.inner().executor().spawn(
        async move {
            if let Err(err) = watch_disconnects(&watcher, sessions, compositor).await {
                tracing::warn!(%err, "Global shortcuts disconnect watcher failed");
            }
        },
        "global shortcuts disconnect watcher",
    );
    task.detach();
    deliver_signals(connection, signals);
}

/// Runs on the DBus service thread for the rest of the process: emits each
/// signal the compositor queued, addressed to the session's owner.
fn deliver_signals(connection: &zbus::blocking::Connection, signals: Signals) {
    let Ok(portal) = connection
        .object_server()
        .interface::<_, ShortcutsPortal>(PORTAL_PATH)
    else {
        tracing::warn!("Global shortcuts portal interface is missing; signals stay undelivered");
        return;
    };
    let emitter = portal.signal_emitter().clone();
    while let Ok(signal) = signals.recv() {
        let (owner, session) = match &signal {
            PortalSignal::Activated(activation, _) | PortalSignal::Deactivated(activation, _) => {
                (&activation.owner, &activation.session)
            }
            PortalSignal::ShortcutsChanged { owner, session, .. } => (owner, session),
        };
        let (Ok(destination), Ok(path)) = (
            UniqueName::try_from(owner.clone()),
            ObjectPath::try_from(session.clone()),
        ) else {
            continue;
        };
        let emitter = emitter
            .clone()
            .set_destination(BusName::Unique(destination));
        let sent = async_io::block_on(async {
            match signal {
                PortalSignal::Activated(activation, time) => {
                    ShortcutsPortal::activated(
                        &emitter,
                        path,
                        &activation.shortcut_id,
                        time,
                        HashMap::new(),
                    )
                    .await
                }
                PortalSignal::Deactivated(activation, time) => {
                    ShortcutsPortal::deactivated(
                        &emitter,
                        path,
                        &activation.shortcut_id,
                        time,
                        HashMap::new(),
                    )
                    .await
                }
                PortalSignal::ShortcutsChanged { shortcuts, .. } => {
                    ShortcutsPortal::shortcuts_changed(&emitter, path, shortcut_list(shortcuts))
                        .await
                }
            }
        });
        if let Err(err) = sent {
            tracing::warn!(%err, "Failed to emit a global shortcut signal");
        }
    }
}
