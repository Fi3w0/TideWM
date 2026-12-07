//! TideWM's newline-delimited JSON control socket.
//!
//! Request-response connections read one request, write one result, and
//! close. Subscribe connections acknowledge once and then stream filtered
//! desktop events until the peer closes. Actions use the same parser and
//! dispatch path as Wave keybinds. Replies are `{"ok":true,"data":...}` or
//! `{"ok":false,"error":"..."}`; `DOCUMENTATION.md` defines the complete
//! request, event, and command surface.

use std::{
    cell::Cell,
    collections::{HashSet, VecDeque},
    io::{Read, Write},
    os::unix::fs::PermissionsExt,
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    rc::Rc,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::json;
use smithay::{
    reexports::{
        calloop::{
            generic::Generic,
            timer::{TimeoutAction, Timer},
            EventLoop, Interest, LoopHandle, Mode, PostAction, RegistrationToken,
        },
        wayland_protocols::wp::content_type::v1::server::wp_content_type_v1,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    wayland::content_type::ContentTypeSurfaceCachedState,
};

use crate::{config, state::Tide};

/// A client that never completes a request line within this many bytes
/// gets disconnected rather than growing the per-connection buffer
/// unbounded -- there's no legitimate request anywhere near this size.
pub(crate) const MAX_REQUEST_BYTES: usize = 64 * 1024;
/// The IPC request/response revision. Bumped only for an incompatible
/// change to the wire format, not when a field is added.
pub(crate) const IPC_VERSION: u32 = 1;
const MAX_CONNECTIONS: usize = 64;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) struct ConnectionLease(Arc<AtomicUsize>);

#[cfg(test)]
impl ConnectionLease {
    pub(crate) fn for_test() -> Self {
        Self(Arc::new(AtomicUsize::new(1)))
    }
}

/// What a waiting pick answers with when the click comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickKind {
    /// `pick-window`: the window under the click.
    Window,
    /// `pick-color`: the composited pixel under the click.
    Color,
}

/// A `pick-window` or `pick-color` request waiting for its click. One at a
/// time; a newer request of either kind replaces the waiting one.
pub(crate) struct WindowPick {
    pub(crate) kind: PickKind,
    pub(crate) stream: UnixStream,
    pub(crate) _connection_lease: ConnectionLease,
    pub(crate) timer: Option<RegistrationToken>,
}

impl WindowPick {
    /// Writes the one reply line, which ends the request. A client that
    /// cannot take one short line into an empty socket buffer has gone, and
    /// there is nobody to retry for.
    pub(crate) fn reply(mut self, result: Result<serde_json::Value, &str>) {
        let reply = match result {
            Ok(data) => json!({ "ok": true, "data": data }),
            Err(error) => json!({ "ok": false, "error": error }),
        };
        let mut line = serde_json::to_vec(&reply).unwrap_or_default();
        line.push(b'\n');
        let _ = self.stream.set_nonblocking(true);
        if let Err(error) = self.stream.write_all(&line) {
            tracing::debug!(%error, "pick reply not delivered");
        }
    }
}

pub(crate) const PICK_DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const PICK_MAX_TIMEOUT: Duration = Duration::from_secs(120);

/// The `windows` entry for one surface, for replies built outside this file.
pub(crate) fn window_entry(
    state: &Tide,
    window: &smithay::desktop::Window,
) -> Option<serde_json::Value> {
    window_json(state, window, state.focused_window_surface().as_ref())
}

impl Drop for ConnectionLease {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Deserialize, Debug)]
#[serde(tag = "request", rename_all = "kebab-case")]
enum Request {
    Outputs,
    Workspaces,
    Windows,
    FocusedWindow,
    FocusWindow {
        window_id: u64,
    },
    /// Zero-based indexes of the `rule { }` blocks that apply to a live
    /// window right now, in config order.
    WindowRules {
        window_id: u64,
    },
    FocusApp {
        app_id: String,
    },
    /// Resolves a notification producer without retaining notification state.
    ResolveWindow {
        window_id: Option<u64>,
        app_id: Option<String>,
        pid: Option<i32>,
    },
    ActiveMode,
    /// The output the user is working on (where keybinds land), in the same
    /// shape as one `outputs` entry.
    FocusedOutput,
    /// The output under the pointer, whatever has keyboard focus, in the
    /// same shape as one `outputs` entry. For launchers and popups that
    /// should open where the user is looking.
    PointerOutput,
    /// The pointer in global logical coordinates plus the output under it.
    /// Read-only: never moves or warps the pointer.
    CursorPosition,
    /// Every mapped layer-shell surface: namespace, layer, output.
    Layers,
    /// XKB layout group and layout names, for bars showing or switching
    /// the input language. Same shape as niri's `keyboard-layouts`:
    /// `current_idx` is a zero-based index into `names`; `codes` is
    /// TideWM's own addition, the configured `xkb_layout` split on commas.
    KeyboardLayouts,
    /// Compositor-side facts for `tidectl doctor`/`report`: version, build
    /// profile, commit, backend, uptime, engine, config path and warnings,
    /// and counts that a bug report wants without guessing from the host.
    Diagnostics,
    /// The cheap alternative to `diagnostics` for a client that only wants
    /// to know which build and IPC revision it is talking to.
    Version,
    /// Every active keybind, top-level and per-mode, for a cheat sheet.
    Binds,
    Depth,
    SetDepth {
        #[serde(flatten)]
        settings: DepthUpdate,
    },
    /// A point-in-time performance snapshot for `tidectl perf`: the
    /// compositor's own PSS/RSS/CPU-time/threads read from `/proc/self`
    /// and `getrusage` (so they're always about the right process, unlike
    /// a CLI that has to find the pid), plus the render/runtime
    /// self-statistics only a running compositor knows -- per-output
    /// refresh/scale/transform, whether anything is animating, and the
    /// water/wallpaper toggles that drive most of the cost. The CLI takes
    /// two snapshots across a window and derives CPU% from the delta.
    Perf,
    EbbStats,
    /// Answers with the window under the next left click. The reply waits
    /// for that click, Escape, another button or the timeout.
    PickWindow {
        timeout_ms: Option<u64>,
    },
    /// Answers with the composited pixel under the next left click, read at
    /// the output's real scale. Same wait and cancel rules as `PickWindow`,
    /// except that cancelling or timing out answers null.
    PickColor {
        timeout_ms: Option<u64>,
    },
    EbbRun {
        #[serde(default)]
        deep: bool,
    },
    Action {
        action: String,
    },
    Batch {
        actions: Vec<String>,
    },
    /// Evaluate a Wave expression on the compositor's session Lua and
    /// return the value as JSON: `{"request": "eval", "expression":
    /// "theme.primary"}`. Config globals and section tables are visible,
    /// and the `tide` table is refreshed before evaluation.
    Eval {
        expression: String,
    },
    /// Long-lived subscribe mode -- see the module docs. `events: None`
    /// means "all event kinds"; an explicit list filters server-side so a
    /// bar that only cares about workspace changes doesn't pay for
    /// per-window snapshot serialization at all.
    Subscribe {
        events: Option<Vec<EventKind>>,
    },
}

const MAX_BATCH_ACTIONS: usize = 128;

/// A validated, atomic live override; never writes the user's config.
#[derive(Deserialize, Debug, Default)]
pub(crate) struct DepthUpdate {
    enabled: Option<bool>,
    #[serde(alias = "after_ms")]
    sink_after_ms: Option<u32>,
    wake: Option<config::DepthWake>,
    look: Option<config::DepthLook>,
    color: Option<String>,
    #[serde(alias = "image")]
    background: Option<String>,
    #[serde(alias = "fit")]
    background_fit: Option<config::DepthBackgroundFit>,
}

impl DepthUpdate {
    fn apply(
        self,
        current: &config::DepthConfig,
        base: &std::path::Path,
    ) -> Result<config::DepthConfig, String> {
        if self.sink_after_ms.is_some_and(|v| v > 86_400_000) {
            return Err("depth after must be within one day".into());
        }
        let color = match self.color.as_deref().map(config::DepthConfig::parse_color) {
            Some(None) => return Err("depth color must be a hex color or none".into()),
            Some(Some(color)) => Some(color),
            None => None,
        };
        let mut next = current.clone();
        if let Some(v) = self.enabled {
            next.enabled = v;
        }
        if let Some(v) = self.sink_after_ms {
            next.sink_after_ms = v;
        }
        if let Some(v) = self.wake {
            next.wake = v;
        }
        if let Some(v) = self.look {
            next.look = Some(v);
        }
        if let Some(v) = color {
            next.color = v;
        }
        if let Some(v) = self.background {
            next.background = if v.is_empty() || v == "none" {
                None
            } else {
                Some(crate::waves::resolve_include_path(base, &v))
            };
        }
        if let Some(v) = self.background_fit {
            next.background_fit = v;
        }
        Ok(next)
    }
}

/// Subscriber-selected event channel. Matches the `events` array of a
/// `subscribe` request: a subscriber with `filter.is_empty()` receives
/// every event kind, otherwise only those listed.
#[derive(Deserialize, Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum EventKind {
    /// `window-opened`, `window-closed`, `window-changed`.
    Window,
    /// `workspace-changed`.
    Workspace,
    /// `focus-changed`.
    Focus,
    /// `urgent-changed`.
    Urgent,
    /// `depth-changed`.
    Depth,
    /// `config-reloaded`.
    Config,
    /// `layout-changed`.
    Layout,
    /// `output-changed`: a monitor appeared, disappeared, or changed mode,
    /// scale, position or transform.
    Output,
    /// `mode-changed`: a `mode <name> { }` keybind table was entered or left.
    Mode,
    /// `engine-changed`: the spatial engine switched.
    Engine,
    /// `scroll-changed`: a Scroll strip's position or columns changed.
    Scroll,
    Ebb,
    /// `system-bell`: a client rang the system bell.
    Bell,
}

impl EventKind {
    const ALL: [EventKind; 13] = [
        EventKind::Window,
        EventKind::Workspace,
        EventKind::Focus,
        EventKind::Urgent,
        EventKind::Depth,
        EventKind::Config,
        EventKind::Layout,
        EventKind::Output,
        EventKind::Mode,
        EventKind::Engine,
        EventKind::Scroll,
        EventKind::Ebb,
        EventKind::Bell,
    ];

    /// Lowercase kebab string used in the ack and in the `events` array of
    /// a subscribe request. Kept in one place so the ack in
    /// `register_subscriber` and the test's idea of the wire format can't
    /// drift apart.
    fn wire_name(self) -> &'static str {
        match self {
            EventKind::Window => "window",
            EventKind::Workspace => "workspace",
            EventKind::Focus => "focus",
            EventKind::Urgent => "urgent",
            EventKind::Depth => "depth",
            EventKind::Config => "config",
            EventKind::Layout => "layout",
            EventKind::Output => "output",
            EventKind::Mode => "mode",
            EventKind::Engine => "engine",
            EventKind::Scroll => "scroll",
            EventKind::Ebb => "ebb",
            EventKind::Bell => "bell",
        }
    }
}

/// Subscriber-side delivery decision: an empty filter means "subscribe to
/// everything", otherwise the event's top-level kind must be in the set.
/// Extracted to a free function so the filter rule has a unit test without
/// having to spin up a Tide.
pub(crate) fn event_matches(filter: &HashSet<EventKind>, event: &IpcEvent) -> bool {
    filter.is_empty() || filter.contains(&event.kind())
}

/// One state change broadcast to matching subscribers. Constructed at the
/// call site where the change actually happens (`state.rs`/`xdg_shell.rs`)
/// and handed to `Tide::emit_ipc_event`, which snapshots the relevant
/// window/workspace data and writes a JSON line per matching subscriber.
///
/// The `WlSurface`-carrying variants are intentionally surface-driven
/// rather than pre-snapshotting the JSON at the call site: the snapshot
/// helpers in this file need `&Tide` (to look up the `Window` from the
/// surface, plus focused/pinned/etc. flags), and the call site already
/// holds `&mut Tide`. Carrying the surface into `emit_ipc_event` and
/// letting it do the single shared-borrow snapshot avoids a clumsy
/// split borrow at every call site.
pub(crate) enum IpcEvent {
    WindowOpened {
        surface: WlSurface,
    },
    /// Identity captured at the call site *before* the per-window tracking
    /// maps are drained -- by the time the close event fires, the window
    /// has already been detached from `space` and its foreign-toplevel /
    /// identity entries have been cleaned up, so the snapshot helpers
    /// can't read them after the fact.
    WindowClosed {
        window_id: Option<u64>,
        app_id: Option<String>,
        title: Option<String>,
    },
    WindowChanged {
        surface: WlSurface,
    },
    WorkspaceChanged {
        output: String,
        from: u32,
        to: u32,
    },
    FocusChanged {
        surface: Option<WlSurface>,
    },
    UrgentChanged {
        surface: WlSurface,
        urgent: bool,
    },
    DepthChanged {
        surface: WlSurface,
        tier: u8,
    },
    EbbWarning {
        warning: crate::ebb::Warning,
    },
    /// The system is short of memory; listeners may drop their own caches.
    EbbPressure {
        source: String,
        system_available_bytes: Option<u64>,
        pressure_some_avg10: Option<f64>,
    },
    DepthSettingsChanged,
    DepthBackgroundChanged,
    ConfigReloaded,
    /// The active XKB layout group or the layout list changed. Carries the
    /// snapshot directly because it is read under the keyboard lock, where
    /// `to_json_line`'s shared `&Tide` cannot call `with_xkb_state`.
    LayoutChanged {
        group: u32,
        names: Vec<String>,
        codes: Vec<String>,
    },
    /// `change` is `added`, `removed` or `changed`.
    OutputChanged {
        output: String,
        change: &'static str,
    },
    ModeChanged {
        mode: Option<String>,
    },
    EngineChanged {
        from: &'static str,
        to: &'static str,
    },
    ScrollChanged {
        output: String,
    },
    /// A client rang the system bell (`xdg_system_bell_v1`). The surface is
    /// the one that asked, if it named one; TideWM itself draws and plays
    /// nothing, the shell decides what a bell means.
    SystemBell {
        surface: Option<WlSurface>,
    },
}

