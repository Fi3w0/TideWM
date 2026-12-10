//! Mutter-compatible monitor/window screencast objects plus the desktop portal
//! bridge. The dedicated thread owns the blocking zbus connection while zbus's
//! executor dispatches calls; compositor state is reached only through events.
//! Area and virtual sources are intentionally unsupported.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use zbus::interface;
use zbus::message::Header;
use zbus::names::{BusName, OwnedUniqueName};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use super::dbus_session::{
    remove_abandoned_session, stop_mutter_stream, watch_disconnects, Stream,
};
use super::global_shortcuts_portal::ShortcutsPortal;
use super::global_shortcuts_session::Signals;
use super::{
    pipewire_thread, stream_rate::StreamRate, CursorMode, OutputSnapshot, ScreencastEvent,
    ScreencastSource, WindowSnapshot,
};

const MAX_SESSIONS: usize = 32;
const MAX_SESSIONS_PER_CLIENT: usize = 8;
const MAX_STREAMS_PER_SESSION: usize = 8;

/// Takes one stream slot unless the session already holds
/// `MAX_STREAMS_PER_SESSION`. A plain compare-exchange loop:
/// `AtomicUsize::fetch_update` is deprecated from Rust 1.99, and its
/// replacement `try_update` is newer than the 1.88 MSRV.
fn take_stream_slot(slots: &AtomicUsize) -> bool {
    let mut count = slots.load(Ordering::Acquire);
    while count < MAX_STREAMS_PER_SESSION {
        match slots.compare_exchange_weak(count, count + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return true,
            Err(actual) => count = actual,
        }
    }
    false
}

#[derive(Default)]
pub(super) struct SessionRegistry {
    by_owner: HashMap<OwnedUniqueName, HashSet<OwnedObjectPath>>,
}

impl SessionRegistry {
    fn reserve(&mut self, owner: OwnedUniqueName, path: OwnedObjectPath) -> bool {
        let total = self.by_owner.values().map(HashSet::len).sum::<usize>();
        let owner_sessions = self.by_owner.get(&owner).map_or(0, HashSet::len);
        if total >= MAX_SESSIONS || owner_sessions >= MAX_SESSIONS_PER_CLIENT {
            return false;
        }
        self.by_owner.entry(owner).or_default().insert(path);
        true
    }

    pub(super) fn remove(&mut self, owner: &OwnedUniqueName, path: &OwnedObjectPath) {
        let remove_owner = self.by_owner.get_mut(owner).is_some_and(|paths| {
            paths.remove(path);
            paths.is_empty()
        });
        if remove_owner {
            self.by_owner.remove(owner);
        }
    }

    pub(super) fn take_owner(&mut self, owner: &OwnedUniqueName) -> Vec<OwnedObjectPath> {
        self.by_owner
            .remove(owner)
            .map(|paths| paths.into_iter().collect())
            .unwrap_or_default()
    }
}

/// Spawns the DBus service thread. Fire-and-forget: a failure here (bus
/// unreachable, name already taken) is logged and leaves screencasting
/// unavailable, not a reason to fail compositor startup over an
/// optional, default-off feature.
pub(super) fn spawn(
    outputs: Arc<Mutex<Vec<OutputSnapshot>>>,
    windows: Arc<Mutex<HashMap<u64, WindowSnapshot>>>,
    compositor: smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
    ipc_registry: Arc<super::ipc::ScreencastRegistry>,
    shortcut_signals: Signals,
) {
    if let Err(err) = std::thread::Builder::new()
        .name("screencast-dbus".into())
        .spawn(move || run(outputs, windows, compositor, ipc_registry, shortcut_signals))
    {
        tracing::warn!(%err, "Failed to spawn screencast DBus service thread");
    }
}

