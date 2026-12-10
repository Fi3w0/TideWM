//! `org.freedesktop.impl.portal.ScreenCast` backend, registered as
//! `org.freedesktop.impl.portal.desktop.tidewm`. The portal descriptor and
//! routing configuration under `share/xdg-desktop-portal/` direct the desktop
//! portal frontend here.
//!
//! Each session owns at most one PipeWire stream. `Start` asks the compositor
//! thread to select a monitor, window, or virtual source; the DBus worker does
//! not inspect live compositor state directly. `CHANGELOG.md` records the
//! runtime verification scope.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use zbus::interface;
use zbus::message::Header;
use zbus::names::OwnedUniqueName;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use super::portal_session::{close_portal_session, SessionObject};
use super::stream_rate::StreamRate;
use super::{pipewire_thread, restore, CursorMode, OutputSnapshot, ScreencastEvent};

const MAX_PORTAL_SESSIONS: usize = 8;

const SOURCE_TYPE_MONITOR: u32 = 1;
const SOURCE_TYPE_WINDOW: u32 = 2;
const SOURCE_TYPE_VIRTUAL: u32 = 4;
const SOURCE_TYPES: u32 = SOURCE_TYPE_MONITOR | SOURCE_TYPE_WINDOW | SOURCE_TYPE_VIRTUAL;

pub(super) struct SessionEntry {
    pub(super) owner: OwnedUniqueName,
    /// False while the path is only reserved in `SessionMap`; callers cannot
    /// use the session until object-server registration has succeeded.
    registered: AtomicBool,
    /// `None` until `SelectSources` runs; `Start` requires it.
    cursor_mode: Mutex<Option<CursorMode>>,
    source_types: Mutex<Option<u32>>,
    restore: Mutex<restore::SessionRestore>,
    stream: Mutex<PortalStreamState>,
}

pub(super) struct PortalStream {
    handle: pipewire_thread::StreamHandle,
}

pub(super) enum PortalStreamState {
    Idle,
    Starting,
    Active { stream: PortalStream },
    Closed,
}

impl SessionEntry {
    pub(super) fn take_stream_and_close(&self) -> PortalStreamState {
        let mut state = self.stream.lock().unwrap();
        std::mem::replace(&mut *state, PortalStreamState::Closed)
    }

    pub(super) fn close(&self) {
        // Drop a live PipeWire handle after releasing the state mutex: its
        // destructor stops and joins the worker thread.
        drop(self.take_stream_and_close());
    }
}

/// Owns the atomic `Starting` reservation across the picker/PipeWire awaits.
/// Any early return resets it to `Idle`; a concurrent close changes it to
/// `Closed`, causing `complete` to reject and drop the newly started stream.
struct StartReservation {
    entry: Arc<SessionEntry>,
    armed: bool,
}

impl StartReservation {
    fn begin(entry: Arc<SessionEntry>) -> Option<Self> {
        let stale = {
            let mut state = entry.stream.lock().unwrap();
            match &*state {
                PortalStreamState::Idle => {
                    *state = PortalStreamState::Starting;
                    None
                }
                PortalStreamState::Active { stream } if !stream.handle.is_alive() => {
                    Some(std::mem::replace(&mut *state, PortalStreamState::Starting))
                }
                PortalStreamState::Starting
                | PortalStreamState::Active { .. }
                | PortalStreamState::Closed => return None,
            }
        };
        // Joining a failed PipeWire worker can still block briefly. Never do
        // it while holding the session-state mutex used by Close/Start.
        drop(stale);
        Some(Self { entry, armed: true })
    }

    fn complete(mut self, stream: PortalStream) -> Result<(), PortalStream> {
        let mut state = self.entry.stream.lock().unwrap();
        let result = if matches!(*state, PortalStreamState::Starting) {
            *state = PortalStreamState::Active { stream };
            Ok(())
        } else {
            Err(stream)
        };
        self.armed = false;
        result
    }
}

impl Drop for StartReservation {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let mut state = self.entry.stream.lock().unwrap();
        if matches!(*state, PortalStreamState::Starting) {
            *state = PortalStreamState::Idle;
        }
    }
}

pub(super) type SessionMap = HashMap<OwnedObjectPath, Arc<SessionEntry>>;