impl IpcEvent {
    /// Top-level channel name (`window`, `workspace`, ...) used to filter
    /// against a subscriber's `EventKind` set. The fine-grained event
    /// string (`window-opened` etc.) is chosen later in `event_name`.
    pub(crate) fn kind(&self) -> EventKind {
        match self {
            IpcEvent::WindowOpened { .. }
            | IpcEvent::WindowClosed { .. }
            | IpcEvent::WindowChanged { .. } => EventKind::Window,
            IpcEvent::WorkspaceChanged { .. } => EventKind::Workspace,
            IpcEvent::FocusChanged { .. } => EventKind::Focus,
            IpcEvent::UrgentChanged { .. } => EventKind::Urgent,
            IpcEvent::DepthChanged { .. }
            | IpcEvent::DepthSettingsChanged
            | IpcEvent::DepthBackgroundChanged => EventKind::Depth,
            IpcEvent::EbbWarning { .. } | IpcEvent::EbbPressure { .. } => EventKind::Ebb,
            IpcEvent::ConfigReloaded => EventKind::Config,
            IpcEvent::LayoutChanged { .. } => EventKind::Layout,
            IpcEvent::OutputChanged { .. } => EventKind::Output,
            IpcEvent::ModeChanged { .. } => EventKind::Mode,
            IpcEvent::EngineChanged { .. } => EventKind::Engine,
            IpcEvent::ScrollChanged { .. } => EventKind::Scroll,
            IpcEvent::SystemBell { .. } => EventKind::Bell,
        }
    }

    /// Fine-grained event string for the JSON `event` field. One per
    /// variant so a widget can route on the specific change without
    /// re-deriving it from the payload shape. Also the name Wave `on`
    /// handlers register under.
    pub(crate) fn event_name(&self) -> &'static str {
        match self {
            IpcEvent::WindowOpened { .. } => "window-opened",
            IpcEvent::WindowClosed { .. } => "window-closed",
            IpcEvent::WindowChanged { .. } => "window-changed",
            IpcEvent::WorkspaceChanged { .. } => "workspace-changed",
            IpcEvent::FocusChanged { .. } => "focus-changed",
            IpcEvent::UrgentChanged { .. } => "urgent-changed",
            IpcEvent::DepthChanged { .. } => "depth-changed",
            IpcEvent::DepthSettingsChanged => "depth-settings-changed",
            IpcEvent::DepthBackgroundChanged => "depth-background-changed",
            IpcEvent::EbbWarning { .. } => "ebb-warning",
            IpcEvent::EbbPressure { .. } => "ebb-pressure",
            IpcEvent::ConfigReloaded => "config-reloaded",
            IpcEvent::LayoutChanged { .. } => "layout-changed",
            IpcEvent::OutputChanged { .. } => "output-changed",
            IpcEvent::ModeChanged { .. } => "mode-changed",
            IpcEvent::EngineChanged { .. } => "engine-changed",
            IpcEvent::ScrollChanged { .. } => "scroll-changed",
            IpcEvent::SystemBell { .. } => "system-bell",
        }
    }

    /// Build the complete JSON line for this event (including the trailing
    /// newline) using `state` for any window/workspace snapshotting.
    pub(crate) fn to_json_line(&self, state: &Tide) -> Vec<u8> {
        let data: serde_json::Value = match self {
            IpcEvent::WindowOpened { surface } | IpcEvent::WindowChanged { surface } => {
                snapshot_window(state, surface).unwrap_or(serde_json::Value::Null)
            }
            IpcEvent::WindowClosed {
                window_id,
                app_id,
                title,
            } => json!({
                "window_id": window_id,
                "app_id": app_id,
                "title": title,
            }),
            IpcEvent::WorkspaceChanged { output, from, to } => json!({
                "output": output,
                "from": from,
                "to": to,
            }),
            IpcEvent::FocusChanged { surface } => match surface {
                Some(surface) => snapshot_window(state, surface).unwrap_or(serde_json::Value::Null),
                None => serde_json::Value::Null,
            },
            IpcEvent::UrgentChanged { surface, urgent } => {
                let mut snap = snapshot_window(state, surface).unwrap_or_else(|| {
                    // Window already unmapped by the time the urgent-clear
                    // fires (closed without losing focus first) -- emit a
                    // minimal identity so the widget can still match on
                    // window_id if it has one in flight.
                    json!({ "window_id": state.foreign_toplevel_numeric_ids.get(surface).copied() })
                });
                if let serde_json::Value::Object(ref mut map) = snap {
                    map.insert("urgent".into(), json!(urgent));
                }
                snap
            }
            IpcEvent::DepthChanged { surface, tier } => {
                let mut snap = snapshot_window(state, surface).unwrap_or_else(|| {
                    json!({ "window_id": state.foreign_toplevel_numeric_ids.get(surface).copied() })
                });
                if let serde_json::Value::Object(ref mut map) = snap {
                    map.insert("tier".into(), json!(tier));
                }
                snap
            }
            IpcEvent::LayoutChanged {
                group,
                names,
                codes,
            } => json!({
                "current_idx": group,
                "names": names,
                "codes": codes,
            }),
            IpcEvent::OutputChanged { output, change } => json!({
                "output": output,
                "change": change,
                "info": output_json(state, output),
            }),
            IpcEvent::ModeChanged { mode } => json!({ "mode": mode }),
            IpcEvent::EngineChanged { from, to } => json!({ "from": from, "to": to }),
            IpcEvent::ScrollChanged { output } => scroll_json(state, output),
            IpcEvent::SystemBell { surface } => surface
                .as_ref()
                .and_then(|surface| snapshot_window(state, surface))
                .unwrap_or(serde_json::Value::Null),
            IpcEvent::DepthSettingsChanged | IpcEvent::DepthBackgroundChanged => depth_json(state),
            IpcEvent::EbbWarning { warning } => json!(warning),
            IpcEvent::EbbPressure {
                source,
                system_available_bytes,
                pressure_some_avg10,
            } => json!({
                "source": source,
                "system_available_bytes": system_available_bytes,
                "pressure_some_avg10": pressure_some_avg10,
            }),
            IpcEvent::ConfigReloaded => serde_json::Value::Null,
        };
        let mut line = serde_json::to_vec(&json!({ "event": self.event_name(), "data": data }))
            .unwrap_or_else(|_| b"{\"event\":\"error\",\"data\":null}\n".to_vec());
        line.push(b'\n');
        line
    }
}

/// Window snapshot shared by `WindowOpened`/`WindowChanged`/`FocusChanged`/
/// `UrgentChanged`/`DepthChanged`. Returns `None` if the surface is no
/// longer mapped (race: closed between the emit call and the snapshot) --
/// callers each have a sensible fallback for that case.
fn snapshot_window(state: &Tide, surface: &WlSurface) -> Option<serde_json::Value> {
    let focused = state.focused_window_surface();
    let window = state.mapped_toplevel_window(surface)?;
    window_json(state, &window, focused.as_ref())
}

/// A long-lived subscribe connection. One per `subscribe` request, stored
/// in `Tide::ipc.subscribers` keyed by a process-unique `usize` id.
pub(crate) struct IpcSubscriber {
    /// Keeps this long-lived connection included in `MAX_CONNECTIONS`.
    /// The request-side lease is transferred here when a subscribe request
    /// is converted, then released automatically when the subscriber drops.
    _connection_lease: ConnectionLease,
    /// Write handle. Distinct FD from `read_source`'s owned stream (both
    /// are `dup()`s of the original socket), so a write here doesn't
    /// disturb calloop's read-side readiness tracking.
    pub(crate) stream: UnixStream,
    /// Empty means "subscribe to all". Otherwise only `EventKind`s in
    /// this set are delivered, filtered server-side.
    pub(crate) filter: HashSet<EventKind>,
    /// Bytes queued but not yet accepted by the kernel (write returned
    /// short or `WouldBlock`). Drained opportunistically by both
    /// `emit_ipc_event` (inline attempt immediately after queueing) and
    /// the periodic `flush_ipc_subscribers` timer.
    pub(crate) pending: VecDeque<u8>,
    /// The calloop source token for the read-side EOF watcher. Stored so
    /// `remove_ipc_subscriber` (which can fire from `emit_ipc_event`'s
    /// slow-subscriber path, not from the read callback itself) can
    /// retire the source via `loop_handle.remove`. `None` only between
    /// insert and token-patch in `register_subscriber`.
    pub(crate) read_token: Option<RegistrationToken>,
}

/// Per-subscriber cap on accumulated unwritten bytes. A subscriber that
/// can't keep up with this stream of small JSON lines (no `read()` in
/// roughly the time it takes to fill a quarter-meg of events) is
/// unconditionally dropped -- bounded memory matters more than best-effort
/// delivery to a wedged client, see AGENT.md's RAM constraint.
pub(crate) const SUBSCRIBER_PENDING_CAP: usize = 256 * 1024;

/// Retry flush interval. Matches the frame budget (60Hz) so a bar
/// widget reacting to a workspace switch lands its update in the same
/// frame the user sees the new workspace. Fast subscribers (the common
/// case) are already drained inline by `emit_ipc_event`; the one-shot timer
/// is armed only when a subscriber's kernel write buffer was full.
pub(crate) const FLUSH_INTERVAL: Duration = Duration::from_millis(16);

impl IpcSubscriber {
    /// Non-blocking write of as much of `pending` as the kernel will take.
    /// Returns `true` if the connection looks healthy afterwards (either
    /// fully drained, or partial progress without error), `false` if the
    /// peer has closed -- in which case the caller should retire the
    /// subscriber entirely.
    pub(crate) fn try_flush(&mut self) -> bool {
        while !self.pending.is_empty() {
            match self.stream.write(self.pending.as_slices().0) {
                Ok(0) => return false,
                Ok(n) => {
                    self.pending.drain(..n);
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => return true,
                // EPIPE / ECONNRESET / etc. -- peer is gone.
                Err(_) => return false,
            }
        }
        true
    }
}

/// Unlinks its socket file on drop. Keep the returned guard alive for the
/// process lifetime; dropping it early tears down the control interface
/// while TideWM keeps running.
pub struct SocketGuard(PathBuf);

impl Drop for SocketGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Binds `$XDG_RUNTIME_DIR/tidewm-<pid>.sock` -- PID-scoped so a nested dev
/// session and a real hardware session (both genuinely happen at once, see
/// the git history on this file) never collide on the same socket path --
/// and registers it with the event loop. Exports `TIDEWM_SOCKET` so
/// spawned children (bar scripts, a future CLI) can find it without
/// hardcoding the path.
pub fn init(event_loop: &mut EventLoop<Tide>) -> std::io::Result<SocketGuard> {
    let loop_handle = event_loop.handle();
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    let path = runtime_dir.join(format!("tidewm-{}.sock", std::process::id()));
    // Defensive only: the PID-scoped path means a stale file here would
    // require a PID to wrap around and land on a process that also crashed
    // without cleanup -- essentially never, but removing first is free.
    let _ = std::fs::remove_file(&path);

    let listener = UnixListener::bind(&path)?;
    if let Err(err) = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)) {
        let _ = std::fs::remove_file(&path);
        return Err(err);
    }
    listener.set_nonblocking(true)?;

    let accept_handle = loop_handle.clone();
    let active_connections = Arc::new(AtomicUsize::new(0));
    let accept_connections = active_connections.clone();
    let mut limit_warning = DroppedClientWarning::default();
    loop_handle
        .insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            move |_readiness, listener, _state: &mut Tide| {
                // Level-triggered: a second pending connection left
                // unaccepted here just fires again next iteration, so a
                // single accept() per wakeup is enough, no drain loop.
                match listener.accept() {
                    Ok((stream, _addr)) => {
                        if accept_connections.load(Ordering::Acquire) >= MAX_CONNECTIONS {
                            if let Some(dropped) = limit_warning.note(Instant::now()) {
                                tracing::warn!(
                                    limit = MAX_CONNECTIONS,
                                    dropped,
                                    "IPC connection limit reached; dropping clients"
                                );
                            }
                            return Ok(PostAction::Continue);
                        }
                        if let Err(err) = stream.set_nonblocking(true) {
                            tracing::warn!(%err, "Failed to set IPC connection non-blocking; dropping it");
                        } else {
                            register_connection(&accept_handle, stream, accept_connections.clone());
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(err) => tracing::warn!(%err, "Failed to accept IPC connection"),
                }
                // Never propagate an Err here: that would tear down the
                // whole calloop dispatch (and with it, the compositor)
                // over a single bad IPC accept.
                Ok(PostAction::Continue)
            },
        )
        .map_err(|err| std::io::Error::other(err.to_string()))?;

    // Periodic subscriber flush is *not* started here. The fast path
    // (write buffer not full at emit time) is already handled inline
    // inside `emit_ipc_event`/`register_subscriber`'s ack; those are also
    // where the retry timer gets armed on demand via
    // `Tide::arm_ipc_flush_timer`, only when a subscriber's write
    // genuinely didn't fully drain. This timer used to re-arm itself
    // unconditionally forever once started, waking every frame interval
    // even with zero subscribers connected -- the common case for most
    // of a session.
    // Children only: helper threads already run here, so the process
    // environment is left alone (see `session_env`).
    crate::session_env::set_runtime("TIDEWM_SOCKET", &path);
    tracing::info!(path = %path.display(), "IPC socket listening");
    Ok(SocketGuard(path))
}

