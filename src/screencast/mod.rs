//! Screencasting: `org.gnome.Mutter.ScreenCast` over the session DBus,
//! streamed through PipeWire. See AGENT.md's "Screencasting" section for
//! the full design writeup (why this path over `xdg-desktop-portal-wlr`,
//! why the render side reuses `capture.rs` rather than a parallel path,
//! and the verification bar before any of this can be trusted).
//!
//! `dbus` owns the Mutter-compatible object model while `pipewire_thread`
//! owns one PipeWire main loop per active monitor stream. PipeWire process
//! callbacks ask the compositor thread for a frame through the calloop
//! channel below; only the compositor thread ever touches `Tide` or GL.
//!
//! The DBus service thread never touches `Tide` directly -- every
//! existing `Tide` field assumes single-threaded access. It only
//! reads a shared, read-only output snapshot (`outputs` below, refreshed
//! by the main thread on hotplug) and sends `ScreencastEvent`s back over
//! the calloop channel set up
//! here. That channel is the only sanctioned way either thread affects
//! compositor state.

pub(crate) mod chooser;
mod dbus;
mod dbus_session;
mod global_shortcuts_portal;
mod global_shortcuts_session;
pub(crate) mod ipc;
mod pipewire_thread;
mod portal;
mod portal_session;
pub(crate) mod restore;
mod restore_resolve;
mod stream_rate;
mod stream_rate_pod;

pub(crate) use stream_rate::set_configured_max_fps;

use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use smithay::output::Output;
use smithay::reexports::calloop::{channel, LoopHandle};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

use crate::state::Tide;

/// A cheap, DBus-thread-readable copy of the bits of `Output` that
/// `RecordMonitor`'s connector validation and `Stream::Parameters` need.
/// Never carries the real `Output` handle across the thread boundary --
/// `Output` is `Tide`-adjacent state, not `Send`-safe to treat as
/// shared-ownership from another thread the way this plain data is.
#[derive(Clone)]
pub(crate) struct OutputSnapshot {
    pub(crate) name: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Live refresh of the output, in millihertz, when it has one.
    pub(crate) refresh_mhz: Option<u32>,
}

