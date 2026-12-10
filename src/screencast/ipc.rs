//! Screencast session tracking and IPC query/stop/event plumbing.
//!
//! `ScreencastRegistry` is shared between the DBus/PipeWire threads and the
//! compositor main thread so `tidectl screencasts` can list active casts
//! without blocking on D-Bus, and `tidectl screencast stop <id>` can tear a
//! cast down through the same stop path a client disconnect or Close uses.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;
use smithay::reexports::calloop::channel;

use super::{FrameTarget, ScreencastEvent, ScreencastSource};
use crate::state::Tide;

#[path = "ipc_changes.rs"]
mod changes;
pub(crate) use changes::handle_session_changed;

type StopCallback = Box<dyn FnOnce() + Send + 'static>;

/// Snapshot of one active screencast stream for IPC queries and events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScreencastSessionInfo {
    pub(crate) id: u64,
    pub(crate) source: ScreencastSource,
    pub(crate) window_app_id: Option<String>,
    pub(crate) client_pid: Option<u32>,
    pub(crate) client_app: Option<String>,
    pub(crate) started_at: u64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) fps: Option<u32>,
    pub(crate) cursor_mode: super::CursorMode,
    pub(crate) node_id: Option<u32>,
}

struct ActiveEntry {
    info: ScreencastSessionInfo,
    stop: Option<StopCallback>,
    /// The stream's frame handle, through which it is retargeted.
    control: Option<FrameTarget>,
}

/// Drops its registry entry when the backing PipeWire worker exits.
pub(crate) struct SessionRegistration {
    id: u64,
    registry: Arc<ScreencastRegistry>,
}

impl SessionRegistration {
    #[cfg(test)]
    pub(crate) fn id(&self) -> u64 {
        self.id
    }
}

impl SessionRegistration {
    fn resized(&self, width: u32, height: u32) {
        self.registry.resized(self.id, width, height);
    }
}

impl Drop for SessionRegistration {
    fn drop(&mut self) {
        self.registry.unregister(self.id);
    }
}

/// Holds a stream's `SessionRegistration` so the PipeWire worker's exit hook
/// drops it as soon as the stream ends on its own, and the stream's frame
/// handle, which the registry retargets it through.
#[derive(Clone, Default)]
pub(crate) struct ExitSlot(
    Arc<Mutex<Option<SessionRegistration>>>,
    Arc<Mutex<Option<FrameTarget>>>,
);

impl ExitSlot {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Where the stream's frame handle is published by `pipewire_thread`.
    pub(crate) fn set_control(&self, control: FrameTarget) {
        *self.1.lock().unwrap() = Some(control);
    }

    pub(crate) fn arm(&self, registration: SessionRegistration) {
        let previous = self.0.lock().unwrap().replace(registration);
        drop(previous);
    }

    /// The stream renegotiated at a new size on its own (its window was
    /// resized, its output changed mode): `tidectl screencasts` shows it.
    pub(crate) fn notify_resized(&self, width: u32, height: u32) {
        if let Some(registration) = self.0.lock().unwrap().as_ref() {
            registration.resized(width, height);
        }
    }

    pub(crate) fn clear(&self) {
        // Drop outside the slot lock so `SessionRegistration::drop` never nests locks.
        let registration = self.0.lock().unwrap().take();
        drop(registration);
    }
}

/// Thread-safe registry of live screencast streams.
pub(crate) struct ScreencastRegistry {
    next_id: AtomicU64,
    entries: Mutex<BTreeMap<u64, ActiveEntry>>,
    /// How many entries capture a window, for the rule match that asks on
    /// every rule resolve whether any window is being cast.
    window_casts: AtomicUsize,
    compositor: channel::Sender<ScreencastEvent>,
}

impl ScreencastRegistry {
    pub(crate) fn new(compositor: channel::Sender<ScreencastEvent>) -> Self {
        Self {
            next_id: AtomicU64::new(1),
            entries: Mutex::new(BTreeMap::new()),
            window_casts: AtomicUsize::new(0),
            compositor,
        }
    }

    #[cfg(test)]
    pub(crate) fn register(
        self: &Arc<Self>,
        info: ScreencastSessionInfo,
        stop: StopCallback,
    ) -> SessionRegistration {
        self.register_controlled(info, stop, None)
    }

    /// `register` for a stream that can be retargeted through `control`.
    pub(crate) fn register_controlled(
        self: &Arc<Self>,
        mut info: ScreencastSessionInfo,
        stop: StopCallback,
        control: Option<FrameTarget>,
    ) -> SessionRegistration {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        info.id = id;
        if info.started_at == 0 {
            info.started_at = now_unix_secs();
        }
        let snapshot = info.clone();
        {
            let mut entries = self.entries.lock().unwrap();
            entries.insert(
                id,
                ActiveEntry {
                    info,
                    stop: Some(stop),
                    control,
                },
            );
            self.count_window_casts(&entries);
        }
        let _ = self
            .compositor
            .send(ScreencastEvent::SessionStarted(snapshot));
        SessionRegistration {
            id,
            registry: Arc::clone(self),
        }
    }

    pub(crate) fn unregister(&self, id: u64) {
        let removed = {
            let mut entries = self.entries.lock().unwrap();
            let removed = entries.remove(&id);
            self.count_window_casts(&entries);
            removed
        };
        if let Some(entry) = removed {
            let _ = self
                .compositor
                .send(ScreencastEvent::SessionStopped(entry.info));
        }
    }