fn register_connection(
    loop_handle: &LoopHandle<Tide>,
    stream: UnixStream,
    active_connections: Arc<AtomicUsize>,
) {
    let mut buf = Vec::new();
    active_connections.fetch_add(1, Ordering::AcqRel);
    let mut lease = Some(ConnectionLease(active_connections.clone()));
    let timeout_token = Rc::new(Cell::new(None));
    let source_token = Rc::new(Cell::new(None));
    let timeout_for_connection = timeout_token.clone();
    let source_for_connection = source_token.clone();
    let connection_handle = loop_handle.clone();
    let response_connections = active_connections.clone();
    let result = loop_handle.insert_source(
        Generic::new(stream, Interest::READ, Mode::Level),
        move |_readiness, stream, state: &mut Tide| {
            macro_rules! finish {
                () => {{
                    if let Some(token) = timeout_for_connection.take() {
                        connection_handle.remove(token);
                    }
                    source_for_connection.set(None);
                    return Ok(PostAction::Remove);
                }};
            }
            let mut chunk = [0u8; 4096];
            loop {
                let mut reader: &UnixStream = stream;
                let eof = match reader.read(&mut chunk) {
                    // EOF ends the last line: a client that closes its write
                    // side without a trailing newline still gets a reply (an
                    // `invalid request` error when the JSON is truncated).
                    Ok(0) if buf.is_empty() => finish!(),
                    Ok(0) => {
                        buf.push(b'\n');
                        true
                    }
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.len() > MAX_REQUEST_BYTES {
                            tracing::warn!("IPC request exceeded size cap; dropping connection");
                            finish!();
                        }
                        false
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        return Ok(PostAction::Continue);
                    }
                    Err(err) => {
                        tracing::warn!(%err, "IPC connection read error");
                        finish!();
                    }
                };
                if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
                    let line = buf[..pos].to_vec();
                    // Subscribe takes a different lifecycle than the
                    // one-line-in/one-line-out requests: the connection
                    // stays open and gets converted into a long-lived
                    // subscriber. Detected here, before
                    // `response_payload` runs, so a Subscribe doesn't
                    // get formatted into the standard ok/error
                    // envelope (its ack is written by
                    // `register_subscriber` directly through the new
                    // subscriber's own pending buffer).
                    match serde_json::from_slice::<Request>(&line) {
                        Ok(Request::Subscribe { events }) => {
                            let filter = events.unwrap_or_default().into_iter().collect();
                            // This callback is removed immediately
                            // afterwards, so transfer its existing
                            // connection slot to the long-lived
                            // subscriber instead of dropping it.
                            let subscriber_lease = lease
                                .take()
                                .expect("IPC request lease must exist until conversion");
                            register_subscriber(
                                &connection_handle,
                                stream,
                                filter,
                                subscriber_lease,
                                state,
                            );
                            finish!();
                        }
                        Ok(
                            request @ (Request::PickWindow { timeout_ms }
                            | Request::PickColor { timeout_ms }),
                        ) => {
                            let kind = match request {
                                Request::PickColor { .. } => PickKind::Color,
                                _ => PickKind::Window,
                            };
                            let pick_lease = lease
                                .take()
                                .expect("IPC request lease must exist until conversion");
                            match stream.try_clone() {
                                Ok(stream) => state.begin_pick(
                                    kind,
                                    stream,
                                    pick_lease,
                                    timeout_ms.map(Duration::from_millis),
                                ),
                                Err(err) => {
                                    tracing::warn!(%err, "Failed to clone IPC pick stream")
                                }
                            }
                            finish!();
                        }
                        _ => {
                            let payload = response_payload(&line, state);
                            match stream.try_clone() {
                                Ok(stream) => register_response(
                                    &connection_handle,
                                    stream,
                                    payload,
                                    response_connections.clone(),
                                ),
                                Err(err) => {
                                    tracing::warn!(%err, "Failed to clone IPC response stream")
                                }
                            }
                            finish!();
                        }
                    }
                } else if eof {
                    finish!();
                }
            }
        },
    );
    let token = match result {
        Ok(token) => token,
        Err(err) => {
            tracing::warn!(%err, "Failed to register IPC connection");
            return;
        }
    };
    source_token.set(Some(token));

    let timeout_handle = loop_handle.clone();
    let timeout_for_timer = timeout_token.clone();
    let source_for_timer = source_token.clone();
    match loop_handle.insert_source(
        Timer::from_duration(REQUEST_TIMEOUT),
        move |_, _, _state| {
            timeout_for_timer.set(None);
            if let Some(token) = source_for_timer.take() {
                timeout_handle.remove(token);
            }
            TimeoutAction::Drop
        },
    ) {
        Ok(token) => timeout_token.set(Some(token)),
        Err(err) => {
            tracing::warn!(%err, "Failed to register IPC request timeout; dropping connection");
            if let Some(token) = source_token.take() {
                loop_handle.remove(token);
            }
        }
    }
}

/// Converts an incoming `subscribe` request's connection into a long-lived
/// subscriber. Called from inside `register_connection`'s read callback,
/// right before that source retires via `PostAction::Remove` -- the
/// connection's request-response phase is over, and the subscribe phase
/// takes over with its own read-side EOF watcher on a cloned FD.
///
/// The original stream is owned by calloop's retiring source and will be
/// closed when that source drops. We `try_clone()` twice: once for our
/// write side and once for a new calloop READ source whose only job is to
/// detect peer-side close (so a widget that disconnects is reaped even if
/// no events would otherwise probe the connection).
fn register_subscriber(
    loop_handle: &LoopHandle<Tide>,
    stream: &UnixStream,
    filter: HashSet<EventKind>,
    connection_lease: ConnectionLease,
    state: &mut Tide,
) {
    let write_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(err) => {
            tracing::warn!(%err, "Failed to clone IPC subscriber write stream");
            return;
        }
    };
    let eof_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(err) => {
            tracing::warn!(%err, "Failed to clone IPC subscriber EOF stream");
            return;
        }
    };

    let id = state.ipc.next_subscriber_id;
    state.ipc.next_subscriber_id += 1;

    state.ipc.subscribers.insert(
        id,
        IpcSubscriber {
            _connection_lease: connection_lease,
            stream: write_stream,
            filter: filter.clone(),
            pending: VecDeque::new(),
            read_token: None,
        },
    );

    // The ack echoes back the resolved event set: the full menu when the
    // subscriber asked for "all", the actual filter otherwise -- so a
    // widget can tell at handshake time which events it will in fact
    // receive, including a typo'd filter rejecting nothing silently.
    let resolved_events: Vec<&'static str> = if filter.is_empty() {
        EventKind::ALL.iter().map(|k| k.wire_name()).collect()
    } else {
        filter.iter().map(|k| k.wire_name()).collect()
    };
    let ack_line = serde_json::to_vec(&json!({
        "ok": true,
        "data": {
            "subscription_id": id,
            "events": resolved_events,
        }
    }))
    .unwrap_or_else(|_| br#"{"ok":true,"data":{"subscription_id":0,"events":[]}}"#.to_vec());
    if let Some(sub) = state.ipc.subscribers.get_mut(&id) {
        sub.pending.extend(ack_line);
        sub.pending.push_back(b'\n');
        // Best-effort inline flush. The periodic `flush_ipc_subscribers`
        // timer is the retry path if the kernel buffer was full.
        sub.try_flush();
    }
    state.arm_ipc_flush_timer();

    // EOF watcher on the cloned read side. Any data the client sends after
    // the initial subscribe request is silently drained -- the protocol is
    // strictly subscribe-then-receive, no second request. EOF or read
    // error tears down the subscriber.
    let result = loop_handle.insert_source(
        Generic::new(eof_stream, Interest::READ, Mode::Level),
        move |_readiness, stream, state: &mut Tide| {
            let mut buf = [0u8; 64];
            let mut reader: &UnixStream = stream;
            match reader.read(&mut buf) {
                Ok(0) => {
                    // Clean client-side close.
                    state.ipc.subscribers.remove(&id);
                    Ok(PostAction::Remove)
                }
                Ok(_) => {
                    // Stray bytes post-subscribe -- drain and ignore, the
                    // subscription is the only valid request on this
                    // connection.
                    Ok(PostAction::Continue)
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    Ok(PostAction::Continue)
                }
                Err(err) => {
                    tracing::warn!(%err, "IPC subscriber read error; dropping");
                    state.ipc.subscribers.remove(&id);
                    Ok(PostAction::Remove)
                }
            }
        },
    );
    let token = match result {
        Ok(token) => token,
        Err(err) => {
            tracing::warn!(%err, "Failed to register IPC subscriber EOF source; dropping subscriber");
            state.ipc.subscribers.remove(&id);
            return;
        }
    };
    // Patch the registration token so a later slow-subscriber drop from
    // `emit_ipc_event`/`flush_ipc_subscribers` can retire this source via
    // `loop_handle.remove`. Without it, a wedged subscriber's read source
    // would leak until the next EOF, which may never come.
    if let Some(sub) = state.ipc.subscribers.get_mut(&id) {
        sub.read_token = Some(token);
    }
}