#[derive(Clone)]
pub(crate) struct WindowSnapshot {
    pub(crate) id: u64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Live refresh of the output the window is on, in millihertz.
    pub(crate) refresh_mhz: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ScreencastSource {
    Output(String),
    Window(u64),
}

#[derive(Clone, Debug)]
pub(crate) struct SourceChoice {
    pub(crate) source: ScreencastSource,
    pub(crate) source_type: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Live refresh of the output behind the source, in millihertz.
    pub(crate) refresh_mhz: Option<u32>,
    pub(crate) label: String,
    pub(crate) identity: Option<restore::RestoreTarget>,
    pub(crate) remember: bool,
}

#[derive(Clone)]
pub struct FrameTarget {
    pub(crate) frame: Arc<Mutex<Option<Arc<ScreencastFrame>>>>,
    pub(crate) draw_cursor: bool,
    pending: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
}

impl FrameTarget {
    fn new(draw_cursor: bool) -> Self {
        Self {
            frame: Arc::new(Mutex::new(None)),
            draw_cursor,
            pending: Arc::new(AtomicBool::new(false)),
            closed: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(crate) fn request(
        &self,
        sender: &channel::Sender<ScreencastEvent>,
        source: &ScreencastSource,
    ) {
        if !self.closed.load(Ordering::Acquire)
            && !self.pending.swap(true, Ordering::AcqRel)
            && sender
                .send(ScreencastEvent::FrameRequested {
                    source: source.clone(),
                    target: self.clone(),
                })
                .is_err()
        {
            self.pending.store(false, Ordering::Release);
        }
    }

    pub(crate) fn complete(&self, mut frame: Option<Arc<ScreencastFrame>>) {
        if self.closed.load(Ordering::Acquire) {
            frame = None;
        }
        *self.frame.lock().unwrap() = frame;
        self.pending.store(false, Ordering::Release);
    }

    /// Ends a request that produced no new frame while keeping the last one,
    /// so the stream holds its picture and the next request tries again.
    pub(crate) fn skip(&self) {
        self.pending.store(false, Ordering::Release);
    }

    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.complete(None);
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

pub(crate) struct ScreencastFrame {
    pub(crate) pixels: Vec<u8>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) stride: u32,
}

pub enum ScreencastEvent {
    FrameRequested {
        source: ScreencastSource,
        target: FrameTarget,
    },
    PickSource {
        source_types: u32,
        /// The requesting application, when the portal named one.
        app_id: Option<String>,
        restore: Option<restore::RestoreTarget>,
        response: mpsc::SyncSender<Option<SourceChoice>>,
    },
    DmabufFrameRequested {
        source: ScreencastSource,
        dmabuf: smithay::backend::allocator::dmabuf::Dmabuf,
        draw_cursor: bool,
        done: mpsc::SyncSender<bool>,
    },
    /// An external chooser run ended; see `chooser`.
    ChooserFinished {
        token: u64,
        result: chooser::Finished,
    },
    SessionStarted(ipc::ScreencastSessionInfo),
    SessionStopped(ipc::ScreencastSessionInfo),
    GlobalShortcuts(crate::tide_core::global_shortcuts::PortalRequest),
}

/// Screencast subsystem handle.
pub struct ScreencastState {
    sender: channel::Sender<ScreencastEvent>,
    active_targets: std::cell::RefCell<Vec<std::sync::Weak<AtomicBool>>>,
    outputs: Arc<Mutex<Vec<OutputSnapshot>>>,
    windows: Arc<Mutex<HashMap<u64, WindowSnapshot>>>,
    registry: Arc<ipc::ScreencastRegistry>,
    pub(crate) chooser: chooser::Slot,
}

impl ScreencastState {
    /// Weak liveness flags protect cache consumers between PipeWire requests,
    /// without retaining stream frames or client resources in the compositor.
    pub(crate) fn observe_target(&self, target: &FrameTarget) {
        let mut targets = self.active_targets.borrow_mut();
        targets.retain(|weak| {
            weak.upgrade()
                .is_some_and(|closed| !closed.load(Ordering::Acquire))
        });
        let weak = Arc::downgrade(&target.closed);
        if !targets.iter().any(|candidate| candidate.ptr_eq(&weak)) {
            targets.push(weak);
        }
    }

    pub(crate) fn has_live_targets(&self) -> bool {
        let mut targets = self.active_targets.borrow_mut();
        targets.retain(|weak| {
            weak.upgrade()
                .is_some_and(|closed| !closed.load(Ordering::Acquire))
        });
        !targets.is_empty()
    }

    /// Rebuilds the output snapshot the DBus thread validates
    /// `RecordMonitor` connector names against. Call this whenever the
    /// output list changes (hotplug add/remove) -- see the two call
    /// sites in `backend/udev.rs`. The winit backend's output count
    /// never changes after `init`, so it has no call site.
    pub fn refresh_outputs<'a>(&self, outputs: impl IntoIterator<Item = &'a Output>) {
        let snapshot = outputs
            .into_iter()
            .filter_map(|output| {
                let mode = output.current_mode()?;
                let width = u32::try_from(mode.size.w).ok().filter(|&value| value > 0)?;
                let height = u32::try_from(mode.size.h).ok().filter(|&value| value > 0)?;
                Some(OutputSnapshot {
                    name: output.name(),
                    width,
                    height,
                    refresh_mhz: stream_rate::output_refresh_mhz(output),
                })
            })
            .collect();
        *self.outputs.lock().unwrap() = snapshot;
    }

    pub(crate) fn refresh_windows(&self, windows: HashMap<u64, WindowSnapshot>) {
        *self.windows.lock().unwrap() = windows;
    }

    pub(crate) fn refresh_window(&self, window: WindowSnapshot) {
        self.windows.lock().unwrap().insert(window.id, window);
    }

    /// Drops a window that can no longer be captured (it grew past the
    /// capture cap or lost its output), so no portal negotiates it.
    pub(crate) fn forget_window(&self, id: u64) {
        self.windows.lock().unwrap().remove(&id);
    }

    pub(crate) fn registry(&self) -> &Arc<ipc::ScreencastRegistry> {
        &self.registry
    }

    #[cfg(test)]
    pub(crate) fn new_for_test() -> Self {
        let (sender, _source) = channel::channel();
        let registry = Arc::new(ipc::ScreencastRegistry::new(sender.clone()));
        Self {
            sender,
            active_targets: std::cell::RefCell::new(Vec::new()),
            outputs: Arc::new(Mutex::new(Vec::new())),
            windows: Arc::new(Mutex::new(HashMap::new())),
            registry,
            chooser: Default::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn has_window(&self, id: u64) -> bool {
        self.windows.lock().unwrap().contains_key(&id)
    }

    #[cfg(test)]
    pub(crate) fn window_size(&self, id: u64) -> Option<(u32, u32)> {
        self.windows
            .lock()
            .unwrap()
            .get(&id)
            .map(|window| (window.width, window.height))
    }
}

impl Tide {
    /// Starts screencasting with the frame cap from the loaded config.
    pub(crate) fn init_screencast(&mut self, loop_handle: &LoopHandle<'static, Tide>) {
        set_configured_max_fps(self.config.screencast.max_fps);
        let (signals, signal_queue) =
            mpsc::sync_channel(crate::tide_core::global_shortcuts::SIGNAL_QUEUE);
        self.global_shortcuts.attach_portal(signals);
        self.screencast = init(loop_handle, self.space.outputs(), signal_queue);
    }

    /// The size a window stream negotiates: exactly the buffer a capture of
    /// it fills (`window_capture_target`), the window with its popups and
    /// shadow margins at its output's scale. `None` for a window too large
    /// to capture, which is then left out of the list.
    pub(crate) fn screencast_window_snapshot(&self, surface: &WlSurface) -> Option<WindowSnapshot> {
        let id = *self.foreign_toplevel_numeric_ids.get(surface)?;
        let (output, size) = self.window_capture_target(surface)?;
        // `window_capture_size` keeps both edges between 1 and its cap.
        Some(WindowSnapshot {
            id,
            width: size.w as u32,
            height: size.h as u32,
            refresh_mhz: stream_rate::output_refresh_mhz(&output),
        })
    }

    /// Rebuilds the cross-thread window list used by Mutter `RecordWindow`.
    /// Called from the xdg commit lifecycle so map, unmap, and resize all
    /// become visible before a portal starts a stream.
    pub(crate) fn refresh_screencast_windows(&self) {
        let Some(screencast) = &self.screencast else {
            return;
        };
        let windows = self
            .foreign_toplevels
            .keys()
            .filter_map(|surface| self.screencast_window_snapshot(surface))
            .map(|snapshot| (snapshot.id, snapshot))
            .collect();
        screencast.refresh_windows(windows);
    }

    /// Updates one mapped window after a commit to it or to one of its
    /// popups. Map and unmap still rebuild the keyed snapshot because
    /// membership changed; resize/content commits only replace this entry.
    pub(crate) fn refresh_screencast_window(&self, surface: &WlSurface) {
        let Some(screencast) = &self.screencast else {
            return;
        };
        if self.mapped_toplevel_window(surface).is_none() {
            return;
        }
        let Some(&id) = self.foreign_toplevel_numeric_ids.get(surface) else {
            return;
        };
        match self.screencast_window_snapshot(surface) {
            Some(snapshot) => screencast.refresh_window(snapshot),
            None => screencast.forget_window(id),
        }
    }
}

/// Registers the event channel with the event loop and spawns the DBus
/// service thread (a single DBus connection thread, matching niri's own
/// `try_start` shape per AGENT.md). The PipeWire thread starts lazily on
/// the first actual screencast session request instead, not here, since
/// there is no reason to hold a PipeWire connection open with zero
/// active casts.
pub fn init<'a>(
    loop_handle: &LoopHandle<'static, Tide>,
    outputs: impl IntoIterator<Item = &'a Output>,
    shortcut_signals: mpsc::Receiver<crate::tide_core::global_shortcuts::PortalSignal>,
) -> Option<ScreencastState> {
    let (sender, source) = channel::channel();
    if let Err(err) = loop_handle.insert_source(source, |event, _, state: &mut Tide| {
        let channel::Event::Msg(event) = event else {
            return;
        };
        match event {
            ScreencastEvent::FrameRequested { source, target } => match source {
                ScreencastSource::Output(name) => {
                    let output = state
                        .space
                        .outputs()
                        .find(|candidate| candidate.name() == name)
                        .cloned();
                    if let Some(output) = output {
                        state.queue_screencast_frame(output, target);
                    } else {
                        // The monitor is off or unplugged. Keep the stream and
                        // its last frame; capture resumes when a connector with
                        // this name returns (a different mode still ends the
                        // stream in the PipeWire thread).
                        target.skip();
                    }
                }
                ScreencastSource::Window(id) => {
                    let surface = state.foreign_toplevel_numeric_ids.iter().find_map(
                        |(surface, candidate)| (*candidate == id).then(|| surface.clone()),
                    );
                    if let Some(surface) = surface {
                        if let Some(output) = state.capture_output_for_screencast(&surface) {
                            state.queue_window_screencast_frame(output, surface, target);
                        } else {
                            target.close();
                        }
                    } else {
                        target.close();
                    }
                }
            },
            ScreencastEvent::PickSource {
                source_types,
                app_id,
                restore,
                response,
            } => state.open_screencast_picker(source_types, app_id, restore, response),
            ScreencastEvent::ChooserFinished { token, result } => {
                state.finish_screencast_chooser(token, result)
            }
            ScreencastEvent::DmabufFrameRequested {
                source,
                dmabuf,
                draw_cursor,
                done,
            } => {
                use crate::capture::{CaptureCompletion, PendingCapture};
                let target = match source {
                    ScreencastSource::Output(name) => state
                        .space
                        .outputs()
                        .find(|output| output.name() == name)
                        .cloned()
                        .map(|output| (output, None)),
                    ScreencastSource::Window(id) => state
                        .foreign_toplevel_numeric_ids
                        .iter()
                        .find_map(|(surface, candidate)| {
                            (*candidate == id).then(|| surface.clone())
                        })
                        .and_then(|surface| {
                            state
                                .capture_output_for_screencast(&surface)
                                .map(|output| (output, Some(surface)))
                        }),
                };
                let Some((output, window)) = target else {
                    let _ = done.send(false);
                    return;
                };
                if window.is_none() && state.config.has_layer_capture_exclusions() {
                    let _ = done.send(false);
                    return;
                }
                state.queue_capture(PendingCapture {
                    client_id: None,
                    output,
                    window,
                    draw_cursor,
                    region: None,
                    completion: CaptureCompletion::PipewireDmabuf { dmabuf, done },
                });
            }
            ScreencastEvent::SessionStarted(info) => ipc::handle_session_started(state, info),
            ScreencastEvent::SessionStopped(info) => ipc::handle_session_stopped(state, info),
            ScreencastEvent::GlobalShortcuts(request) => {
                state.handle_global_shortcuts_request(request)
            }
        }
    }) {
        tracing::warn!(%err, "Failed to register screencast compositor channel");
        return None;
    }

    let registry = Arc::new(ipc::ScreencastRegistry::new(sender.clone()));
    let state = ScreencastState {
        sender,
        active_targets: Default::default(),
        outputs: Arc::new(Mutex::new(Vec::new())),
        windows: Arc::new(Mutex::new(HashMap::new())),
        registry,
        chooser: Default::default(),
    };
    state.refresh_outputs(outputs);
    dbus::spawn(
        state.outputs.clone(),
        state.windows.clone(),
        state.sender.clone(),
        state.registry.clone(),
        shortcut_signals,
    );
    Some(state)
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