fn reserve_session(
    sessions: &mut SessionMap,
    path: OwnedObjectPath,
    entry: Arc<SessionEntry>,
) -> bool {
    if sessions.len() >= MAX_PORTAL_SESSIONS || sessions.contains_key(&path) {
        return false;
    }
    sessions.insert(path, entry);
    true
}

pub(super) fn remove_session_if_same(
    sessions: &mut SessionMap,
    path: &OwnedObjectPath,
    expected: &Arc<SessionEntry>,
) -> bool {
    if !sessions
        .get(path)
        .is_some_and(|current| Arc::ptr_eq(current, expected))
    {
        return false;
    }
    sessions.remove(path);
    true
}

pub(super) struct Portal {
    compositor: smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
    next_id: Arc<AtomicU64>,
    sessions: Arc<Mutex<SessionMap>>,
    ipc_registry: Arc<super::ipc::ScreencastRegistry>,
}

impl Portal {
    pub(super) fn new(
        _outputs: Arc<Mutex<Vec<OutputSnapshot>>>,
        compositor: smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
        next_id: Arc<AtomicU64>,
        ipc_registry: Arc<super::ipc::ScreencastRegistry>,
    ) -> (Self, Arc<Mutex<SessionMap>>) {
        let sessions = Arc::new(Mutex::new(HashMap::new()));
        (
            Self {
                compositor,
                next_id,
                sessions: sessions.clone(),
                ipc_registry,
            },
            sessions,
        )
    }
}

pub(super) fn sender_of(header: &Header<'_>) -> zbus::fdo::Result<OwnedUniqueName> {
    header
        .sender()
        .map(|name| OwnedUniqueName::from(name.to_owned()))
        .ok_or_else(|| zbus::fdo::Error::Failed("no sender on portal screencast DBus call".into()))
}

const RESPONSE_SUCCESS: u32 = 0;
const RESPONSE_OTHER_ERROR: u32 = 2;

#[interface(name = "org.freedesktop.impl.portal.ScreenCast")]
impl Portal {
    #[zbus(property)]
    fn available_source_types(&self) -> u32 {
        SOURCE_TYPES
    }

    #[zbus(property)]
    fn available_cursor_modes(&self) -> u32 {
        super::cursor_mode::PORTAL_MODES
    }