fn run(
    outputs: Arc<Mutex<Vec<OutputSnapshot>>>,
    windows: Arc<Mutex<HashMap<u64, WindowSnapshot>>>,
    compositor: smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
    ipc_registry: Arc<super::ipc::ScreencastRegistry>,
    shortcut_signals: Signals,
) {
    let sessions = Arc::new(Mutex::new(SessionRegistry::default()));
    let next_id = Arc::new(AtomicU64::new(1));
    let root = Mutter {
        outputs: outputs.clone(),
        windows,
        compositor: compositor.clone(),
        next_id: next_id.clone(),
        sessions: sessions.clone(),
        ipc_registry: ipc_registry.clone(),
    };
    let (shortcuts_root, shortcut_sessions) = ShortcutsPortal::new(compositor.clone());
    let (portal_root, portal_sessions) =
        super::portal::Portal::new(outputs, compositor.clone(), next_id, ipc_registry);

    let connection = match zbus::blocking::connection::Builder::session()
        .and_then(|builder| builder.serve_at("/org/gnome/Mutter/ScreenCast", root))
        .and_then(|builder| builder.name("org.gnome.Mutter.ScreenCast"))
        .and_then(|builder| builder.serve_at("/org/freedesktop/portal/desktop", portal_root))
        .and_then(|builder| builder.serve_at("/org/freedesktop/portal/desktop", shortcuts_root))
        .and_then(|builder| builder.build())
    {
        Ok(connection) => connection,
        Err(err) => {
            tracing::warn!(%err, "Screencast DBus service failed to start");
            return;
        }
    };
    tracing::info!("Screencast DBus service registered as org.gnome.Mutter.ScreenCast");

    let async_connection = connection.inner().clone();
    let watcher_connection = async_connection.clone();
    let task = async_connection.executor().spawn(
        async move {
            if let Err(err) = watch_disconnects(&watcher_connection, sessions).await {
                tracing::warn!(%err, "Screencast DBus disconnect watcher failed");
            }
        },
        "screencast disconnect watcher",
    );
    task.detach();

    // Claim portal names separately so a collision cannot tear down the
    // Mutter interface. Both desktop-name spellings are used by portal versions.
    let portal_connection = async_connection.clone();
    let portal_task = async_connection.executor().spawn(
        async move {
            for name in [
                "org.freedesktop.impl.portal.desktop.tidewm",
                "org.freedesktop.impl.portal.desktop.TideWM",
            ] {
                match portal_connection.request_name(name).await {
                    Ok(()) => tracing::info!("Screencast portal backend registered as {name}"),
                    Err(err) => {
                        tracing::warn!(
                            %err,
                            name,
                            "Failed to claim the screencast portal backend name; Discord/OBS-style \
                             portal screen sharing will not reach TideWM (org.gnome.Mutter.ScreenCast \
                             is still available for xdg-desktop-portal-gnome setups)"
                        );
                    }
                }
            }
            if let Err(err) =
                super::portal_session::watch_disconnects(&portal_connection, portal_sessions).await
            {
                tracing::warn!(%err, "Screencast portal disconnect watcher failed");
            }
        },
        "screencast portal backend",
    );
    portal_task.detach();

    let shortcuts = (shortcut_sessions, compositor, shortcut_signals);
    super::global_shortcuts_session::serve(&connection, shortcuts);
    // Keep the registered interfaces alive; zbus dispatches on its executor.
    loop {
        std::thread::park();
    }
}

/// One counter shared by every dynamically-created `Session`/`Stream`
/// object. A single ever-increasing counter also keeps paths unique while
/// asynchronous object-server cleanup from an earlier session completes.
struct Mutter {
    outputs: Arc<Mutex<Vec<OutputSnapshot>>>,
    windows: Arc<Mutex<HashMap<u64, WindowSnapshot>>>,
    compositor: smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
    next_id: Arc<AtomicU64>,
    sessions: Arc<Mutex<SessionRegistry>>,
    ipc_registry: Arc<super::ipc::ScreencastRegistry>,
}

#[interface(name = "org.gnome.Mutter.ScreenCast")]
impl Mutter {
    // Present mainly so a real portal client never sees `UnknownProperty`
    // on a `Get` for it -- some clients read this before deciding whether
    // to proceed at all, so an absent property risks rejecting the whole
    // backend before `CreateSession` is ever tried, which is worse than
    // reporting a best-effort number. The value itself (matching recent
    // Mutter releases at the time of writing) is not cross-checked
    // against Mutter's own source -- see the module doc's honesty note.
    #[zbus(property)]
    fn version(&self) -> i32 {
        4
    }

