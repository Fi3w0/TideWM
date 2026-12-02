//! Portal `org.freedesktop.impl.portal.Session` object, IPC teardown, and
//! D-Bus disconnect cleanup for `portal.rs`.

use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use zbus::interface;
use zbus::message::Header;
use zbus::names::{OwnedUniqueName, UniqueName};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{NoneValue, OwnedObjectPath};

use super::portal::{remove_session_if_same, sender_of, SessionEntry, SessionMap};

/// Registered at the frontend-supplied `session_handle` path for every
/// created session. `org.freedesktop.impl.portal.Session` (unlike
/// `org.freedesktop.impl.portal.ScreenCast` above) is shared by every portal
/// interface that has sessions, so this type intentionally doesn't know
/// anything ScreenCast-specific beyond how to tear one down.
pub(super) struct SessionObject {
    pub(super) path: OwnedObjectPath,
    pub(super) sessions: Arc<Mutex<SessionMap>>,
    pub(super) entry: Arc<SessionEntry>,
}

#[interface(name = "org.freedesktop.impl.portal.Session")]
impl SessionObject {
    /// Lowercase per `org.freedesktop.impl.portal.Session.xml` -- see the
    /// `Portal::version` doc comment above for why the case matters here.
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }

    async fn close(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        let caller = sender_of(&header)?;
        if caller != self.entry.owner {
            return Err(zbus::fdo::Error::AccessDenied(
                "portal session belongs to another D-Bus client".into(),
            ));
        }

        // Mark closed before unlinking so an in-flight Start cannot publish a
        // worker after this call. Remove only this exact reservation; a stale
        // object can never tear down a newer entry at the same path.
        self.entry.close();
        let mut sessions = self.sessions.lock().unwrap();
        remove_session_if_same(&mut sessions, &self.path, &self.entry);
        drop(sessions);

        // Matches `dbus.rs`'s `Session::stop`: this method call holds the
        // object server's read lock on `self`, so removing the interface
        // from within the same call would deadlock. Deferring to a detached
        // task lets this call return first.
        let removal_connection = emitter.connection().clone();
        let path = self.path.clone();
        let task = emitter.connection().executor().spawn(
            async move {
                if let Err(err) = removal_connection
                    .object_server()
                    .remove::<SessionObject, _>(&path)
                    .await
                {
                    tracing::debug!(%path, %err, "Portal screencast session was already removed");
                }
            },
            "remove closed portal screencast session",
        );
        task.detach();
        Ok(())
    }

    #[zbus(signal)]
    async fn closed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Closes a portal session through the same path as `Session.Close()`, emits
/// `Session.Closed` when the compositor initiated the stop, and unregisters
/// the D-Bus object.
pub(super) async fn close_portal_session(
    connection: &zbus::Connection,
    sessions: &Arc<Mutex<SessionMap>>,
    path: &OwnedObjectPath,
    entry: &Arc<SessionEntry>,
    emit_closed: bool,
) {
    let previous = entry.take_stream_and_close();
    {
        let mut map = sessions.lock().unwrap();
        remove_session_if_same(&mut map, path, entry);
    }
    blocking::unblock(move || drop(previous)).await;
    if emit_closed {
        if let Ok(emitter) = SignalEmitter::new(connection, path.clone()) {
            let _ = SessionObject::closed(&emitter).await;
        }
    }
    if let Err(err) = connection
        .object_server()
        .remove::<SessionObject, _>(path)
        .await
    {
        tracing::debug!(%path, %err, "Portal screencast session was already removed");
    }
}

/// Spawned once alongside `dbus.rs`'s own Mutter-interface disconnect
/// watcher, on the same connection. A second, independent
/// `NameOwnerChanged` subscription is simpler and safer to reason about
/// than threading this module's session map through the existing watcher's
/// private state, at the cost of one extra lightweight signal subscription.
pub(super) async fn watch_disconnects(
    connection: &zbus::Connection,
    sessions: Arc<Mutex<SessionMap>>,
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
        let stale: Vec<(OwnedObjectPath, Arc<SessionEntry>)> = {
            let mut sessions = sessions.lock().unwrap();
            let stale: Vec<_> = sessions
                .iter()
                .filter(|(_, entry)| entry.owner == owner)
                .map(|(path, entry)| (path.clone(), entry.clone()))
                .collect();
            for (path, _) in &stale {
                sessions.remove(path);
            }
            stale
        };
        for (path, entry) in stale {
            entry.close();
            let _ = connection
                .object_server()
                .remove::<SessionObject, _>(&path)
                .await;
            tracing::debug!(%path, "Removed abandoned portal screencast session");
        }
    }
    Ok(())
}