    pub(crate) fn stop(&self, id: u64) -> Result<ScreencastSessionInfo, String> {
        let removed = {
            let mut entries = self.entries.lock().unwrap();
            let removed = entries.remove(&id);
            self.count_window_casts(&entries);
            removed
        };
        let Some(entry) = removed else {
            return Err(format!("unknown screencast id: {id}"));
        };
        if let Some(stop) = entry.stop {
            stop();
        }
        Ok(entry.info)
    }

    pub(crate) fn list(&self) -> Vec<ScreencastSessionInfo> {
        self.entries
            .lock()
            .unwrap()
            .values()
            .map(|entry| entry.info.clone())
            .collect()
    }

    pub(crate) fn set_window_app_id(&self, id: u64, app_id: Option<String>) {
        if let Some(entry) = self.entries.lock().unwrap().get_mut(&id) {
            entry.info.window_app_id = app_id;
        }
    }

    /// Registers a freshly started PipeWire stream and arms `exit_slot` so
    /// worker exit unregisters it without racing an early exit.
    pub(crate) fn track_live_stream(
        self: &Arc<Self>,
        info: ScreencastSessionInfo,
        alive: &std::sync::atomic::AtomicBool,
        exit_slot: &ExitSlot,
        stop: StopCallback,
    ) {
        if !alive.load(Ordering::SeqCst) {
            return;
        }
        let control = exit_slot.1.lock().unwrap().clone();
        let registration = self.register_controlled(info, stop, control);
        exit_slot.arm(registration);
        if !alive.load(Ordering::SeqCst) {
            exit_slot.clear();
        }
    }
}

pub(crate) fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// Best-effort process name from `/proc/<pid>/comm` for D-Bus callers that do
/// not supply a portal `app_id`.
pub(crate) fn process_name_for_pid(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let raw = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(128).collect())
}

pub(crate) fn normalize_client_app(app_id: &str) -> Option<String> {
    let trimmed = app_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(256).collect())
}

fn live_window_app_id(state: &Tide, window_id: u64) -> Option<String> {
    let surface = state.window_surface_by_id(window_id)?;
    state.toplevel_identity(&surface).0
}

pub(crate) fn session_json(state: &Tide, info: &ScreencastSessionInfo) -> serde_json::Value {
    let (kind, target) = match &info.source {
        ScreencastSource::Output(name) => ("output", json!({ "output": name })),
        ScreencastSource::Region { output, region } => (
            "region",
            json!({
                "output": output,
                "x": region.x,
                "y": region.y,
                "width": region.width,
                "height": region.height,
            }),
        ),
        ScreencastSource::Window(window_id) => {
            let app_id =
                live_window_app_id(state, *window_id).or_else(|| info.window_app_id.clone());
            (
                "window",
                json!({
                    "window_id": window_id,
                    "app_id": app_id,
                }),
            )
        }
    };
    json!({
        "id": info.id,
        "kind": kind,
        "target": target,
        "client": {
            "pid": info.client_pid,
            "app": info.client_app,
        },
        "started_at": info.started_at,
        "size": [info.width, info.height],
        "fps": info.fps,
        "cursor_mode": info.cursor_mode.as_str(),
        "node_id": info.node_id,
    })
}

pub(crate) fn screencasts_json(state: &Tide) -> serde_json::Value {
    let Some(screencast) = &state.screencast else {
        return json!([]);
    };
    let entries: Vec<_> = screencast
        .registry()
        .list()
        .iter()
        .map(|info| session_json(state, info))
        .collect();
    json!(entries)
}

pub(crate) fn handle_session_started(state: &mut Tide, mut info: ScreencastSessionInfo) {
    if let ScreencastSource::Window(window_id) = info.source {
        if let Some(app_id) = live_window_app_id(state, window_id) {
            info.window_app_id = Some(app_id.clone());
            if let Some(screencast) = &state.screencast {
                screencast
                    .registry()
                    .set_window_app_id(info.id, Some(app_id));
            }
        }
    }
    let data = session_json(state, &info);
    state.emit_ipc_event(crate::ipc::IpcEvent::ScreencastStarted { data });
    state.refresh_cast_target_rules(&[&info.source]);
}

pub(crate) fn handle_session_stopped(state: &mut Tide, info: ScreencastSessionInfo) {
    let data = session_json(state, &info);
    state.emit_ipc_event(crate::ipc::IpcEvent::ScreencastStopped { data });
    state.refresh_cast_target_rules(&[&info.source]);
}

impl Tide {
    /// `screencast-forget`: invalidates every restore token issued so far.
    pub(crate) fn forget_screencast_restore(&mut self) -> Result<u64, String> {
        super::restore_epoch::forget()
    }

    pub(crate) fn stop_screencast(&mut self, id: u64) -> Result<(), String> {
        let Some(screencast) = &self.screencast else {
            return Err(format!("unknown screencast id: {id}"));
        };
        let info = screencast.registry().stop(id)?;
        let data = session_json(self, &info);
        self.emit_ipc_event(crate::ipc::IpcEvent::ScreencastStopped { data });
        self.refresh_cast_target_rules(&[&info.source]);
        Ok(())
    }
}

#[cfg(test)]
#[path = "ipc_tests.rs"]
mod tests;