fn register_response(
    loop_handle: &LoopHandle<Tide>,
    stream: UnixStream,
    payload: Vec<u8>,
    active_connections: Arc<AtomicUsize>,
) {
    let mut written = 0;
    active_connections.fetch_add(1, Ordering::AcqRel);
    let lease = ConnectionLease(active_connections);
    let timeout_token = Rc::new(Cell::new(None));
    let source_token = Rc::new(Cell::new(None));
    let timeout_for_response = timeout_token.clone();
    let source_for_response = source_token.clone();
    let response_handle = loop_handle.clone();
    let result = loop_handle.insert_source(
        Generic::new(stream, Interest::WRITE, Mode::Level),
        move |_readiness, stream, _state: &mut Tide| {
            let _keep_lease_alive = &lease;
            loop {
                let mut writer: &UnixStream = stream;
                match writer.write(&payload[written..]) {
                    Ok(0) => {
                        tracing::warn!("IPC client closed before response completed");
                        break;
                    }
                    Ok(count) => {
                        written += count;
                        if written == payload.len() {
                            break;
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        return Ok(PostAction::Continue);
                    }
                    Err(err) => {
                        tracing::warn!(%err, "Failed to write IPC response");
                        break;
                    }
                }
            }
            if let Some(token) = timeout_for_response.take() {
                response_handle.remove(token);
            }
            source_for_response.set(None);
            Ok(PostAction::Remove)
        },
    );
    let token = match result {
        Ok(token) => token,
        Err(err) => {
            tracing::warn!(%err, "Failed to register IPC response writer");
            return;
        }
    };
    source_token.set(Some(token));

    let timeout_handle = loop_handle.clone();
    let timeout_for_timer = timeout_token.clone();
    let source_for_timer = source_token.clone();
    match loop_handle.insert_source(
        Timer::from_duration(REQUEST_TIMEOUT),
        move |_, _, _state| {
            timeout_for_timer.set(None);
            if let Some(token) = source_for_timer.take() {
                timeout_handle.remove(token);
            }
            TimeoutAction::Drop
        },
    ) {
        Ok(token) => timeout_token.set(Some(token)),
        Err(err) => {
            tracing::warn!(%err, "Failed to register IPC response timeout; dropping response");
            if let Some(token) = source_token.take() {
                loop_handle.remove(token);
            }
        }
    }
}

fn response_payload(line: &[u8], state: &mut Tide) -> Vec<u8> {
    let response = match serde_json::from_slice::<Request>(line) {
        Ok(request) => handle_request(state, request),
        Err(err) => json!({ "ok": false, "error": format!("invalid request: {err}") }),
    };
    let mut payload = serde_json::to_vec(&response)
        .unwrap_or_else(|_| br#"{"ok":false,"error":"internal error"}"#.to_vec());
    payload.push(b'\n');
    payload
}

/// One request line answered exactly as a socket client would see it, for
/// state-level tests that have no socket.
#[cfg(test)]
pub(crate) fn test_response(state: &mut Tide, line: &str) -> serde_json::Value {
    serde_json::from_slice(&response_payload(line.as_bytes(), state)).unwrap()
}

fn handle_request(state: &mut Tide, request: Request) -> serde_json::Value {
    match request {
        Request::Outputs => json!({ "ok": true, "data": outputs_json(state) }),
        Request::Workspaces => json!({ "ok": true, "data": workspaces_json(state) }),
        Request::Windows => json!({ "ok": true, "data": windows_json(state) }),
        Request::FocusedWindow => json!({ "ok": true, "data": focused_window_json(state) }),
        Request::FocusWindow { window_id } => {
            activate_window_response(state, state.window_surface_by_id(window_id))
        }
        Request::WindowRules { window_id } => match state.window_surface_by_id(window_id) {
            Some(surface) => {
                let matched = state.matching_rule_indexes(&surface);
                let total = state.config.window_rules.len();
                json!({
                    "ok": true,
                    "data": {"window_id": window_id, "matched": matched, "total": total},
                })
            }
            None => json!({ "ok": false, "error": "no matching live window" }),
        },
        Request::FocusApp { app_id } => {
            activate_window_response(state, state.app_activation_target(&app_id))
        }
        Request::ResolveWindow {
            window_id,
            app_id,
            pid,
        } => resolve_window_response(state, window_id, app_id.as_deref(), pid),

        Request::ActiveMode => json!({ "ok": true, "data": state.input.active_mode }),
        Request::FocusedOutput => {
            let name = state.primary_output().map(|output| output.name());
            json!({ "ok": true, "data": name.and_then(|name| output_json(state, &name)) })
        }
        Request::PointerOutput => {
            let name = state.pointer_output().map(|output| output.name());
            json!({ "ok": true, "data": name.and_then(|name| output_json(state, &name)) })
        }
        Request::CursorPosition => cursor_position_json(state),
        Request::Layers => json!({ "ok": true, "data": layers_json(state) }),
        Request::KeyboardLayouts => match state.keyboard_layouts() {
            Some((group, names)) => json!({ "ok": true, "data": {
                "current_idx": group,
                "names": names,
                "codes": state.keyboard_layout_codes(),
            } }),
            None => json!({ "ok": false, "error": "no keyboard on the seat" }),
        },
        Request::Depth => json!({ "ok": true, "data": depth_json(state) }),
        Request::SetDepth { settings } => {
            let path = config::Config::path();
            let base = path.parent().unwrap_or_else(|| std::path::Path::new("."));
            let reload_background = settings.background.is_some();
            match settings.apply(&state.config.depth, base) {
                Ok(next) => {
                    state.apply_depth_settings(next, reload_background);
                    state.emit_ipc_event(IpcEvent::DepthSettingsChanged);
                    json!({ "ok": true, "data": depth_json(state) })
                }
                Err(error) => json!({ "ok": false, "error": error }),
            }
        }
        Request::Diagnostics => json!({ "ok": true, "data": diagnostics_json(state) }),
        Request::Version => json!({ "ok": true, "data": version_json() }),
        Request::Binds => json!({ "ok": true, "data": binds_json(&state.config) }),
        Request::EbbRun { deep } => match state.queue_ebb_pass(deep) {
            Ok(()) => json!({"ok":true,"data":{"queued":true,"deep":deep}}),
            Err(error) => json!({"ok":false,"error":error}),
        },
        Request::EbbStats => {
            let mut data = state.ebb.stats(&state.config.ebb);
            data["apps"] = state.ebb_apps();
            json!({ "ok": true, "data": data })
        }
        Request::Perf => json!({ "ok": true, "data": perf_snapshot_json(state) }),
        // Subscribe is intercepted upstream in `register_connection` before
        // `response_payload` ever runs, since handling it requires the
        // connection's stream (not available here). Reaching this arm means
        // Subscribe was sent after another request on the same connection --
        // not a valid sequence on this one-shot protocol.
        // Converted before reaching here; a batch cannot wait for a click.
        Request::PickWindow { .. } => json!({
            "ok": false,
            "error": "pick-window must be its own request",
        }),
        Request::PickColor { .. } => json!({
            "ok": false,
            "error": "pick-color must be its own request",
        }),
        Request::Subscribe { .. } => json!({
            "ok": false,
            "error": "subscribe must be the first and only request on a fresh connection"
        }),
        Request::Action { action } => match config::parse_action(&action) {
            Some(parsed) => match run_ipc_action(state, parsed) {
                Ok(()) => json!({ "ok": true }),
                Err(err) => json!({ "ok": false, "error": err }),
            },
            None => json!({ "ok": false, "error": format!("unknown action: {action}") }),
        },
        Request::Eval { expression } => match state.eval_expression(&expression) {
            Ok(value) => json!({ "ok": true, "data": value }),
            Err(err) => json!({ "ok": false, "error": err }),
        },
        Request::Batch { actions } => {
            if actions.is_empty() || actions.len() > MAX_BATCH_ACTIONS {
                return json!({
                    "ok": false,
                    "error": format!("batch must contain 1..={MAX_BATCH_ACTIONS} actions")
                });
            }
            // Validate the complete batch first. A typo in action N must not
            // leave the desktop half-mutated after actions 0..N-1 ran.
            let parsed: Option<Vec<_>> = actions
                .iter()
                .map(|action| config::parse_action(action))
                .collect();
            let Some(parsed) = parsed else {
                let invalid = actions
                    .iter()
                    .find(|action| config::parse_action(action).is_none())
                    .map(String::as_str)
                    .unwrap_or("unknown");
                return json!({ "ok": false, "error": format!("unknown action: {invalid}") });
            };
            let count = parsed.len();
            for action in parsed {
                if let Err(err) = run_ipc_action(state, action) {
                    return json!({ "ok": false, "error": err });
                }
            }
            json!({ "ok": true, "data": { "executed": count } })
        }
    }
}

/// `quit` needs one event-loop turn of grace so the tiny success response
/// registered by the connection callback can reach the client before the
/// loop stops. Other actions remain synchronous, preserving batch order.
fn run_ipc_action(state: &mut Tide, action: config::Action) -> Result<(), String> {
    if let Some(err) = unresolved_action_target(state, &action) {
        return Err(err);
    }
    if let config::Action::SetEngine(target) = action {
        return state
            .migrate_spatial_engine(target)
            .then_some(())
            .ok_or_else(|| {
                "engine switch requires a live output, unlocked session and no active grab"
                    .to_string()
            });
    }
    if matches!(action, config::Action::Quit) {
        state
            .loop_handle
            .insert_source(
                Timer::from_duration(Duration::from_millis(25)),
                |_, _, state: &mut Tide| {
                    state.run_action(config::Action::Quit);
                    TimeoutAction::Drop
                },
            )
            .map(|_| ())
            .map_err(|err| format!("failed to schedule compositor shutdown: {err}"))
    } else {
        state.run_action(action);
        Ok(())
    }
}

/// Throttles the connection-limit warning so a flood of clients writes one
/// log line per interval, carrying how many were dropped, instead of one
/// line per client.
#[derive(Default)]
struct DroppedClientWarning {
    last: Option<Instant>,
    dropped: u64,
}

impl DroppedClientWarning {
    const INTERVAL: Duration = Duration::from_secs(10);

    /// Counts one dropped client; returns the count to report when a warning
    /// is due, then starts counting again.
    fn note(&mut self, now: Instant) -> Option<u64> {
        self.dropped += 1;
        if self
            .last
            .is_some_and(|last| now.duration_since(last) < Self::INTERVAL)
        {
            return None;
        }
        self.last = Some(now);
        Some(std::mem::take(&mut self.dropped))
    }
}

/// A named target the action would silently ignore: a workspace name with no
/// `workspace_names` entry, an Ocean bookmark that does not exist, or a mode
/// with no `mode { }` block. Keybinds keep logging and ignoring these; IPC
/// callers get an error instead of a false `ok`. Checked when the action
/// runs, so earlier actions in a batch have already taken effect.
fn unresolved_action_target(state: &Tide, action: &config::Action) -> Option<String> {
    use config::{Action, WorkspaceRef};
    let ocean = state.spatial.engine.ownership() == config::SpatialOwnership::Ocean;
    let workspace_name = match action {
        Action::SwitchWorkspace(WorkspaceRef::Name(name)) if ocean => {
            return (!state.spatial.ocean.has_bookmark(name))
                .then(|| format!("unknown Ocean bookmark: {name}"));
        }
        // Outside the switch, Ocean gives workspace targets no meaning and
        // the engine reports that itself.
        _ if ocean => None,
        Action::SwitchWorkspace(WorkspaceRef::Name(name))
        | Action::SwitchWorkspaceOn(_, WorkspaceRef::Name(name))
        | Action::MoveToWorkspace(WorkspaceRef::Name(name))
        | Action::MoveColumnToWorkspace(WorkspaceRef::Name(name)) => Some(name),
        _ => None,
    };
    if let Some(name) = workspace_name {
        return (!state.config.workspace_names.contains_key(name))
            .then(|| format!("unknown workspace name: {name}"));
    }
    match action {
        Action::EnterMode(name) if !state.config.modes.contains_key(name) => {
            Some(format!("unknown mode: {name}"))
        }
        _ => None,
    }
}

fn activate_window_response(
    state: &mut Tide,
    surface: Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>,
) -> serde_json::Value {
    if state.activation_blocked() {
        return json!({ "ok": false, "error": "activation blocked by session lock or exclusive layer" });
    }
    let Some(surface) = surface else {
        return json!({ "ok": false, "error": "no matching live window" });
    };
    state.activate_toplevel(&surface);
    json!({ "ok": true, "data": { "window_id": state.foreign_toplevel_numeric_ids.get(&surface) } })
}

fn resolve_window_response(
    state: &Tide,
    window_id: Option<u64>,
    app_id: Option<&str>,
    pid: Option<i32>,
) -> serde_json::Value {
    if window_id.is_none() && app_id.is_none() && pid.is_none() {
        return json!({ "ok": false, "error": "provide window_id, app_id, or pid" });
    }
    if pid.is_some_and(|pid| pid <= 0) || app_id.is_some_and(str::is_empty) {
        return json!({ "ok": false, "error": "pid and app_id must be nonempty valid selectors" });
    }
    let mut candidates: Vec<_> = state
        .foreign_toplevel_numeric_ids
        .iter()
        .filter(|(surface, id)| {
            window_id.is_none_or(|wanted| wanted == **id)
                && state.mapped_toplevel_window(surface).is_some()
                && app_id.is_none_or(|wanted| {
                    state.toplevel_identity(surface).0.as_deref() == Some(wanted)
                })
        })
        .collect();
    if let Some(pid) = pid {
        // Prefer the nearest process in the producer's ancestry. A shared
        // terminal server may still own several windows: report ambiguity.
        let chain = std::iter::once(pid).chain(crate::handlers::ancestor_pids(pid));
        let nearest = chain
            .filter_map(|pid| {
                let found: Vec<_> = candidates
                    .iter()
                    .copied()
                    .filter(|(surface, _)| state.client_pid(surface) == Some(pid))
                    .collect();
                (!found.is_empty()).then_some(found)
            })
            .next();
        candidates = nearest.unwrap_or_default();
    }
    candidates.sort_by_key(|(_, id)| **id);
    if candidates.len() != 1 {
        return json!({ "ok": false, "error": if candidates.is_empty() { "no matching live window" } else { "ambiguous source; provide an exact window_id" },
            "candidates": candidates.iter().map(|(_, id)| **id).collect::<Vec<_>>() });
    }
    let (surface, id) = candidates[0];
    let (app_id, title) = state.toplevel_identity(surface);
    json!({ "ok": true, "data": { "window_id": id, "app_id": app_id, "title": title } })
}

/// Every keybind currently in effect, top-level (`mode: null`) and from
/// every named mode. Sorted because both sources come from hash maps;
/// `None` sorts before any mode name, so the base table comes first.
/// `rescue_keybinds` are deliberately absent: they are not active binds.
fn binds_json(config: &config::Config) -> serde_json::Value {
    let mut binds: Vec<(Option<&str>, &str, &str)> = config
        .keybinds
        .iter()
        .map(|bind| (None, bind.combo.as_str(), bind.action_text.as_str()))
        .collect();
    for (mode, mode_binds) in &config.modes {
        for bind in mode_binds {
            binds.push((
                Some(mode.as_str()),
                bind.combo.as_str(),
                bind.action_text.as_str(),
            ));
        }
    }
    binds.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    json!(binds
        .into_iter()
        .map(|(mode, combo, action)| json!({
            "mode": mode,
            "combo": combo,
            "action": action,
        }))
        .collect::<Vec<_>>())
}

pub(crate) fn outputs_json(state: &Tide) -> serde_json::Value {
    let ocean_engine = state.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean;
    let outputs: Vec<_> = state
        .space
        .outputs()
        .map(|output| {
            let loc = output.current_location();
            let mode = output.current_mode();
            let physical = output.physical_properties();
            let mut entry = json!({
                "name": output.name(),
                "make": physical.make,
                "model": physical.model,
                "serial": crate::state::output_heads::output_serial(output),
                "description": output.description(),
                "position": [loc.x, loc.y],
                "size": mode.map(|m| [m.size.w, m.size.h]),
                "refresh_mhz": mode.map(|m| m.refresh),
                "scale": output.current_scale().fractional_scale(),
                "transform": format!("{:?}", output.current_transform()),
                "virtual": state.is_virtual_output(output),
                "active_workspace": if ocean_engine {
                    serde_json::Value::Null
                } else {
                    json!(state.spatial.workspaces.layout.active_workspace(&output.name()))
                },
            });
            if state.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll) {
                let workspace = state.spatial.workspaces.layout.active_workspace(&output.name());
                entry["scroll"] = json!({
                    "offset": state.spatial.workspaces.layout.scroll.offset(&output.name(), state.spatial.workspaces.layout.scroll_key(workspace)),
                    "orientation": match state.config.scroll.orientation { crate::scroll::Orientation::Horizontal => "horizontal", crate::scroll::Orientation::Vertical => "vertical" },
                    "workspaces": match state.config.scroll.workspaces { crate::scroll::WorkspaceMode::Separate => "separate", crate::scroll::WorkspaceMode::Sections => "sections" },
                });
            }
            if ocean_engine {
                let camera = state.spatial.ocean.camera(&output.name()).origin;
                entry["camera_origin"] = json!([camera.x, camera.y]);
                entry["camera_zoom"] = json!(state.spatial.ocean.camera(&output.name()).zoom);
            }
            entry
        })
        .collect();
    json!(outputs)
}

/// One `outputs` entry by name, or `None` once the output is gone.
fn output_json(state: &Tide, name: &str) -> Option<serde_json::Value> {
    outputs_json(state)
        .as_array()?
        .iter()
        .find(|entry| entry["name"] == name)
        .cloned()
}

/// A Scroll strip: position plus its columns as window ids and widths.
fn scroll_json(state: &Tide, output: &str) -> serde_json::Value {
    let workspace = state.spatial.workspaces.layout.active_workspace(output);
    let columns: Vec<_> = state
        .spatial
        .workspaces
        .layout
        .scroll_columns(output, workspace)
        .into_iter()
        .map(|column| {
            let ids: Vec<_> = column
                .windows
                .iter()
                .map(|surface| state.foreign_toplevel_numeric_ids.get(surface).copied())
                .collect();
            json!({ "width": column.width, "windows": ids })
        })
        .collect();
    json!({
        "output": output,
        "workspace": workspace,
        "offset": state.spatial.workspaces.layout.scroll.offset(output, state.spatial.workspaces.layout.scroll_key(workspace)),
        "columns": columns,
    })
}

/// The pointer location in global logical coordinates and the output under
/// it, sharing `pointer_output`'s one rule for every engine. A locked
/// pointer reports its frozen location, which is where it is drawn.
fn cursor_position_json(state: &Tide) -> serde_json::Value {
    let Some(pointer) = state.seat.get_pointer() else {
        return json!({ "ok": false, "error": "no pointer on the seat" });
    };
    let location = pointer.current_location();
    json!({ "ok": true, "data": {
        "x": location.x,
        "y": location.y,
        "output": state.pointer_output().map(|output| output.name()),
    } })
}

fn layers_json(state: &Tide) -> serde_json::Value {
    let mut layers = Vec::new();
    for output in state.space.outputs() {
        let map = smithay::desktop::layer_map_for_output(output);
        for layer in map.layers() {
            let geometry = map.layer_geometry(layer);
            layers.push(json!({
                "namespace": layer.namespace(),
                "layer": format!("{:?}", layer.layer()).to_ascii_lowercase(),
                "output": output.name(),
                "geometry": geometry.map(|g| json!({
                    "x": g.loc.x, "y": g.loc.y, "width": g.size.w, "height": g.size.h,
                })),
                "pid": state.client_pid(layer.wl_surface()),
            }));
        }
    }
    json!(layers)
}

fn workspaces_json(state: &Tide) -> serde_json::Value {
    if state.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
        return json!([]);
    }
    // `advertised_workspaces` is the shared populated-or-active(-or-`workspace_count`)
    // definition the `ext-workspace-v1` protocol also uses -- see its doc
    // comment on `Tide` for why a manual switch past a configured
    // `workspace_count` is still reported truthfully.
    let workspaces: Vec<_> = state
        .space
        .outputs()
        .flat_map(|output| {
            let name = output.name();
            state
                .advertised_workspaces(&name)
                .into_iter()
                .map(move |workspace| (name.clone(), workspace))
        })
        .map(|(output, workspace)| {
            let tiled = state
                .spatial
                .workspaces
                .layout
                .windows_in(&output, workspace)
                .len();
            let floating = state
                .spatial
                .workspaces
                .floating_workspace
                .values()
                .filter(|t| t.output == output && t.workspace == workspace)
                .count();
            let mut entry = json!({
                "output": output,
                "workspace": workspace,
                "active": state.spatial.workspaces.layout.active_workspace(&output) == workspace,
                "window_count": tiled + floating,
            });
            // Scratchpad workspaces carry their name ("" for the unnamed
            // one) so bars can label or hide them instead of showing the
            // raw reserved number.
            if crate::state::is_scratchpad_workspace(workspace) {
                entry["scratchpad"] = json!(state.scratchpad_name_of(workspace).unwrap_or(""));
            }
            entry
        })
        .collect();
    json!(workspaces)
}

