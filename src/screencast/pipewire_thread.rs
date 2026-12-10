//! PipeWire producer for monitor and per-window screencasts.
//!
//! Offers BGRA video as DMA-BUF in the render GPU's modifiers and as MemFd,
//! and allocates the negotiated buffers itself (`stream_buffers`). A
//! DMA-BUF is sent to the compositor, which renders the capture straight
//! into it and answers after the GL fence; MemFd copies the newest owned
//! BGRA readback. No GL, Wayland, or `Tide` value crosses into this thread.
//!
//! A daemon loss or incompatible size change ends the worker. Reusing the
//! same public stream while silently creating a new PipeWire node would
//! strand consumers on the old node id; callers observe `is_alive == false`
//! and perform a normal Start that publishes the replacement id.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc, Arc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use pipewire as pw;
use pw::{properties::properties, spa};

use super::{
    dmabuf_caps,
    stream_buffers::BufferPool,
    stream_format::{self, StreamShape},
    stream_pods,
    stream_process::FrameProducer,
    stream_rate::StreamRate,
    stream_rate_pod,
    stream_retarget::Retargeter,
    CursorMode, FrameTarget, ScreencastEvent, ScreencastSource,
};

/// Wait until the next frame boundary measured from a fixed stream epoch.
/// Round upwards to nanoseconds so a boundary is never retriggered early.
/// Missed frames are skipped in constant time, without a catch-up burst.
fn next_frame_delay(elapsed: Duration, millihertz: std::num::NonZeroU32) -> Duration {
    crate::frame_clock::next_frame_delay(elapsed, millihertz)
}

pub(super) struct StreamHandle {
    stop: mpsc::Sender<()>,
    worker: Option<JoinHandle<()>>,
    alive: Arc<AtomicBool>,
    /// The node's PipeWire `object.serial`, when the daemon reported one.
    serial: Option<u64>,
}

impl Drop for StreamHandle {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl StreamHandle {
    pub(super) fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    pub(super) fn alive_flag(&self) -> Arc<AtomicBool> {
        self.alive.clone()
    }

    /// Unlike the node id, a serial is never reused by the daemon.
    pub(super) fn serial(&self) -> Option<u64> {
        self.serial
    }
}

pub(super) fn start(
    source: ScreencastSource,
    width: u32,
    height: u32,
    cursor_mode: CursorMode,
    rate: StreamRate,
    compositor: smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
    on_exit: super::ipc::ExitSlot,
) -> Result<(StreamHandle, u32), String> {
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let (stop, stop_rx) = mpsc::channel();
    let alive = Arc::new(AtomicBool::new(true));
    let alive_for_worker = alive.clone();
    let target = FrameTarget::new(cursor_mode);
    let target_for_worker = target.clone();
    on_exit.set_control(target);
    let on_resize = on_exit.clone();
    let thread_name = format!("screencast-pw-{}", source.tag());
    let worker = std::thread::Builder::new()
        .name(thread_name.clone())
        .spawn(move || {
            struct MarkStopped {
                alive: Arc<AtomicBool>,
                on_exit: super::ipc::ExitSlot,
            }
            impl Drop for MarkStopped {
                fn drop(&mut self) {
                    self.alive.store(false, Ordering::SeqCst);
                    self.on_exit.clear();
                }
            }
            let _mark_stopped = MarkStopped {
                alive: alive_for_worker,
                on_exit,
            };
            if let Err(err) = run(
                source,
                width,
                height,
                cursor_mode,
                rate,
                compositor,
                stop_rx,
                started_tx.clone(),
                target_for_worker,
                on_resize,
            ) {
                let _ = started_tx.send(Err(err));
            }
        })
        .map_err(|err| err.to_string())?;

    match started_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok((node_id, serial))) => Ok((
            StreamHandle {
                stop,
                worker: Some(worker),
                alive,
                serial,
            },
            node_id,
        )),
        Ok(Err(err)) => {
            let _ = stop.send(());
            let _ = worker.join();
            Err(err)
        }
        Err(_) => {
            // Do not join here: initialization may still be blocked inside a
            // PipeWire call and the public five-second timeout must remain a
            // real bound. Once initialization returns, the queued stop (or a
            // disconnected receiver) makes the worker exit immediately.
            //
            // Dropping `worker` at this point would just detach the thread
            // rather than stop it, silently leaking it (and the cloned
            // `compositor` channel sender it holds) for however long the
            // stuck PipeWire call takes to return, if it ever does, with no
            // way to tell it ever happened. Hand the join off to a
            // throwaway reaper thread instead: it does nothing but block on
            // `worker.join()` and log the outcome, so the leak is at worst
            // one idle waiting thread instead of an invisible one, and
            // becomes observable if the worker does eventually unblock.
            let _ = stop.send(());
            if std::thread::Builder::new()
                .name(format!("{thread_name}-reaper"))
                .spawn(move || match worker.join() {
                    Ok(()) => tracing::debug!(
                        thread = %thread_name,
                        "Timed-out PipeWire startup worker exited after the fact"
                    ),
                    Err(_) => tracing::warn!(
                        thread = %thread_name,
                        "Timed-out PipeWire startup worker panicked"
                    ),
                })
                .is_err()
            {
                tracing::warn!(
                    "Failed to spawn PipeWire startup reaper; worker thread is leaked untracked"
                );
            }
            Err("timed out creating PipeWire stream".into())
        }
    }
}