    // Claims support for interface version 4 (adds `source_type` to each
    // stream and `persist_mode`/`restore_data` restore tokens) -- not the
    // current upstream version 6, since `mapping_id`/`pipewire-serial`
    // (versions 5-6) aren't implemented. Claiming a version this backend
    // doesn't back would invite a frontend to rely on fields that never
    // arrive.
    //
    // `name = "version"` matters: `org.freedesktop.impl.portal.ScreenCast.xml`
    // declares this one property lowercase (unlike `AvailableCursorModes`/
    // `AvailableSourceTypes`, which are PascalCase), and zbus's default
    // PascalCase-ing would otherwise export it as `Version`. xdg-desktop-portal's
    // frontend does a case-sensitive lookup for `version` to decide whether the
    // backend is new enough to bother mirroring `AvailableCursorModes` at all --
    // get the case wrong and that lookup silently reads 0, so it never binds
    // `AvailableCursorModes` and every client's requested cursor mode reads back
    // as unavailable, forever, with no error anywhere on TideWM's side to see.
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        4
    }

    /// The request handle is unused because session creation returns without
    /// displaying cancellable UI. Source selection is handled by `Start`.
    async fn create_session(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        _options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        let owner = sender_of(&header)?;
        let entry = Arc::new(SessionEntry {
            owner,
            registered: AtomicBool::new(false),
            cursor_mode: Mutex::new(None),
            source_types: Mutex::new(None),
            restore: Mutex::new(restore::SessionRestore::default()),
            stream: Mutex::new(PortalStreamState::Idle),
        });

        {
            let mut sessions = self.sessions.lock().unwrap();
            if !reserve_session(&mut sessions, session_handle.clone(), entry.clone()) {
                return Ok((RESPONSE_OTHER_ERROR, HashMap::new()));
            }
            // Reserve atomically before awaiting object registration. A
            // duplicate caller can no longer replace an existing session.
        }

        let session_object = SessionObject {
            path: session_handle.clone(),
            sessions: self.sessions.clone(),
            entry: entry.clone(),
        };
        if let Err(err) = emitter
            .connection()
            .object_server()
            .at(&session_handle, session_object)
            .await
        {
            let mut sessions = self.sessions.lock().unwrap();
            remove_session_if_same(&mut sessions, &session_handle, &entry);
            tracing::warn!(%err, "Failed to register portal screencast session object");
            return Ok((RESPONSE_OTHER_ERROR, HashMap::new()));
        }
        entry.registered.store(true, Ordering::Release);

        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let token = format!("tidewm{id}");
        let mut results = HashMap::new();
        // `session_handle_token` is load-bearing: modern xdg-desktop-portal
        // (1.17+) builds its own session from the backend's token and
        // *asserts* it is present (`xdp_session_initable_init`), crashing
        // the whole portal when a backend replies without it. The old
        // `session_id` key is kept for older portal versions.
        results.insert(
            "session_handle_token".to_string(),
            OwnedValue::try_from(Value::from(token.clone()))
                .expect("a String always converts to OwnedValue"),
        );
        results.insert(
            "session_id".to_string(),
            OwnedValue::try_from(Value::from(token))
                .expect("a String always converts to OwnedValue"),
        );
        tracing::debug!(%session_handle, "Portal screencast session created");
        Ok((RESPONSE_SUCCESS, results))
    }

    // Honors the portal source-type bitmask, `cursor_mode`, `persist_mode`,
    // and `restore_data`. `multiple` is ignored -- this backend never offers
    // more than one stream per session.
    async fn select_sources(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        _app_id: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
    ) -> zbus::fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        let Some(entry) = self.authorized_session(&session_handle, &header)? else {
            return Ok((RESPONSE_OTHER_ERROR, HashMap::new()));
        };

        let types = options
            .get("types")
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(SOURCE_TYPE_MONITOR)
            & SOURCE_TYPES;
        if types == 0 {
            tracing::warn!(
                types,
                "Portal screencast requested no supported source type"
            );
            return Ok((RESPONSE_OTHER_ERROR, HashMap::new()));
        }

        // A mode that is not one advertised ends the session, per the spec.
        let Some(cursor_mode) = CursorMode::from_portal_options(&options) else {
            tracing::warn!("Portal screencast requested an unsupported cursor mode");
            return Ok((RESPONSE_OTHER_ERROR, HashMap::new()));
        };
        *entry.cursor_mode.lock().unwrap() = Some(cursor_mode);
        *entry.source_types.lock().unwrap() = Some(types);
        *entry.restore.lock().unwrap() = restore::SessionRestore::from_options(&options);

        Ok((RESPONSE_SUCCESS, HashMap::new()))
    }

    /// `parent_window` is unused because the picker is compositor-owned rather
    /// than a separate desktop window that needs transient parenting.
    #[allow(clippy::too_many_arguments)]
    async fn start(
        &self,
        _handle: OwnedObjectPath,
        session_handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        _options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        let Some(entry) = self.authorized_session(&session_handle, &header)? else {
            return Ok((RESPONSE_OTHER_ERROR, HashMap::new()));
        };

        let Some(cursor_mode) = *entry.cursor_mode.lock().unwrap() else {
            tracing::warn!(%session_handle, "Portal screencast Start called before SelectSources");
            return Ok((RESPONSE_OTHER_ERROR, HashMap::new()));
        };
        let Some(source_types) = *entry.source_types.lock().unwrap() else {
            return Ok((RESPONSE_OTHER_ERROR, HashMap::new()));
        };
        let restore_session = entry.restore.lock().unwrap().clone();
        let Some(start_reservation) = StartReservation::begin(entry.clone()) else {
            return Ok((RESPONSE_OTHER_ERROR, HashMap::new()));
        };

        let (choice_tx, choice_rx) = mpsc::sync_channel(1);
        if self
            .compositor
            .send(ScreencastEvent::PickSource {
                source_types,
                app_id: super::ipc::normalize_client_app(&app_id),
                restore: restore_session.target,
                persist: restore_session.persist_mode != 0,
                response: choice_tx,
            })
            .is_err()
        {
            return Ok((RESPONSE_OTHER_ERROR, HashMap::new()));
        }
        let choice = blocking::unblock(move || choice_rx.recv())
            .await
            .ok()
            .flatten();
        let Some(choice) = choice else {
            // Portal response 1 is user cancellation.
            return Ok((1, HashMap::new()));
        };

        let source = choice.source.clone();
        let source_for_info = source.clone();
        let compositor = self.compositor.clone();
        let (width, height) = (choice.width, choice.height);
        let rate = StreamRate::for_refresh(choice.refresh_mhz);
        let exit_slot = super::ipc::ExitSlot::new();
        let exit_for_worker = exit_slot.clone();
        let started = blocking::unblock(move || {
            pipewire_thread::start(
                source,
                width,
                height,
                cursor_mode,
                rate,
                compositor,
                exit_for_worker,
            )
        })
        .await;

        let (handle, node_id) = match started {
            Ok(started) => started,
            Err(err) => {
                tracing::warn!(%err, "Portal screencast PipeWire startup failed");
                return Ok((RESPONSE_OTHER_ERROR, HashMap::new()));
            }
        };

        let alive = handle.alive_flag();
        if let Err(stream) = start_reservation.complete(PortalStream { handle }) {
            // The session was closed while the picker or PipeWire startup was
            // in flight. Dropping this handle stops the late worker.
            drop(stream);
            return Ok((RESPONSE_OTHER_ERROR, HashMap::new()));
        }

        let info = super::ipc::ScreencastSessionInfo {
            id: 0,
            source: source_for_info,
            window_app_id: None,
            client_pid: None,
            client_app: super::ipc::normalize_client_app(&app_id),
            started_at: super::ipc::now_unix_secs(),
            width,
            height,
            fps: Some(rate.offered_fps()),
            cursor_mode,
            node_id: Some(node_id),
        };
        let conn = emitter.connection().clone();
        let sessions = self.sessions.clone();
        let path = session_handle.clone();
        let entry_for_stop = entry.clone();
        self.ipc_registry.track_live_stream(
            info,
            &alive,
            &exit_slot,
            Box::new(move || {
                let task_conn = conn.clone();
                let task = conn.executor().spawn(
                    async move {
                        close_portal_session(&task_conn, &sessions, &path, &entry_for_stop, true)
                            .await;
                    },
                    "stop portal screencast from IPC",
                );
                task.detach();
            }),
        );

        let mut stream_props: HashMap<String, OwnedValue> = HashMap::new();
        stream_props.insert(
            "position".to_string(),
            OwnedValue::try_from(Value::from((0i32, 0i32)))
                .expect("tuple of two i32s always converts to OwnedValue"),
        );
        stream_props.insert(
            "size".to_string(),
            OwnedValue::try_from(Value::from((width as i32, height as i32)))
                .expect("tuple of two i32s always converts to OwnedValue"),
        );
        stream_props.insert(
            "source_type".to_string(),
            OwnedValue::from(choice.source_type),
        );
        let streams: Vec<(u32, HashMap<String, OwnedValue>)> = vec![(node_id, stream_props)];

        let mut results = HashMap::new();
        results.insert(
            "streams".to_string(),
            OwnedValue::try_from(Value::from(streams))
                .expect("Vec<(u32, HashMap<String, OwnedValue>)> always converts to OwnedValue"),
        );
        for (key, value) in restore::start_results(
            &choice,
            restore_session.persist_mode,
            choice.identity.is_some(),
        ) {
            results.insert(key.to_string(), value);
        }
        tracing::debug!(%session_handle, node_id, "Portal screencast stream started");
        Ok((RESPONSE_SUCCESS, results))
    }
}

impl Portal {
    fn authorized_session(
        &self,
        session_handle: &OwnedObjectPath,
        header: &Header<'_>,
    ) -> zbus::fdo::Result<Option<Arc<SessionEntry>>> {
        let owner = sender_of(header)?;
        let sessions = self.sessions.lock().unwrap();
        Ok(sessions.get(session_handle).and_then(|entry| {
            (entry.registered.load(Ordering::Acquire) && entry.owner == owner)
                .then(|| entry.clone())
        }))
    }
}

#[cfg(test)]
#[path = "portal_tests.rs"]
mod tests;