    async fn create_session(
        &self,
        _properties: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let owner = sender_of(&header)?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let path = OwnedObjectPath::try_from(format!("/org/gnome/Mutter/ScreenCast/Session/u{id}"))
            .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;
        if !self
            .sessions
            .lock()
            .unwrap()
            .reserve(owner.clone(), path.clone())
        {
            return Err(zbus::fdo::Error::LimitsExceeded(
                "too many active screencast sessions".into(),
            ));
        }
        let proxy = match zbus::fdo::DBusProxy::new(emitter.connection()).await {
            Ok(proxy) => proxy,
            Err(err) => {
                self.sessions.lock().unwrap().remove(&owner, &path);
                return Err(zbus::fdo::Error::Failed(err.to_string()));
            }
        };
        let owner_alive = match proxy
            .name_has_owner(BusName::Unique(owner.clone().into()))
            .await
        {
            Ok(alive) => alive,
            Err(err) => {
                self.sessions.lock().unwrap().remove(&owner, &path);
                return Err(zbus::fdo::Error::Failed(err.to_string()));
            }
        };
        if !owner_alive {
            self.sessions.lock().unwrap().remove(&owner, &path);
            return Err(zbus::fdo::Error::Disconnected(
                "screencast client disconnected while creating session".into(),
            ));
        }
        let client_pid = proxy
            .get_connection_unix_process_id(BusName::Unique(owner.clone().into()))
            .await
            .ok();
        let client_app = client_pid.and_then(super::ipc::process_name_for_pid);
        let session = Session {
            outputs: self.outputs.clone(),
            windows: self.windows.clone(),
            compositor: self.compositor.clone(),
            next_id: self.next_id.clone(),
            owner: owner.clone(),
            path: path.clone(),
            registry: self.sessions.clone(),
            ipc_registry: self.ipc_registry.clone(),
            client_pid,
            client_app,
            closed: AtomicBool::new(false),
            starting: AtomicBool::new(false),
            stream_slots: AtomicUsize::new(0),
            streams: Mutex::new(Vec::new()),
        };
        if let Err(err) = emitter
            .connection()
            .object_server()
            .at(&path, session)
            .await
        {
            self.sessions.lock().unwrap().remove(&owner, &path);
            return Err(zbus::fdo::Error::Failed(err.to_string()));
        }
        if !proxy
            .name_has_owner(BusName::Unique(owner.clone().into()))
            .await
            .unwrap_or(false)
        {
            self.sessions.lock().unwrap().remove(&owner, &path);
            remove_abandoned_session(emitter.connection(), &path).await;
            return Err(zbus::fdo::Error::Disconnected(
                "screencast client disconnected while creating session".into(),
            ));
        }
        tracing::debug!(%path, "Screencast session created");
        Ok(path)
    }
}

pub(super) struct Session {
    outputs: Arc<Mutex<Vec<OutputSnapshot>>>,
    windows: Arc<Mutex<HashMap<u64, WindowSnapshot>>>,
    compositor: smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
    next_id: Arc<AtomicU64>,
    owner: OwnedUniqueName,
    path: OwnedObjectPath,
    registry: Arc<Mutex<SessionRegistry>>,
    ipc_registry: Arc<super::ipc::ScreencastRegistry>,
    client_pid: Option<u32>,
    client_app: Option<String>,
    closed: AtomicBool,
    starting: AtomicBool,
    stream_slots: AtomicUsize,
    streams: Mutex<Vec<RecordedStream>>,
}

pub(super) struct RecordedStream {
    pub(super) path: OwnedObjectPath,
    source: ScreencastSource,
    width: u32,
    height: u32,
    cursor_mode: CursorMode,
    /// Rate offered by the stream started last, for `tidectl screencasts`.
    rate: Option<StreamRate>,
    pipewire: Option<pipewire_thread::StreamHandle>,
}

impl Session {
    fn ensure_owner(&self, header: &Header<'_>) -> zbus::fdo::Result<()> {
        if sender_of(header)? == self.owner {
            Ok(())
        } else {
            Err(zbus::fdo::Error::AccessDenied(
                "screencast session belongs to another DBus client".into(),
            ))
        }
    }

    pub(super) fn close_and_take_streams(&self) -> Option<Vec<RecordedStream>> {
        if self.closed.swap(true, Ordering::AcqRel) {
            return None;
        }
        Some(self.streams.lock().unwrap().drain(..).collect())
    }