/// A bound node: its id and, when reported, its `object.serial`.
type StartedNode = (u32, Option<u64>);

/// How one connection cycle ended. `DaemonLost` is retried with a fresh
/// connection; `Stopped` is final.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectionOutcome {
    Stopped,
    DaemonLost,
}

#[allow(clippy::too_many_arguments)]
fn run(
    source: ScreencastSource,
    width: u32,
    height: u32,
    cursor_mode: CursorMode,
    rate: StreamRate,
    compositor: smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
    stop: mpsc::Receiver<()>,
    started: mpsc::SyncSender<Result<StartedNode, String>>,
    target: FrameTarget,
    on_resize: super::ipc::ExitSlot,
) -> Result<(), String> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(|err| err.to_string())?;
    match run_connection(
        &mainloop,
        source,
        width,
        height,
        cursor_mode,
        rate,
        &compositor,
        &stop,
        &started,
        target,
        on_resize,
    )? {
        ConnectionOutcome::Stopped => Ok(()),
        ConnectionOutcome::DaemonLost => {
            Err("PipeWire connection lost; start a replacement stream".into())
        }
    }
}

/// One full connection cycle: core + stream + negotiation, then the
/// trigger loop. Returns `DaemonLost` when the daemon dies (a core error
/// event, or the loop reporting a fatal fd error), so the caller can
/// reconnect with fresh objects -- PipeWire objects are single-use once
/// their core is gone.
#[allow(clippy::too_many_arguments)]
fn run_connection(
    mainloop: &pw::main_loop::MainLoopRc,
    source: ScreencastSource,
    width: u32,
    height: u32,
    cursor_mode: CursorMode,
    rate: StreamRate,
    compositor: &smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
    stop: &mpsc::Receiver<()>,
    started: &mpsc::SyncSender<Result<StartedNode, String>>,
    target: FrameTarget,
    on_resize: super::ipc::ExitSlot,
) -> Result<ConnectionOutcome, String> {
    let context = pw::context::ContextRc::new(mainloop, None).map_err(|err| err.to_string())?;
    let core = context.connect_rc(None).map_err(|err| err.to_string())?;
    let node_name = format!("tidewm-screencast-{}", source.tag());

    // A dead daemon surfaces as a core error event (fatal, non-recoverable
    // per the pw_core spec) or as the loop's own fd failing. Either one
    // flips this flag and ends the cycle so the caller reconnects. Kept
    // alive for the whole cycle by the `_core_listener` binding.
    let daemon_lost = Arc::new(AtomicBool::new(false));
    let daemon_lost_for_cb = daemon_lost.clone();
    let _core_listener = core
        .add_listener_local()
        .error(move |id, seq, res, message| {
            tracing::warn!(id, seq, res, %message, "PipeWire core error event");
            daemon_lost_for_cb.store(true, Ordering::Release);
        })
        .register();

    let stream = pw::stream::StreamBox::new(
        &core,
        "TideWM monitor capture",
        properties! {
            *pw::keys::NODE_NAME => node_name,
            *pw::keys::MEDIA_TYPE => "Video",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::MEDIA_ROLE => "Screen",
            *pw::keys::MEDIA_CLASS => "Video/Source",
        },
    )
    .map_err(|err| err.to_string())?;

    // The shape and source change when the stream is retargeted; everything
    // below reads them through these cells on this one thread.
    let shape = Rc::new(Cell::new(StreamShape {
        width,
        height,
        rate,
        cursor_meta: cursor_mode == CursorMode::Metadata,
    }));
    let current_source = Rc::new(RefCell::new(source.clone()));
    let export = dmabuf_caps::for_source(&source);
    let pool = Rc::new(RefCell::new(BufferPool::new(
        export.as_deref(),
        width,
        height,
    )));
    let started_for_listener = started.clone();
    let pool_for_format = pool.clone();
    let pool_for_add = pool.clone();
    let pool_for_remove = pool.clone();
    let mut producer = FrameProducer::new(
        current_source.clone(),
        target.clone(),
        compositor.clone(),
        pool.clone(),
        shape.clone(),
    );
    let mut retargeter = Retargeter::new(
        current_source,
        shape.clone(),
        pool.clone(),
        target.clone(),
        on_resize,
    );
    let shape_for_format = shape.clone();
    let shape_for_add = shape.clone();
    // Producer rate in millihertz: the limit until a format is negotiated,
    // then what the client chose. Written by `param_changed`, read by the
    // trigger loop below; both run on this thread.
    let pace_mhz = Arc::new(AtomicU32::new(rate.initial_pace_mhz().get()));
    let pace_for_format = pace_mhz.clone();
    let _listener = stream
        .add_local_listener::<()>()
        .state_changed(move |stream, _, _, new| match new {
            pw::stream::StreamState::Paused | pw::stream::StreamState::Streaming => {
                let node_id = stream.node_id();
                if node_id != pw::constants::ID_ANY {
                    // PipeWire copies the bound global's properties, serial
                    // included, onto the stream before it reports Paused.
                    // `PW_KEY_OBJECT_SERIAL`, spelled out: the crate gates
                    // its constant behind a newer feature than TideWM's.
                    let serial = stream
                        .properties()
                        .get("object.serial")
                        .and_then(|serial| serial.parse::<u64>().ok());
                    tracing::debug!(node_id, ?serial, "Screencast PipeWire node bound");
                    let _ = started_for_listener.try_send(Ok((node_id, serial)));
                }
            }
            pw::stream::StreamState::Error(err) => {
                let _ = started_for_listener.try_send(Err(err));
            }
            _ => {}
        })
        .param_changed(move |stream, _, id, param| {
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }
            let Some(param) = param else {
                return;
            };
            if let Some((framerate, max_framerate)) = stream_rate_pod::negotiated_rates(param) {
                let pace = rate.pace_mhz(framerate, max_framerate);
                pace_for_format.store(pace.get(), Ordering::Release);
                tracing::debug!(mhz = pace.get(), "Screencast format negotiated");
            }
            stream_format::format_changed(stream, &pool_for_format, param, shape_for_format.get());
        })
        .add_buffer(move |stream, _, buffer| {
            // SAFETY: `buffer` is the live buffer of this `add_buffer` event.
            let added = unsafe { pool_for_add.borrow_mut().add(buffer) };
            if let Err(err) = added {
                stream_format::fall_back(stream, &pool_for_add, shape_for_add.get(), &err);
            }
        })
        .remove_buffer(move |_, _, buffer| {
            // SAFETY: `buffer` is the live buffer of this `remove_buffer` event.
            unsafe { pool_for_remove.borrow_mut().remove(buffer) };
        })
        .process(move |stream, _| producer.process(stream))
        .register()
        .map_err(|err| err.to_string())?;

    // The stream allocates its own buffers so a DMA-BUF comes from the
    // render GPU; shared memory is always offered after it.
    let format_bytes = stream_pods::serialize_all(stream_pods::offered_formats(
        width,
        height,
        rate,
        pool.borrow().modifiers(),
    ));
    let mut params = stream_pods::as_pods(&format_bytes);
    if params.is_empty() {
        return Err("invalid serialized video format".into());
    }
    stream
        .connect(
            spa::utils::Direction::Output,
            None,
            pw::stream::StreamFlags::DRIVER | pw::stream::StreamFlags::ALLOC_BUFFERS,
            &mut params,
        )
        .map_err(|err| err.to_string())?;

    let deadline = Instant::now() + Duration::from_secs(5);
    // DRIVER streams must trigger each graph cycle. `is_driving()` limits this
    // to an actively linked consumer.
    let frame_epoch = Instant::now();
    let mut next_trigger = frame_epoch;
    loop {
        if target.is_closed() {
            return Ok(ConnectionOutcome::Stopped);
        }
        retargeter.poll(&stream);
        match stop.try_recv() {
            Ok(()) | Err(mpsc::TryRecvError::Disconnected) => {
                return Ok(ConnectionOutcome::Stopped);
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if daemon_lost.load(Ordering::Acquire) {
            return Ok(ConnectionOutcome::DaemonLost);
        }
        let wait = next_trigger
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(50));
        if mainloop.loop_().iterate(pw::loop_::Timeout::Finite(wait)) < 0 {
            // The loop's own socket failed (typically EPIPE when the
            // daemon dies). The core error event above is the other
            // signal; either way the connection is unrecoverable.
            return Ok(ConnectionOutcome::DaemonLost);
        }
        if daemon_lost.load(Ordering::Acquire) {
            return Ok(ConnectionOutcome::DaemonLost);
        }
        if Instant::now() >= next_trigger {
            if stream.is_driving() {
                let _ = stream.trigger_process();
            }
            let now = Instant::now();
            let pace = std::num::NonZeroU32::new(pace_mhz.load(Ordering::Acquire))
                .unwrap_or(rate.initial_pace_mhz());
            next_trigger = now + next_frame_delay(now.saturating_duration_since(frame_epoch), pace);
        }
        if Instant::now() >= deadline && stream.node_id() == pw::constants::ID_ANY {
            let _ = started.try_send(Err("PipeWire did not assign a node id".into()));
            return Err("PipeWire did not assign a node id".into());
        }
    }
}

#[cfg(test)]
#[path = "pipewire_thread_tests.rs"]
mod cadence_tests;
