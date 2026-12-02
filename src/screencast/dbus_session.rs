//! Mutter `Stream` D-Bus object, IPC single-stream teardown, and client
//! disconnect cleanup for `dbus.rs`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use zbus::interface;
use zbus::names::{OwnedUniqueName, UniqueName};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{NoneValue, OwnedObjectPath, OwnedValue, Value};

use super::dbus::{Session, SessionRegistry};

pub(super) struct Stream {
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) cursor_mode: u32,
}

#[interface(name = "org.gnome.Mutter.ScreenCast.Stream")]
impl Stream {
    /// Only the `size` key: real Mutter's `Parameters` dict is documented
    /// to carry more (`position`, `cursor-mode`, `mapping-id`...) but
    /// `size` is the one every consumer actually needs before a stream
    /// exists to negotiate PipeWire formats against, and the only one
    /// this module has verified data for. Add the rest if a real client
    /// turns out to require them.
    #[zbus(property)]
    fn parameters(&self) -> HashMap<String, OwnedValue> {
        let mut params = HashMap::new();
        params.insert(
            "size".to_string(),
            OwnedValue::try_from(Value::from((self.width, self.height)))
                .expect("tuple of two i32s always converts to OwnedValue"),
        );
        params.insert(
            "cursor-mode".to_string(),
            OwnedValue::from(self.cursor_mode),
        );
        params
    }

    #[zbus(signal)]
    pub(super) async fn pipe_wire_stream_added(
        emitter: &SignalEmitter<'_>,
        node_id: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(super) async fn closed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

pub(super) async fn watch_disconnects(
    connection: &zbus::Connection,
    sessions: Arc<Mutex<SessionRegistry>>,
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
        let paths = sessions.lock().unwrap().take_owner(&owner);
        for path in paths {
            remove_abandoned_session(connection, &path).await;
        }
    }
    Ok(())
}

pub(super) async fn remove_abandoned_session(
    connection: &zbus::Connection,
    path: &OwnedObjectPath,
) {
    let object_server = connection.object_server();
    let Ok(interface) = object_server.interface::<_, Session>(path).await else {
        return;
    };
    let streams = {
        let session = interface.get().await;
        session.close_and_take_streams()
    };
    if let Some(streams) = streams {
        for stream in streams {
            let _ = object_server.remove::<Stream, _>(&stream.path).await;
        }
    }
    let _ = object_server.remove::<Session, _>(path).await;
    tracing::debug!(%path, "Removed abandoned screencast session");
}

pub(super) async fn stop_mutter_stream(
    connection: &zbus::Connection,
    registry: &Arc<Mutex<SessionRegistry>>,
    owner: &OwnedUniqueName,
    session_path: &OwnedObjectPath,
    stream_path: &OwnedObjectPath,
) {
    let object_server = connection.object_server();
    let Ok(interface) = object_server.interface::<_, Session>(session_path).await else {
        return;
    };
    let (removed, session_closed) = {
        let session = interface.get().await;
        session.take_stream(stream_path)
    };
    drop(interface);
    if let Some(stream) = removed {
        blocking::unblock(move || drop(stream)).await;
    }
    if let Ok(stream_emitter) = SignalEmitter::new(connection, stream_path.clone()) {
        let _ = Stream::closed(&stream_emitter).await;
    }
    let _ = object_server.remove::<Stream, _>(stream_path).await;
    if session_closed {
        if let Ok(session_emitter) = SignalEmitter::new(connection, session_path.clone()) {
            let _ = Session::closed(&session_emitter).await;
        }
        registry.lock().unwrap().remove(owner, session_path);
        let _ = object_server.remove::<Session, _>(session_path).await;
    }
}