/// Every protocol-mapped toplevel, including windows absent from `Space`
/// because their Classic workspace, group tab, or Depth Deck entry is hidden.
/// Numeric foreign-toplevel ids provide deterministic mapping-order output.
fn windows_json(state: &Tide) -> serde_json::Value {
    let focused = state.focused_window_surface();
    let mut mapped: Vec<_> = state
        .foreign_toplevel_numeric_ids
        .iter()
        .filter_map(|(surface, id)| {
            state
                .mapped_toplevel_window(surface)
                .map(|window| (*id, window))
        })
        .collect();
    mapped.sort_unstable_by_key(|(id, _)| *id);
    let windows: Vec<_> = mapped
        .iter()
        .filter_map(|(_, window)| window_json(state, window, focused.as_ref()))
        .collect();
    json!(windows)
}

fn focused_window_json(state: &Tide) -> serde_json::Value {
    let Some(focused) = state.focused_window_surface() else {
        return serde_json::Value::Null;
    };
    match state.mapped_toplevel_window(&focused) {
        Some(window) => {
            window_json(state, &window, Some(&focused)).unwrap_or(serde_json::Value::Null)
        }
        None => serde_json::Value::Null,
    }
}

/// Compositor-side facts for `tidectl doctor`/`report`. The host-side
/// checks (kernel, GPU, services) run in the CLI itself; this is the half
/// only a running TideWM knows: what it is, how it was built, how long it's
/// been up, what the config parser said, and what state it's in right now.
pub(crate) fn depth_json(state: &Tide) -> serde_json::Value {
    let cfg = &state.config.depth;
    json!({
        "enabled": cfg.enabled,
        "effective_enabled": cfg.enabled && state.config.water_effects,
        "sink_after_ms": cfg.sink_after_ms, "wake": cfg.wake,
        "look": cfg.effective_look(), "look_set": cfg.look.is_some(),
        "color": cfg.color.map(|[r, g, b]| format!("{:02X}{:02X}{:02X}",
            (r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8)),
        "background": cfg.background, "background_fit": cfg.background_fit,
        "asleep": state.render.windows.window_depths.values().filter(|depth| depth.asleep()).count(),
        "media_streams": state.render.windows.depth_media.stream_count(),
        "artwork": state.render.motion.depth_background.diagnostics(),
        "persistence": "live overrides last until config reload; edit depth {} to persist"
    })
}

/// The build and protocol revision `version` answers with, from the same
/// sources `diagnostics_json` uses. `commit` is null for a build without
/// git information.
fn version_json() -> serde_json::Value {
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "commit": option_env!("TIDEWM_GIT_COMMIT"),
        "dirty": option_env!("TIDEWM_GIT_DIRTY").is_some(),
        "ipc_version": IPC_VERSION,
    })
}

fn diagnostics_json(state: &Tide) -> serde_json::Value {
    let layer_surfaces: usize = state
        .space
        .outputs()
        .map(|output| {
            smithay::desktop::layer_map_for_output(output)
                .layers()
                .count()
        })
        .sum();
    let keybinds = state.config.keybinds.len();
    let modes = state.config.modes.len();
    #[cfg(feature = "screencast")]
    let screencast_feature = state.screencast.is_some();
    #[cfg(not(feature = "screencast"))]
    let screencast_feature = false;
    let decorated = state.config.water_effects
        || state.config.frost.enabled
        || state.config.caustics.enabled
        || state.config.shadow.enabled
        || state.config.rounding.enabled
        || state.config.border.enabled
        || state.config.depth.enabled
        || state.config.classic_depth.enabled
        || state.config.animations.enabled;
    let memory_tier = if state.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
    {
        "ocean/full-rice"
    } else if decorated {
        "decorated"
    } else {
        "basic"
    };
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "commit": option_env!("TIDEWM_GIT_COMMIT"),
        "dirty": option_env!("TIDEWM_GIT_DIRTY").is_some(),
        "build_date": option_env!("TIDEWM_BUILD_DATE"),
        "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "backend": state.backend_name,
        "uptime_secs": state.start_time.elapsed().as_secs(),
        "spatial_engine": match state.spatial.engine {
            crate::config::SpatialEngine::Classic => "classic",
            crate::config::SpatialEngine::Scroll => "scroll",
            crate::config::SpatialEngine::Ocean => "ocean",
        },
        "water_effects": state.config.water_effects,
        "memory_tier": memory_tier,
        "depth": depth_json(state),
        "config_path": crate::config::Config::path(),
        "config_warnings": state.config_warnings,
        "xwayland_enabled": state.config.xwayland.enabled,
        "session_lock": !matches!(state.session_lock, crate::tide_core::state::SessionLock::Unlocked),
        "layer_surfaces": layer_surfaces,
        "keybind_count": keybinds,
        "mode_count": modes,
        "screencast_feature": screencast_feature,
    })
}

/// Same payload estimate for perf and Ebb; no client buffers or driver pools.
pub(crate) struct TextureEstimate {
    pub backdrop_texture_bytes: u64,
    pub layer_alpha_mask_bytes: u64,
    pub wallpaper_texture_bytes: u64,
    pub depth_texture_bytes: u64,
    pub caustics_texture_bytes: u64,
    pub transition_texture_bytes: u64,
    pub shader_stage_bytes: u64,
    pub tide_texture_estimate_bytes: u64,
}

pub(crate) fn tide_texture_estimate(state: &Tide) -> TextureEstimate {
    let backdrop_texture_bytes = state
        .render
        .gpu
        .backdrop_textures
        .values()
        .fold(0_u64, |total, capture| {
            total.saturating_add(capture.estimated_texture_bytes())
        });
    let layer_alpha_mask_bytes = state
        .render
        .gpu
        .layer_alpha_masks
        .values()
        .fold(0_u64, |total, capture| {
            total.saturating_add(capture.estimated_texture_bytes())
        });
    let wallpaper_texture_bytes = state.builtin_wallpaper.estimated_texture_bytes();
    let depth_texture_bytes = state
        .render
        .motion
        .depth_background
        .estimated_texture_bytes();
    let caustics_texture_bytes = state
        .render
        .motion
        .caustics
        .values()
        .fold(0_u64, |total, caustics| {
            total.saturating_add(caustics.estimated_texture_bytes())
        });
    let transition_texture_bytes = state
        .render
        .motion
        .workspace_transitions
        .values()
        .fold(0_u64, |total, transition| {
            total.saturating_add(transition.estimated_texture_bytes())
        })
        .saturating_add(
            state
                .render
                .motion
                .workspace_glides
                .values()
                .fold(0_u64, |total, transition| {
                    total.saturating_add(transition.estimated_texture_bytes())
                }),
        );
    let shader_stage_bytes = state
        .render
        .gpu
        .custom_shader_instances
        .values()
        .fold(0_u64, |total, instance| {
            total.saturating_add(instance.target_bytes())
        });
    let tide_texture_estimate_bytes = backdrop_texture_bytes
        .saturating_add(shader_stage_bytes)
        .saturating_add(layer_alpha_mask_bytes)
        .saturating_add(wallpaper_texture_bytes)
        .saturating_add(depth_texture_bytes)
        .saturating_add(caustics_texture_bytes)
        .saturating_add(transition_texture_bytes);
    TextureEstimate {
        backdrop_texture_bytes,
        layer_alpha_mask_bytes,
        wallpaper_texture_bytes,
        depth_texture_bytes,
        caustics_texture_bytes,
        transition_texture_bytes,
        shader_stage_bytes,
        tide_texture_estimate_bytes,
    }
}