    pub(super) fn take_stream(&self, path: &OwnedObjectPath) -> (Option<RecordedStream>, bool) {
        let mut streams = self.streams.lock().unwrap();
        let removed = streams
            .iter()
            .position(|stream| &stream.path == path)
            .map(|index| streams.remove(index));
        let close_session =
            removed.is_some() && streams.is_empty() && !self.closed.swap(true, Ordering::AcqRel);
        (removed, close_session)
    }
}

#[interface(name = "org.gnome.Mutter.ScreenCast.Session")]
impl Session {
    async fn record_monitor(
        &self,
        connector: String,
        properties: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        self.ensure_owner(&header)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(zbus::fdo::Error::Failed("session is closed".into()));
        }
        let (width, height) = self
            .outputs
            .lock()
            .unwrap()
            .iter()
            .find(|output| output.name == connector)
            .map(|output| (output.width, output.height))
            .ok_or_else(|| {
                zbus::fdo::Error::InvalidArgs(format!("unknown output connector: {connector}"))
            })?;

        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        // Mutter defines 0 = hidden, 1 = embedded, 2 = metadata. A missing or
        // unknown value keeps a monitor cast's pointer visible.
        let cursor_mode = properties
            .get("cursor-mode")
            .and_then(|value| u32::try_from(value).ok())
            .and_then(CursorMode::from_mutter)
            .unwrap_or(CursorMode::Embedded);
        let path = OwnedObjectPath::try_from(format!("/org/gnome/Mutter/ScreenCast/Stream/u{id}"))
            .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;
        if !take_stream_slot(&self.stream_slots) {
            return Err(zbus::fdo::Error::LimitsExceeded(
                "too many streams in screencast session".into(),
            ));
        }
        if let Err(err) = emitter
            .connection()
            .object_server()
            .at(
                &path,
                Stream {
                    width: width as i32,
                    height: height as i32,
                    cursor_mode: cursor_mode.mutter_value(),
                },
            )
            .await
        {
            self.stream_slots.fetch_sub(1, Ordering::AcqRel);
            return Err(zbus::fdo::Error::Failed(err.to_string()));
        }
        let mut streams = self.streams.lock().unwrap();
        if self.closed.load(Ordering::Acquire) {
            drop(streams);
            self.stream_slots.fetch_sub(1, Ordering::AcqRel);
            let _ = emitter
                .connection()
                .object_server()
                .remove::<Stream, _>(&path)
                .await;
            return Err(zbus::fdo::Error::Failed("session is closed".into()));
        }
        streams.push(RecordedStream {
            path: path.clone(),
            source: ScreencastSource::Output(connector.clone()),
            width,
            height,
            cursor_mode,
            rate: None,
            pipewire: None,
        });
        drop(streams);
        tracing::debug!(%path, connector, "Screencast monitor stream created");
        Ok(path)
    }

    /// Creates a stream for TideWM's numeric foreign-toplevel id. Mutter's
    /// API uses the same `window-id` u64 property; TideWM exposes this id in
    /// its `windows` IPC response so a portal/chooser can pass it back.
    async fn record_window(
        &self,
        properties: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        self.ensure_owner(&header)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(zbus::fdo::Error::Failed("session is closed".into()));
        }
        let window_id = properties
            .get("window-id")
            .and_then(|value| u64::try_from(value).ok())
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs("missing window-id".into()))?;
        let (width, height) = self
            .windows
            .lock()
            .unwrap()
            .values()
            .find(|window| window.id == window_id)
            .map(|window| (window.width, window.height))
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs("unknown window-id".into()))?;
        let cursor_mode = properties
            .get("cursor-mode")
            .and_then(|value| u32::try_from(value).ok())
            .and_then(CursorMode::from_mutter)
            .unwrap_or(CursorMode::Hidden);
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let path = OwnedObjectPath::try_from(format!("/org/gnome/Mutter/ScreenCast/Stream/u{id}"))
            .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;
        if !take_stream_slot(&self.stream_slots) {
            return Err(zbus::fdo::Error::LimitsExceeded(
                "too many streams in screencast session".into(),
            ));
        }
        if let Err(err) = emitter
            .connection()
            .object_server()
            .at(
                &path,
                Stream {
                    width: width as i32,
                    height: height as i32,
                    cursor_mode: cursor_mode.mutter_value(),
                },
            )
            .await
        {
            self.stream_slots.fetch_sub(1, Ordering::AcqRel);
            return Err(zbus::fdo::Error::Failed(err.to_string()));
        }
        let mut streams = self.streams.lock().unwrap();
        if self.closed.load(Ordering::Acquire) {
            drop(streams);
            self.stream_slots.fetch_sub(1, Ordering::AcqRel);
            let _ = emitter
                .connection()
                .object_server()
                .remove::<Stream, _>(&path)
                .await;
            return Err(zbus::fdo::Error::Failed("session is closed".into()));
        }
        streams.push(RecordedStream {
            path: path.clone(),
            source: ScreencastSource::Window(window_id),
            width,
            height,
            cursor_mode,
            rate: None,
            pipewire: None,
        });
        tracing::debug!(%path, window_id, "Screencast window stream created");
        Ok(path)
    }

    async fn start(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        self.ensure_owner(&header)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(zbus::fdo::Error::Failed("session is closed".into()));
        }
        if self.starting.swap(true, Ordering::AcqRel) {
            return Err(zbus::fdo::Error::Failed(
                "screencast session is already starting".into(),
            ));
        }
        struct StartingGuard<'a>(&'a AtomicBool);
        impl Drop for StartingGuard<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _starting = StartingGuard(&self.starting);

        let output_sizes: HashMap<String, (u32, u32, Option<u32>)> = self
            .outputs
            .lock()
            .unwrap()
            .iter()
            .map(|output| {
                (
                    output.name.clone(),
                    (output.width, output.height, output.refresh_mhz),
                )
            })
            .collect();
        let window_sizes: HashMap<u64, (u32, u32, Option<u32>)> = self
            .windows
            .lock()
            .unwrap()
            .values()
            .map(|window| (window.id, (window.width, window.height, window.refresh_mhz)))
            .collect();
        let specifications = {
            let mut streams = self.streams.lock().unwrap();
            if streams.is_empty() {
                return Err(zbus::fdo::Error::Failed("session has no streams".into()));
            }
            for stream in streams.iter_mut() {
                if stream
                    .pipewire
                    .as_ref()
                    .is_some_and(|handle| !handle.is_alive())
                {
                    stream.pipewire.take();
                }
            }
            let mut specifications = Vec::new();
            for stream in streams
                .iter_mut()
                .filter(|stream| stream.pipewire.is_none())
            {
                let dimensions = match &stream.source {
                    ScreencastSource::Output(connector) => output_sizes.get(connector).copied(),
                    ScreencastSource::Window(id) => window_sizes.get(id).copied(),
                };
                let Some((width, height, refresh_mhz)) = dimensions else {
                    return Err(zbus::fdo::Error::Failed(
                        "capture source is no longer available".into(),
                    ));
                };
                stream.width = width;
                stream.height = height;
                stream.rate = Some(StreamRate::for_refresh(refresh_mhz));
                specifications.push((
                    stream.path.clone(),
                    stream.source.clone(),
                    width,
                    height,
                    stream.cursor_mode,
                    StreamRate::for_refresh(refresh_mhz),
                ));
            }
            specifications
        };

        let compositor = self.compositor.clone();
        let started = blocking::unblock(move || {
            std::thread::scope(|scope| {
                let jobs: Vec<_> = specifications
                    .into_iter()
                    .map(|(path, source, width, height, cursor_mode, rate)| {
                        let compositor = compositor.clone();
                        scope.spawn(move || {
                            let exit_slot = super::ipc::ExitSlot::new();
                            pipewire_thread::start(
                                source,
                                width,
                                height,
                                cursor_mode,
                                rate,
                                compositor,
                                exit_slot.clone(),
                            )
                            .map(|(handle, node_id)| (path, handle, node_id, exit_slot))
                        })
                    })
                    .collect();
                let mut additions = Vec::with_capacity(jobs.len());
                for job in jobs {
                    match job.join() {
                        Ok(Ok(addition)) => additions.push(addition),
                        Ok(Err(err)) => return Err(err),
                        Err(_) => return Err("PipeWire startup worker panicked".into()),
                    }
                }
                Ok::<_, String>(additions)
            })
        })
        .await
        .map_err(zbus::fdo::Error::Failed)?;

        if self.closed.load(Ordering::Acquire) {
            drop(started);
            return Err(zbus::fdo::Error::Failed(
                "session was stopped while starting".into(),
            ));
        }

        let additions = {
            let mut streams = self.streams.lock().unwrap();
            let mut signals = Vec::new();
            for (path, handle, node_id, exit_slot) in started {
                let Some(stream) = streams.iter_mut().find(|stream| stream.path == path) else {
                    continue;
                };
                let alive = handle.alive_flag();
                let info = super::ipc::ScreencastSessionInfo {
                    id: 0,
                    source: stream.source.clone(),
                    window_app_id: None,
                    client_pid: self.client_pid,
                    client_app: self.client_app.clone(),
                    started_at: super::ipc::now_unix_secs(),
                    width: stream.width,
                    height: stream.height,
                    fps: stream.rate.map(StreamRate::offered_fps),
                    cursor_mode: stream.cursor_mode,
                    node_id: Some(node_id),
                };
                stream.pipewire = Some(handle);
                signals.push((path, node_id, info, alive, exit_slot));
            }
            signals
        };

        for (path, node_id, info, alive, exit_slot) in additions {
            let conn = emitter.connection().clone();
            let registry = self.registry.clone();
            let owner = self.owner.clone();
            let session_path = self.path.clone();
            let stream_path = path.clone();
            self.ipc_registry.track_live_stream(
                info,
                &alive,
                &exit_slot,
                Box::new(move || {
                    let task_conn = conn.clone();
                    let task = conn.executor().spawn(
                        async move {
                            stop_mutter_stream(
                                &task_conn,
                                &registry,
                                &owner,
                                &session_path,
                                &stream_path,
                            )
                            .await;
                        },
                        "stop mutter screencast from IPC",
                    );
                    task.detach();
                }),
            );
            let stream_emitter = SignalEmitter::new(emitter.connection(), path)
                .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;
            Stream::pipe_wire_stream_added(&stream_emitter, node_id)
                .await
                .map_err(|err| zbus::fdo::Error::Failed(err.to_string()))?;
        }
        Ok(())
    }

    async fn stop(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        self.ensure_owner(&header)?;
        let Some(streams) = self.close_and_take_streams() else {
            return Ok(());
        };
        let paths: Vec<_> = streams.into_iter().map(|stream| stream.path).collect();
        let mut cleanup_errors = Vec::new();
        for path in paths {
            match SignalEmitter::new(emitter.connection(), path.clone()) {
                Ok(stream_emitter) => {
                    if let Err(err) = Stream::closed(&stream_emitter).await {
                        cleanup_errors.push(format!("could not signal {path} closed: {err}"));
                    }
                }
                Err(err) => cleanup_errors.push(format!("invalid stream path {path}: {err}")),
            }
            if let Err(err) = emitter
                .connection()
                .object_server()
                .remove::<Stream, _>(&path)
                .await
            {
                cleanup_errors.push(format!("could not remove {path}: {err}"));
            }
        }
        if let Err(err) = Self::closed(&emitter).await {
            cleanup_errors.push(format!("could not signal session closed: {err}"));
        }

        self.registry
            .lock()
            .unwrap()
            .remove(&self.owner, &self.path);
        let connection = emitter.connection().clone();
        let removal_connection = connection.clone();
        let path = self.path.clone();
        let task = connection.executor().spawn(
            async move {
                // The current method owns the Session interface's read lock.
                // Removal waits for this method to return, then drops the
                // otherwise-permanent object-server entry.
                if let Err(err) = removal_connection
                    .object_server()
                    .remove::<Session, _>(&path)
                    .await
                {
                    tracing::debug!(%path, %err, "Screencast session was already removed");
                }
            },
            "remove stopped screencast session",
        );
        task.detach();
        if cleanup_errors.is_empty() {
            Ok(())
        } else {
            Err(zbus::fdo::Error::Failed(cleanup_errors.join("; ")))
        }
    }

    #[zbus(signal)]
    pub(super) async fn closed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

fn sender_of(header: &Header<'_>) -> zbus::fdo::Result<OwnedUniqueName> {
    header
        .sender()
        .map(|name| OwnedUniqueName::from(name.to_owned()))
        .ok_or_else(|| zbus::fdo::Error::Failed("no sender on screencast DBus call".into()))
}

#[cfg(test)]
#[path = "dbus_tests.rs"]
mod tests;