/// Point-in-time performance snapshot for `tidectl perf`. Combines
/// process-level resource use read from the compositor's own `/proc/self`
/// and `getrusage` (always about the right process) with the
/// render/runtime self-statistics only a running compositor knows. The
/// CLI samples this twice across a window and derives CPU% from the
/// `cpu_user_us`/`cpu_system_us` delta; a single snapshot is enough for
/// everything else. No GPU-busy%: that needs a vendor-specific source
/// this process can't read portably (see AGENT.md's perf notes), so the
/// compositor's own animation/output state is the proxy for render load.
fn perf_snapshot_json(state: &mut Tide) -> serde_json::Value {
    let outputs: Vec<serde_json::Value> = state
        .space
        .outputs()
        .map(|output| {
            let mode = output.current_mode();
            let refresh_mhz = mode.map(|m| m.refresh).unwrap_or(0);
            let logical = state.space.output_geometry(output);
            json!({
                "name": output.name(),
                "logical_width": logical.map(|g| g.size.w).unwrap_or(0),
                "logical_height": logical.map(|g| g.size.h).unwrap_or(0),
                "mode_width": mode.map(|m| m.size.w).unwrap_or(0),
                "mode_height": mode.map(|m| m.size.h).unwrap_or(0),
                "refresh_hz": if refresh_mhz > 0 { refresh_mhz as f64 / 1000.0 } else { 0.0 },
                "scale": output.current_scale().fractional_scale(),
                "transform": format!("{:?}", output.current_transform()),
                "native_render": state.render.motion.native_render_stats.get(output),
                "redraw_sources": state.render.motion.redraw_sources.get(output).map(crate::redraw_sources::RedrawSources::to_map).unwrap_or_default(),
            })
        })
        .collect();
    let visible_windows = state.space.elements().count();
    let TextureEstimate {
        backdrop_texture_bytes,
        layer_alpha_mask_bytes,
        wallpaper_texture_bytes,
        depth_texture_bytes,
        caustics_texture_bytes,
        transition_texture_bytes,
        shader_stage_bytes,
        tide_texture_estimate_bytes,
    } = tide_texture_estimate(state);
    let shader_capture_bytes = state
        .render
        .gpu
        .backdrop_textures
        .iter()
        .filter(|(surface, _)| {
            state
                .render
                .gpu
                .custom_shader_instances
                .contains_key(*surface)
        })
        .fold(0_u64, |total, (_, capture)| {
            total.saturating_add(capture.estimated_texture_bytes())
        });
    let (shader_programs, shader_compiles, shader_compile_failures) =
        state.render.gpu.custom_shader_programs.stats();
    let shader_updates = state
        .render
        .gpu
        .custom_shader_instances
        .values()
        .fold(0_u64, |total, instance| {
            total.saturating_add(instance.updates())
        });
    #[cfg(feature = "screencast")]
    let screencast_feature = state.screencast.is_some();
    #[cfg(not(feature = "screencast"))]
    let screencast_feature = false;

    let (pss_kib, rss_kib, threads) = read_self_proc().unwrap_or((0, 0, 0));
    let (cpu_user_us, cpu_system_us) = read_self_cpu_us().unwrap_or((0, 0));

    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "backend": state.backend_name,
        "native_drm": state.udev_gpu.as_ref().map(|gpu| gpu.drm_capabilities),
        "uptime_secs": state.start_time.elapsed().as_secs(),
        "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "spatial_engine": match state.spatial.engine {
            crate::config::SpatialEngine::Classic => "classic",
            crate::config::SpatialEngine::Scroll => "scroll",
            crate::config::SpatialEngine::Ocean => "ocean",
        },
        "pss_bytes": pss_kib * 1024,
        "rss_bytes": rss_kib * 1024,
        "cpu_user_us": cpu_user_us,
        "cpu_system_us": cpu_system_us,
        "threads": threads,
        "animation_active": state.has_active_animation() || state.render.motion.depth_background.animating(),
        "native_maintenance": (state.backend_name == "udev")
            .then_some(&state.render.motion.native_maintenance),
        "depth": depth_json(state),
        "water_effects": state.config.water_effects,
        "builtin_wallpaper": state.config.builtin_wallpaper,
        "screencast_feature": screencast_feature,
        "session_locked": !matches!(state.session_lock, crate::tide_core::state::SessionLock::Unlocked),
        "visible_windows": visible_windows,
        "tide_texture_estimate": {
            "bytes": tide_texture_estimate_bytes,
            "backdrop_bytes": backdrop_texture_bytes,
            "backdrop_count": state.render.gpu.backdrop_textures.len(),
            "layer_alpha_mask_bytes": layer_alpha_mask_bytes,
            "layer_alpha_mask_count": state.render.gpu.layer_alpha_masks.len(),
            "wallpaper_bytes": wallpaper_texture_bytes,
            "depth_background_bytes": depth_texture_bytes,
            "caustics_bytes": caustics_texture_bytes,
            "workspace_transition_bytes": transition_texture_bytes,
            "scope": "ARGB payload for TideWM-owned backdrop, wallpaper, shared depth artwork, caustics, and active water/non-water workspace-transition textures; excludes title cards/strips, client buffers and driver overhead",
        },
        "custom_shaders": {
            "enabled": state.config.shaders_enabled,
            "definitions": state.config.shader_definitions.len(),
            "programs": shader_programs,
            "compiles": shader_compiles,
            "compile_failures": shader_compile_failures,
            "instances": state.render.gpu.custom_shader_instances.len(),
            "capture_bytes": shader_capture_bytes,
            "stage_bytes": shader_stage_bytes,
            "bypassed": state.render.gpu.custom_shader_bypassed.len(),
            "bypasses": state.render.gpu.custom_shader_bypasses,
            "updates": shader_updates,
            "scope": "capture_bytes is the share of backdrop_bytes feeding custom effects; stage_bytes are chained effects' offscreen stage outputs, included in the total; updates count redraws with new content by live instances",
        },
        "outputs": outputs,
    })
}

/// `(pss_kib, rss_kib, threads)` from the compositor's own `/proc/self`.
/// PSS comes from `smaps_rollup` (proportional, the number the RAM budget
/// is measured against), RSS from the same file's `Rss` line, and the
/// thread count from `/proc/self/status`. All best-effort: a read failure
/// (very locked-down container without proc) zeroes every field rather
/// than failing the whole snapshot.
pub(crate) fn read_self_proc() -> Option<(u64, u64, u64)> {
    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup").ok()?;
    let pss = first_kb_field(&rollup, "Pss:")?;
    let rss = first_kb_field(&rollup, "Rss:")?;
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let threads = first_kb_field(&status, "Threads:")?;
    Some((pss, rss, threads))
}

/// First `<label><number> kB` match in `s`, in KiB. Shared by the rollup
/// and status parses.
fn first_kb_field(haystack: &str, label: &str) -> Option<u64> {
    haystack.lines().find_map(|line| {
        let rest = line.trim().strip_prefix(label)?.trim();
        let n = rest.split_whitespace().next()?;
        n.parse::<u64>().ok()
    })
}

/// `(user_us, system_us)` CPU time for the whole compositor process from
/// `getrusage(RUSAGE_SELF)`. Microseconds, so the CLI's CPU% math needs no
/// `CLK_TCK` constant.
fn read_self_cpu_us() -> Option<(u64, u64)> {
    // Safety: getrusage with RUSAGE_SELF writes into a plain rusage struct
    // owned here; no pointers in or out, the standard well-defined call.
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) };
    if rc != 0 {
        return None;
    }
    let to_us = |tv: libc::timeval| -> u64 { (tv.tv_sec as u64) * 1_000_000 + (tv.tv_usec as u64) };
    Some((to_us(ru.ru_utime), to_us(ru.ru_stime)))
}

/// The IPC-facing lowercase name for a client's `wp-content-type-v1` hint.
/// Unknown future values read as `none`, which is also what a client that
/// never bound the protocol reports.
fn content_type_name(content_type: wp_content_type_v1::Type) -> &'static str {
    match content_type {
        wp_content_type_v1::Type::Photo => "photo",
        wp_content_type_v1::Type::Video => "video",
        wp_content_type_v1::Type::Game => "game",
        wp_content_type_v1::Type::None => "none",
        _ => "none",
    }
}

fn window_json(
    state: &Tide,
    window: &smithay::desktop::Window,
    focused: Option<&smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>,
) -> Option<serde_json::Value> {
    let toplevel = window.toplevel()?;
    let surface = toplevel.wl_surface();
    let (app_id, title) = state.toplevel_identity(surface);

    let ocean_engine = state.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean;
    let is_floating = if ocean_engine {
        state.spatial.ocean.floating_rect(surface).is_some()
    } else {
        state
            .spatial
            .workspaces
            .floating_workspace
            .contains_key(surface)
    };
    let output = if ocean_engine {
        None
    } else {
        state
            .spatial
            .workspaces
            .layout
            .output_of(surface)
            .map(str::to_string)
            .or_else(|| {
                state
                    .spatial
                    .workspaces
                    .floating_workspace
                    .get(surface)
                    .map(|tag| tag.output.clone())
            })
            .or_else(|| state.output_for_window(window).map(|o| o.name()))
    };
    let workspace = if ocean_engine {
        None
    } else if is_floating {
        state
            .spatial
            .workspaces
            .floating_workspace
            .get(surface)
            .map(|t| t.workspace)
    } else {
        state.spatial.workspaces.layout.workspace_of(surface)
    };

    let mut entry = json!({
        "window_id": state.foreign_toplevel_numeric_ids.get(surface).copied(),
        "title": title,
        "app_id": app_id,
        "toplevel_tag": crate::handlers::toplevel_tag(surface),
        "output": output,
        "workspace": workspace,
        "floating": is_floating,
        "pinned": state.window_is_pinned(surface),
        "pseudo_tiled": state.spatial.workspaces.pseudo_tiled.contains(surface),
        "fullscreen": state.fullscreen.contains_key(surface),
        // Windowed (fake) fullscreen is a client-facing state the client
        // believes in; the real `fullscreen` field above stays false for it.
        "windowed_fullscreen": state.windowed_fullscreen.contains(surface),
        "urgent": state.urgent.contains(surface),
        // While fullscreen, `maximized` is retained internally only as the
        // mode to restore on exit; it is not the current protocol/placement
        // state and should not be exposed as simultaneously active.
        "maximized": state.maximized.contains_key(surface)
            && !state.fullscreen.contains_key(surface),
        "focused": focused == Some(surface),
        // Recent-use position for external switchers: 0 is the most recently
        // focused window, null for one that never held focus.
        "focus_rank": state.input.focus_history.iter().position(|s| s == surface),
        "content_type": smithay::wayland::compositor::with_states(surface, |states| {
            let mut guard = states
                .cached_state
                .get::<ContentTypeSurfaceCachedState>();
            content_type_name(*guard.current().content_type())
        }),
        "pid": state.client_pid(surface),
        "geometry": state.space.element_geometry(window).map(|g| json!({
            "x": g.loc.x, "y": g.loc.y, "width": g.size.w, "height": g.size.h,
        })),
    });
    if state.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll) {
        if let Some((column, row)) = state.spatial.workspaces.layout.scroll_position(surface) {
            entry["scroll"] = json!({
                "column": column,
                "row": row,
                "column_width": state
                    .spatial.workspaces.layout
                    .output_of(surface)
                    .zip(state.spatial.workspaces.layout.workspace_of(surface))
                    .and_then(|(output, workspace)| {
                        state.spatial.workspaces.layout.scroll_columns(output, workspace).get(column).map(|c| c.width)
                    }),
                "row_weight": state.spatial.workspaces.layout.scroll.weight(surface),
            });
        }
    }
    if ocean_engine {
        entry["entry_output"] = json!(state.spatial.ocean.entry_output(surface));
    }
    if let Some(workspace) = workspace {
        if crate::state::is_scratchpad_workspace(workspace) {
            entry["scratchpad"] = json!(state.scratchpad_name_of(workspace).unwrap_or(""));
        }
    }
    Some(entry)
}

#[cfg(test)]
pub(crate) fn navigation_regression(
    state: &mut Tide,
    windows: &[smithay::desktop::Window],
    output: &smithay::output::Output,
) {
    let surface = windows[0].toplevel().unwrap().wl_surface().clone();
    state
        .foreign_toplevel_numeric_ids
        .insert(surface.clone(), 9_001);
    state.spatial.workspaces.layout.remove(&surface);
    state
        .spatial
        .workspaces
        .layout
        .insert(&output.name(), 7, windows[0].clone(), None);
    state.space.unmap_elem(&windows[0]);
    let response = handle_request(state, Request::FocusWindow { window_id: 9_001 });
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(
        state
            .spatial
            .workspaces
            .layout
            .active_workspace(&output.name()),
        7
    );
    assert_eq!(state.focused_window_surface(), Some(surface.clone()));
    let response = handle_request(
        state,
        Request::ResolveWindow {
            window_id: Some(9_001),
            app_id: None,
            pid: None,
        },
    );
    assert_eq!(response["data"]["window_id"], 9_001);
    assert_eq!(
        handle_request(
            state,
            Request::FocusWindow {
                window_id: u64::MAX
            }
        )["ok"],
        false
    );
    let previous = state.focused_window_surface();
    state.session_lock = crate::state::SessionLock::Locked;
    assert_eq!(
        handle_request(state, Request::FocusWindow { window_id: 9_001 })["ok"],
        false
    );
    assert_eq!(state.focused_window_surface(), previous);
    state.session_lock = crate::state::SessionLock::Unlocked;
    let other = windows[1].toplevel().unwrap().wl_surface().clone();
    state
        .foreign_toplevel_numeric_ids
        .insert(other.clone(), 9_002);
    for candidate in [&surface, &other] {
        smithay::wayland::compositor::with_states(candidate, |states| {
            states
                .data_map
                .get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>()
                .unwrap()
                .lock()
                .unwrap()
                .app_id = Some("navigation.test".to_owned());
        });
    }
    state.activate_toplevel(&other);
    assert_eq!(state.app_activation_target("navigation.test"), Some(other));
    let ambiguous = handle_request(
        state,
        Request::ResolveWindow {
            window_id: None,
            app_id: Some("navigation.test".into()),
            pid: None,
        },
    );
    assert_eq!(ambiguous["ok"], false);
    assert_eq!(ambiguous["candidates"].as_array().unwrap().len(), 2);
    let response = handle_request(
        state,
        Request::ResolveWindow {
            window_id: Some(9_001),
            app_id: None,
            pid: Some(std::process::id() as i32),
        },
    );
    assert_eq!(response["data"]["window_id"], 9_001);
    state.activate_toplevel(&surface);
    // Exercise every directed engine transition with the same live handles.
    for target in [
        crate::config::SpatialEngine::Scroll,
        crate::config::SpatialEngine::Classic,
        crate::config::SpatialEngine::Ocean,
        crate::config::SpatialEngine::Scroll,
        crate::config::SpatialEngine::Ocean,
        crate::config::SpatialEngine::Classic,
    ] {
        assert!(state.migrate_spatial_engine(target));
        assert!(state.mapped_toplevel_window(&surface).is_some());
        assert_eq!(
            handle_request(state, Request::FocusWindow { window_id: 9_001 })["ok"],
            true
        );
        assert_eq!(state.focused_window_surface(), Some(surface.clone()));
        for live_output in state.space.outputs() {
            if let Some(placements) = state.render_placements(live_output) {
                for placement in placements {
                    if target.projection() == Some(crate::config::WorkspaceProjection::Scroll)
                        && placement.surface() == Some(&surface)
                    {
                        assert_eq!(
                            state.spatial.workspaces.layout.output_of(&surface),
                            Some(live_output.name().as_str())
                        );
                    }
                }
            }
        }
    }
    let path = crate::config::Config::path();
    let mut source = std::fs::read_to_string(&path).unwrap();
    source
        .push_str("\nreload_toast = false\nrule {\n app_id = navigation.test\n opacity = 0.7\n}\n");
    std::fs::write(path, source).unwrap();
    state.take_redraw_requests();
    state.reload_config();
    assert!(state.take_redraw_requests().is_global(), "a static appearance reload must schedule a frame without relying on a toast or animated wallpaper");
}

#[cfg(test)]
pub(crate) fn focus_rank_regression(state: &mut Tide, windows: &[smithay::desktop::Window]) {
    let Some(first_window) = windows.first() else {
        return;
    };
    let Some(second_window) = windows.get(1) else {
        return;
    };
    let first = first_window.toplevel().unwrap().wl_surface().clone();
    let second = second_window.toplevel().unwrap().wl_surface().clone();
    let rank = |state: &Tide, window: &smithay::desktop::Window| {
        window_json(state, window, None).unwrap()["focus_rank"].clone()
    };
    state.input.focus_history.clear();
    state.input.focus_history.push(second.clone());
    state.input.focus_history.push(first);
    assert_eq!(rank(state, second_window), 0);
    assert_eq!(rank(state, first_window), 1);
    state
        .input
        .focus_history
        .retain(|surface| surface != &second);
    assert!(rank(state, second_window).is_null());
    // A client that never bound wp-content-type reports `none`.
    assert_eq!(
        window_json(state, first_window, None).unwrap()["content_type"],
        "none"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_limit_warning_logs_once_per_interval_with_a_count() {
        let start = Instant::now();
        let mut warning = DroppedClientWarning::default();
        assert_eq!(warning.note(start), Some(1), "the first drop warns at once");
        for _ in 0..238 {
            assert_eq!(warning.note(start + Duration::from_secs(1)), None);
        }
        assert_eq!(
            warning.note(start + DroppedClientWarning::INTERVAL),
            Some(239),
            "the next warning reports every client dropped since the last"
        );
        assert_eq!(warning.note(start + DroppedClientWarning::INTERVAL), None);
    }

    #[test]
    fn depth_updates_are_atomic_and_validate_types_ranges_and_path_expansion() {
        let original = config::DepthConfig::default();
        let update: DepthUpdate = serde_json::from_value(json!({
            "enabled": true, "image": "art with spaces.gif",
            "fit": "contain", "look": "last-frame", "wake": "hover",
            "color": "102030", "after_ms": 100,
            // Old tier fields are accepted and ignored.
            "show_title": false, "tier_interval_ms": 200, "max_tier": 3
        }))
        .unwrap();
        let next = update
            .apply(&original, std::path::Path::new("/tmp/config"))
            .unwrap();
        assert!(next.enabled);
        assert_eq!(next.sink_after_ms, 100);
        assert_eq!(next.look, Some(config::DepthLook::LastFrame));
        assert_eq!(next.wake, config::DepthWake::Hover);
        assert_eq!(next.color, Some([16.0 / 255.0, 32.0 / 255.0, 48.0 / 255.0]));
        assert_eq!(
            next.background,
            Some(PathBuf::from("/tmp/config/art with spaces.gif"))
        );
        assert_eq!(next.background_fit, config::DepthBackgroundFit::Contain);
        assert!(!original.enabled);
        for value in [
            json!({"enabled":true,"color":"not a color"}),
            json!({"sink_after_ms":86400001}),
        ] {
            let update: DepthUpdate = serde_json::from_value(value).unwrap();
            assert!(update
                .apply(&original, std::path::Path::new("/tmp"))
                .is_err());
            assert!(!original.enabled);
        }
        for bad in [
            json!({"request":"set-depth","background_fit":"stretch"}),
            json!({"request":"set-depth","look":"blur"}),
            json!({"request":"set-depth","wake":"never"}),
        ] {
            assert!(serde_json::from_value::<Request>(bad).is_err());
        }
        let clear: DepthUpdate = serde_json::from_value(json!({"background":"none"})).unwrap();
        assert!(clear
            .apply(&next, std::path::Path::new("/tmp"))
            .unwrap()
            .background
            .is_none());
    }

    use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

    /// Marker type satisfying both `ClientData` (for the throwaway test
    /// client) and `Dispatch<WlSurface, ()>` (for resource creation) --
    /// `request` is never called since these tests never dispatch a real
    /// client's bytes.
    struct DummyDispatch;

    impl smithay::reexports::wayland_server::backend::ClientData for DummyDispatch {}

    impl smithay::reexports::wayland_server::Dispatch<WlSurface, ()> for DummyDispatch {
        fn request(
            _state: &mut Self,
            _client: &smithay::reexports::wayland_server::Client,
            _resource: &WlSurface,
            _request: <WlSurface as smithay::reexports::wayland_server::Resource>::Request,
            _data: &(),
            _dhandle: &smithay::reexports::wayland_server::DisplayHandle,
            _data_init: &mut smithay::reexports::wayland_server::DataInit<'_, Self>,
        ) {
            unreachable!("test surfaces never receive real protocol requests")
        }
    }

    /// Surface stand-in for tests that don't touch Tide. `kind`/
    /// `event_name`/`event_matches` only read the variant discriminant, not
    /// the surface's content, but wayland-server has no "unbound" resource
    /// constructor -- a `WlSurface` is only ever produced by creating a real
    /// (if never-dispatched) protocol object on an in-process client. The
    /// backing `Display` is leaked so the returned resource stays valid for
    /// the life of the test process; nothing ever reads or writes its
    /// socket half.
    fn dummy_surface() -> WlSurface {
        use smithay::reexports::wayland_server::Display;

        let display: &'static mut Display<DummyDispatch> =
            Box::leak(Box::new(Display::new().unwrap()));
        let mut handle = display.handle();
        let (stream, _peer) = UnixStream::pair().unwrap();
        let client = handle
            .insert_client(stream, std::sync::Arc::new(DummyDispatch))
            .unwrap();
        client
            .create_resource::<WlSurface, (), DummyDispatch>(&handle, 1, ())
            .unwrap()
    }

    #[test]
    fn version_request_parses_and_reports_the_ipc_revision() {
        match serde_json::from_str(r#"{"request":"version"}"#).unwrap() {
            Request::Version => {}
            other => panic!("expected Version, got {other:?}"),
        }
        let version = version_json();
        assert_eq!(version["ipc_version"], 1);
        assert_eq!(version["version"], env!("CARGO_PKG_VERSION"));
        assert!(version["dirty"].is_boolean());
        assert!(version["commit"].is_string() || version["commit"].is_null());
    }

    #[test]
    fn cursor_position_request_parses() {
        match serde_json::from_str(r#"{"request":"cursor-position"}"#).unwrap() {
            Request::CursorPosition => {}
            other => panic!("expected CursorPosition, got {other:?}"),
        }
    }

    #[test]
    fn binds_request_parses() {
        match serde_json::from_str(r#"{"request":"binds"}"#).unwrap() {
            Request::Binds => {}
            other => panic!("expected Binds, got {other:?}"),
        }
    }

    #[test]
    fn binds_lists_top_level_and_mode_binds_sorted() {
        let mut config = config::Config::test_default();
        config.keybinds.clear();
        config.modes.clear();
        config
            .keybinds
            .push(config::Config::test_keybind("Super+Z", "close-window"));
        config
            .keybinds
            .push(config::Config::test_keybind("Super+A", "toggle-floating"));
        config.modes.insert(
            "nav".into(),
            vec![config::Config::test_keybind("Escape", "exit-mode")],
        );
        let binds = binds_json(&config);
        let binds = binds.as_array().unwrap();
        assert_eq!(binds.len(), 3);
        assert_eq!(binds[0]["mode"], serde_json::Value::Null);
        assert_eq!(binds[0]["combo"], "Super+A");
        assert_eq!(binds[0]["action"], "toggle-floating");
        assert_eq!(binds[1]["mode"], serde_json::Value::Null);
        assert_eq!(binds[1]["combo"], "Super+Z");
        assert_eq!(binds[1]["action"], "close-window");
        assert_eq!(binds[2]["mode"], "nav");
        assert_eq!(binds[2]["combo"], "Escape");
        assert_eq!(binds[2]["action"], "exit-mode");
    }

    #[test]
    fn content_type_names_are_lowercase() {
        use smithay::reexports::wayland_protocols::wp::content_type::v1::server::wp_content_type_v1::Type;
        assert_eq!(content_type_name(Type::None), "none");
        assert_eq!(content_type_name(Type::Photo), "photo");
        assert_eq!(content_type_name(Type::Video), "video");
        assert_eq!(content_type_name(Type::Game), "game");
    }

    #[test]
    fn event_kind_deserializes_from_kebab_case() {
        // Matches the rename_all on the enum and the wire format documented
        // in the module docs. A typo here would silently parse-fail and the
        // subscriber would get "all events" instead of the filtered set.
        let parsed: EventKind = serde_json::from_str("\"window\"").unwrap();
        assert_eq!(parsed, EventKind::Window);
        assert_eq!(
            serde_json::from_str::<EventKind>("\"workspace\"").unwrap(),
            EventKind::Workspace
        );
        assert_eq!(
            serde_json::from_str::<EventKind>("\"focus\"").unwrap(),
            EventKind::Focus
        );
        assert_eq!(
            serde_json::from_str::<EventKind>("\"urgent\"").unwrap(),
            EventKind::Urgent
        );
        assert_eq!(
            serde_json::from_str::<EventKind>("\"depth\"").unwrap(),
            EventKind::Depth
        );
        assert_eq!(
            serde_json::from_str::<EventKind>("\"config\"").unwrap(),
            EventKind::Config
        );
        assert_eq!(
            serde_json::from_str::<EventKind>("\"bell\"").unwrap(),
            EventKind::Bell
        );
    }

    #[test]
    fn event_kind_all_lists_every_channel_once() {
        assert_eq!(EventKind::ALL.len(), 13);
        assert!(EventKind::ALL.contains(&EventKind::Bell));
        // A duplicate or missing entry would make the subscribe ack lie
        // about the channel set.
        let names: HashSet<_> = EventKind::ALL.iter().map(|kind| kind.wire_name()).collect();
        assert_eq!(names.len(), EventKind::ALL.len());
    }

    #[test]
    fn system_bell_is_its_own_channel() {
        let event = IpcEvent::SystemBell { surface: None };
        assert!(event_matches(&HashSet::from([EventKind::Bell]), &event));
        assert!(!event_matches(&HashSet::from([EventKind::Window]), &event));
    }

    #[test]
    fn unknown_event_kind_is_rejected_not_silently_defaulted() {
        // A typo in a subscribe filter must fail loudly (the deserializer
        // returns Err), not fall back to a default variant -- otherwise a
        // widget subscribing to "windows" (plural) would silently get
        // nothing it asked for.
        assert!(serde_json::from_str::<EventKind>("\"windows\"").is_err());
        assert!(serde_json::from_str::<EventKind>("\"WINDOW\"").is_err());
        assert!(serde_json::from_str::<EventKind>("\"scratchpad\"").is_err());
    }

    #[test]
    fn window_rules_request_parses_a_window_id() {
        match serde_json::from_str(r#"{"request":"window-rules","window_id":7}"#).unwrap() {
            Request::WindowRules { window_id: 7 } => {}
            other => panic!("expected WindowRules, got {other:?}"),
        }
        assert!(serde_json::from_str::<Request>(r#"{"request":"window-rules"}"#).is_err());
    }

    #[test]
    fn subscribe_with_no_events_field_means_all() {
        // The wire format documented in the module docs: omitting `events`
        // is the same as listing all six channels.
        let parsed: Request = serde_json::from_str(r#"{"request":"subscribe"}"#).unwrap();
        match parsed {
            Request::Subscribe { events: None } => {}
            other => panic!("expected Subscribe with no events, got {other:?}"),
        }
    }

    #[test]
    fn pick_color_parses_with_an_optional_timeout_and_rejects_bad_ones() {
        match serde_json::from_str(r#"{"request":"pick-color"}"#).unwrap() {
            Request::PickColor { timeout_ms: None } => {}
            other => panic!("expected PickColor, got {other:?}"),
        }
        match serde_json::from_str(r#"{"request":"pick-color","timeout_ms":5000}"#).unwrap() {
            Request::PickColor {
                timeout_ms: Some(5000),
            } => {}
            other => panic!("expected PickColor with a timeout, got {other:?}"),
        }
        // Out-of-range numbers are clamped to 1..=120 s by `begin_pick`;
        // anything that is not an unsigned integer never parses.
        for bad in [
            r#"{"request":"pick-color","timeout_ms":-1}"#,
            r#"{"request":"pick-color","timeout_ms":"5"}"#,
            r#"{"request":"pick-color","timeout_ms":1e99}"#,
        ] {
            assert!(serde_json::from_str::<Request>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn subscribe_with_explicit_filter_round_trips() {
        let parsed: Request =
            serde_json::from_str(r#"{"request":"subscribe","events":["workspace","focus"]}"#)
                .unwrap();
        match parsed {
            Request::Subscribe { events: Some(list) } => {
                assert_eq!(list, vec![EventKind::Workspace, EventKind::Focus]);
            }
            other => panic!("expected Subscribe with events, got {other:?}"),
        }
    }

    #[test]
    fn event_name_and_kind_are_consistent_per_variant() {
        let surface = dummy_surface();
        // Every variant's `kind()` must match its top-level channel, and
        // every `event_name()` must be the documented wire string -- a
        // widget routing on these strings would silently miss events
        // otherwise.
        let cases: Vec<(IpcEvent, EventKind, &'static str)> = vec![
            (
                IpcEvent::WindowOpened {
                    surface: surface.clone(),
                },
                EventKind::Window,
                "window-opened",
            ),
            (
                IpcEvent::WindowClosed {
                    window_id: None,
                    app_id: None,
                    title: None,
                },
                EventKind::Window,
                "window-closed",
            ),
            (
                IpcEvent::WindowChanged {
                    surface: surface.clone(),
                },
                EventKind::Window,
                "window-changed",
            ),
            (
                IpcEvent::WorkspaceChanged {
                    output: "eDP-1".into(),
                    from: 1,
                    to: 2,
                },
                EventKind::Workspace,
                "workspace-changed",
            ),
            (
                IpcEvent::FocusChanged {
                    surface: Some(surface.clone()),
                },
                EventKind::Focus,
                "focus-changed",
            ),
            (
                IpcEvent::UrgentChanged {
                    surface: surface.clone(),
                    urgent: true,
                },
                EventKind::Urgent,
                "urgent-changed",
            ),
            (
                IpcEvent::DepthChanged {
                    surface: surface.clone(),
                    tier: 1,
                },
                EventKind::Depth,
                "depth-changed",
            ),
            (
                IpcEvent::SystemBell { surface: None },
                EventKind::Bell,
                "system-bell",
            ),
            (
                IpcEvent::ConfigReloaded,
                EventKind::Config,
                "config-reloaded",
            ),
            (
                IpcEvent::LayoutChanged {
                    group: 1,
                    names: vec!["English (US)".into(), "Russian".into()],
                    codes: vec!["us".into(), "ru".into()],
                },
                EventKind::Layout,
                "layout-changed",
            ),
        ];
        for (event, kind, name) in cases {
            assert_eq!(event.kind(), kind, "mismatch for {name}");
            assert_eq!(event.event_name(), name, "name mismatch");
        }
    }

    #[test]
    fn empty_filter_matches_everything() {
        // The "subscribe to all" semantic: an empty filter set must
        // accept every event variant. A regression here would silently
        // drop events from subscribers that sent `{}` or omitted `events`.
        let filter = HashSet::new();
        assert!(event_matches(
            &filter,
            &IpcEvent::WorkspaceChanged {
                output: "x".into(),
                from: 0,
                to: 1,
            }
        ));
        assert!(event_matches(&filter, &IpcEvent::ConfigReloaded));
        assert!(event_matches(
            &filter,
            &IpcEvent::FocusChanged { surface: None }
        ));
    }

    #[test]
    fn explicit_filter_passes_only_listed_kinds() {
        let mut filter = HashSet::new();
        filter.insert(EventKind::Workspace);
        filter.insert(EventKind::Focus);

        assert!(event_matches(
            &filter,
            &IpcEvent::WorkspaceChanged {
                output: "x".into(),
                from: 0,
                to: 1,
            }
        ));
        assert!(event_matches(
            &filter,
            &IpcEvent::FocusChanged {
                surface: Some(dummy_surface())
            }
        ));

        // A bar that asked only for workspace/focus must not be pinged on
        // every window-opened or urgent change -- those are different
        // channels, even though they're per-window.
        assert!(!event_matches(
            &filter,
            &IpcEvent::WindowOpened {
                surface: dummy_surface()
            }
        ));
        assert!(!event_matches(
            &filter,
            &IpcEvent::UrgentChanged {
                surface: dummy_surface(),
                urgent: true,
            }
        ));
        assert!(!event_matches(&filter, &IpcEvent::ConfigReloaded));
    }

    #[test]
    fn try_flush_drains_pending_into_the_kernel_buffer() {
        // Two-end Unix stream: we push bytes into the subscriber's
        // `pending`, call `try_flush`, then read them out the peer end.
        // This is the fast-path (peer is reading) that emit_ipc_event
        // exercises inline.
        let (subscriber_end, mut peer_end) = std::os::unix::net::UnixStream::pair().unwrap();
        subscriber_end.set_nonblocking(true).unwrap();
        peer_end.set_nonblocking(true).unwrap();

        let mut sub = IpcSubscriber {
            _connection_lease: ConnectionLease(Arc::new(AtomicUsize::new(1))),
            stream: subscriber_end,
            filter: HashSet::new(),
            pending: VecDeque::from(b"hello\n".to_vec()),
            read_token: None,
        };

        assert!(sub.try_flush());
        assert!(
            sub.pending.is_empty(),
            "fast-path drain should empty pending"
        );

        let mut got = [0u8; 8];
        let n = peer_end.read(&mut got).unwrap();
        assert_eq!(&got[..n], b"hello\n");
    }

    #[test]
    fn try_flush_returns_false_when_peer_has_closed() {
        // Drop the peer before flushing -- a write must fail, and
        // try_flush must report that so emit_ipc_event retires the
        // subscriber instead of accumulating bytes forever.
        let (subscriber_end, peer_end) = std::os::unix::net::UnixStream::pair().unwrap();
        subscriber_end.set_nonblocking(true).unwrap();
        drop(peer_end);

        let mut sub = IpcSubscriber {
            _connection_lease: ConnectionLease(Arc::new(AtomicUsize::new(1))),
            stream: subscriber_end,
            filter: HashSet::new(),
            pending: VecDeque::from(b"never-delivered\n".to_vec()),
            read_token: None,
        };
        // On most kernels the first write to a closed AF_UNIX socketpair
        // end returns EPIPE/ECONNRESET immediately. If a particular kernel
        // ever did accept the write into a buffer before observing the
        // close, try_flush would still report true for that one call and
        // false on the next -- so loop a bounded number of times.
        for _ in 0..16 {
            if !sub.try_flush() {
                return;
            }
            let delivered_clean = sub.pending.is_empty();
            if delivered_clean {
                // Refill so the next try actually writes again.
                sub.pending.extend(b"more\n");
            }
        }
        panic!(
            "try_flush never reported peer-closed after 16 attempts; kernel is buffering forever?"
        );
    }

    #[test]
    fn subscriber_holds_connection_slot_until_drop() {
        let active = Arc::new(AtomicUsize::new(1));
        let (subscriber_end, _peer_end) = UnixStream::pair().unwrap();
        let subscriber = IpcSubscriber {
            _connection_lease: ConnectionLease(active.clone()),
            stream: subscriber_end,
            filter: HashSet::new(),
            pending: VecDeque::new(),
            read_token: None,
        };

        assert_eq!(active.load(Ordering::Acquire), 1);
        drop(subscriber);
        assert_eq!(active.load(Ordering::Acquire), 0);
    }

    #[test]
    fn wire_name_is_lowercase_kebab_for_every_kind() {
        // The ack's `events` array uses wire_name directly -- a stray
        // capital or hyphen here would mismatch the documented wire
        // format silently.
        assert_eq!(EventKind::Window.wire_name(), "window");
        assert_eq!(EventKind::Workspace.wire_name(), "workspace");
        assert_eq!(EventKind::Focus.wire_name(), "focus");
        assert_eq!(EventKind::Urgent.wire_name(), "urgent");
        assert_eq!(EventKind::Depth.wire_name(), "depth");
        assert_eq!(EventKind::Config.wire_name(), "config");
        assert_eq!(EventKind::Output.wire_name(), "output");
        assert_eq!(EventKind::Mode.wire_name(), "mode");
        assert_eq!(EventKind::Engine.wire_name(), "engine");
        assert_eq!(EventKind::Scroll.wire_name(), "scroll");
        // Every kind round-trips through the subscribe request's parser.
        for kind in EventKind::ALL {
            let parsed: EventKind = serde_json::from_value(json!(kind.wire_name())).unwrap();
            assert_eq!(parsed, kind);
        }
    }

    #[test]
    fn state_change_events_have_their_own_channels() {
        let events = [
            (
                IpcEvent::OutputChanged {
                    output: "DP-1".into(),
                    change: "added",
                },
                EventKind::Output,
                "output-changed",
            ),
            (
                IpcEvent::ModeChanged {
                    mode: Some("nav".into()),
                },
                EventKind::Mode,
                "mode-changed",
            ),
            (
                IpcEvent::EngineChanged {
                    from: "classic",
                    to: "scroll",
                },
                EventKind::Engine,
                "engine-changed",
            ),
            (
                IpcEvent::ScrollChanged {
                    output: "DP-1".into(),
                },
                EventKind::Scroll,
                "scroll-changed",
            ),
        ];
        for (event, kind, name) in events {
            assert_eq!(event.kind(), kind);
            assert_eq!(event.event_name(), name);
            let only = HashSet::from([kind]);
            assert!(event_matches(&only, &event));
            assert!(!event_matches(&HashSet::from([EventKind::Window]), &event));
        }
    }
}

#[cfg(test)]
#[path = "ipc_parse_tests.rs"]
mod parse_tests;
