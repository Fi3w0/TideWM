//! PipeWire producer for monitor and per-window screencasts.
//!
//! Offers mapped MemFd BGRA video. The process callback also handles DMA-BUF
//! allocations if a future format-negotiation path supplies them.
//! PipeWire-owned DMA-BUF fds are duplicated and sent to the compositor for
//! direct GL rendering with an explicit completion fence; SHM continues to
//! copy the newest owned BGRA readback. No GL, Wayland, or `Tide` value
//! crosses into this thread.
//!
//! A daemon loss or incompatible size change ends the worker. Reusing the
//! same public stream while silently creating a new PipeWire node would
//! strand consumers on the old node id; callers observe `is_alive == false`
//! and perform a normal Start that publishes the replacement id.

use std::{
    os::fd::BorrowedFd,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use pipewire as pw;
use pw::{properties::properties, spa};
use spa::pod::Pod;

use super::{FrameTarget, ScreencastEvent, ScreencastFrame, ScreencastSource};

/// Publish only a complete captured frame. A requested capture is asynchronous;
/// until it arrives, a zero-sized chunk tells the consumer no image is ready.
/// Validate every row before writing so malformed/truncated frames cannot
/// publish partly initialized video, while valid black images remain valid.
fn copy_shm_frame(
    frame: Option<&ScreencastFrame>,
    width: u32,
    height: u32,
    destination: &mut [u8],
) -> usize {
    let Some(frame) = frame else {
        return 0;
    };
    if width == 0 || height == 0 || frame.width != width || frame.height != height {
        return 0;
    }
    let Some(row_bytes) = (width as usize).checked_mul(4) else {
        return 0;
    };
    let stride = frame.stride as usize;
    let Some(total_bytes) = row_bytes.checked_mul(height as usize) else {
        return 0;
    };
    let Some(source_bytes) = (height as usize - 1)
        .checked_mul(stride)
        .and_then(|offset| offset.checked_add(row_bytes))
    else {
        return 0;
    };
    if stride < row_bytes || source_bytes > frame.pixels.len() || total_bytes > destination.len() {
        return 0;
    }
    for row in 0..height as usize {
        let source = row * stride;
        let target = row * row_bytes;
        destination[target..target + row_bytes]
            .copy_from_slice(&frame.pixels[source..source + row_bytes]);
    }
    total_bytes
}

// One source of truth for the fixed format offered below and its producer
// clock. This is the stream's negotiated rate, not an output refresh rate.
const STREAM_FRAMERATE: u32 = 30;

/// Wait until the next frame boundary measured from a fixed stream epoch.
/// Round upwards to nanoseconds so a boundary is never retriggered early.
/// Missed frames are skipped in constant time, without a catch-up burst.
/// The byte size and row stride of one ARGB8888 MemFd buffer, as the `i32`
/// values `SPA_PARAM_BUFFERS` carries. The arithmetic saturates instead of
/// overflowing: an overflow would panic inside a C callback in debug builds.
/// Real sizes are far below `i32::MAX`.
fn memfd_buffer_layout(width: u32, height: u32) -> (i32, i32) {
    let stride = u64::from(width) * 4;
    let size = stride.saturating_mul(u64::from(height));
    (
        i32::try_from(size).unwrap_or(i32::MAX),
        i32::try_from(stride).unwrap_or(i32::MAX),
    )
}

fn next_frame_delay(elapsed: Duration) -> Duration {
    crate::frame_clock::next_frame_delay(
        elapsed,
        std::num::NonZeroU32::new(STREAM_FRAMERATE * 1_000).expect("stream rate is nonzero"),
    )
}

#[derive(Clone, Copy)]
struct BuffersProperty(u32);

impl BuffersProperty {
    fn as_raw(self) -> u32 {
        self.0
    }
}

pub(super) struct StreamHandle {
    stop: mpsc::Sender<()>,
    worker: Option<JoinHandle<()>>,
    alive: Arc<AtomicBool>,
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
}

pub(super) fn start(
    source: ScreencastSource,
    width: u32,
    height: u32,
    draw_cursor: bool,
    compositor: smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
) -> Result<(StreamHandle, u32), String> {
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let (stop, stop_rx) = mpsc::channel();
    let alive = Arc::new(AtomicBool::new(true));
    let alive_for_worker = alive.clone();
    let thread_name = match &source {
        ScreencastSource::Output(output) => format!("screencast-pw-{output}"),
        ScreencastSource::Window(id) => format!("screencast-pw-window-{id}"),
    };
    let worker = std::thread::Builder::new()
        .name(thread_name.clone())
        .spawn(move || {
            struct MarkStopped(Arc<AtomicBool>);
            impl Drop for MarkStopped {
                fn drop(&mut self) {
                    self.0.store(false, Ordering::Release);
                }
            }
            let _mark_stopped = MarkStopped(alive_for_worker);
            if let Err(err) = run(
                source,
                width,
                height,
                draw_cursor,
                compositor,
                stop_rx,
                started_tx.clone(),
            ) {
                let _ = started_tx.send(Err(err));
            }
        })
        .map_err(|err| err.to_string())?;

    match started_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(node_id)) => Ok((
            StreamHandle {
                stop,
                worker: Some(worker),
                alive,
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

/// How one connection cycle ended. `DaemonLost` is retried with a fresh
/// connection; `Stopped` is final.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectionOutcome {
    Stopped,
    DaemonLost,
}

fn run(
    source: ScreencastSource,
    width: u32,
    height: u32,
    draw_cursor: bool,
    compositor: smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
    stop: mpsc::Receiver<()>,
    started: mpsc::SyncSender<Result<u32, String>>,
) -> Result<(), String> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(|err| err.to_string())?;
    match run_connection(
        &mainloop,
        source,
        width,
        height,
        draw_cursor,
        &compositor,
        &stop,
        &started,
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
    draw_cursor: bool,
    compositor: &smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
    stop: &mpsc::Receiver<()>,
    started: &mpsc::SyncSender<Result<u32, String>>,
) -> Result<ConnectionOutcome, String> {
    let context = pw::context::ContextRc::new(mainloop, None).map_err(|err| err.to_string())?;
    let core = context.connect_rc(None).map_err(|err| err.to_string())?;
    let target = FrameTarget::new(draw_cursor);
    let node_name = match &source {
        ScreencastSource::Output(output) => format!("tidewm-screencast-{output}"),
        ScreencastSource::Window(id) => format!("tidewm-screencast-window-{id}"),
    };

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

    let started_for_listener = started.clone();
    let source_for_process = source.clone();
    let target_for_process = target.clone();
    let compositor_for_process = compositor.clone();
    let _listener = stream
        .add_local_listener::<()>()
        .state_changed(move |stream, _, _, new| match new {
            pw::stream::StreamState::Paused | pw::stream::StreamState::Streaming => {
                let node_id = stream.node_id();
                if node_id != pw::constants::ID_ANY {
                    let _ = started_for_listener.try_send(Ok(node_id));
                }
            }
            pw::stream::StreamState::Error(err) => {
                let _ = started_for_listener.try_send(Err(err));
            }
            _ => {}
        })
        .param_changed(move |stream, _, id, param| {
            if id != spa::param::ParamType::Format.as_raw() || param.is_none() {
                return;
            }
            // The generic PipeWire allocator cannot provide DMA-BUFs for this
            // stream. Advertise MemFd only; DMA-BUF requires TideWM to allocate
            // and export buffers from its GBM device.
            let memfd_mask = 1i32 << spa::buffer::DataType::MemFd.as_raw();
            let (memfd_size, memfd_stride) = memfd_buffer_layout(width, height);
            let buffers = pw::spa::pod::object!(
                pw::spa::utils::SpaTypes::ObjectParamBuffers,
                pw::spa::param::ParamType::Buffers,
                pw::spa::pod::property!(BuffersProperty(1), Int, 4i32),
                pw::spa::pod::property!(BuffersProperty(2), Int, 1i32),
                pw::spa::pod::property!(BuffersProperty(3), Int, memfd_size),
                pw::spa::pod::property!(BuffersProperty(4), Int, memfd_stride),
                pw::spa::pod::property!(
                    BuffersProperty(6),
                    pw::spa::pod::Value::Choice(pw::spa::pod::ChoiceValue::Int(
                        pw::spa::utils::Choice(
                            pw::spa::utils::ChoiceFlags::empty(),
                            pw::spa::utils::ChoiceEnum::Flags {
                                default: memfd_mask,
                                flags: vec![memfd_mask],
                            },
                        ),
                    ))
                ),
            );
            let Ok(serialized) = pw::spa::pod::serialize::PodSerializer::serialize(
                std::io::Cursor::new(Vec::new()),
                &pw::spa::pod::Value::Object(buffers),
            ) else {
                return;
            };
            let bytes = serialized.0.into_inner();
            if let Some(pod) = Pod::from_bytes(&bytes) {
                let _ = stream.update_params(&mut [pod]);
            }
        })
        .process(move |stream, _| {
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };
            let Some(data) = buffer.datas_mut().first_mut() else {
                return;
            };
            // PipeWire reuses buffers and their chunk metadata. Mark this
            // one empty before any fallible branch; only a completed DMA-BUF
            // render or SHM copy below publishes a non-zero size.
            *data.chunk_mut().size_mut() = 0;
            let expected_stride = width as usize * 4;

            if data.type_() == spa::buffer::DataType::DmaBuf && data.fd() >= 0 {
                // Honor allocator-provided row padding; use packed stride only
                // when the chunk does not report one.
                let stride = match data.chunk().stride() {
                    stride if stride > 0 => stride as u32,
                    _ => expected_stride as u32,
                };
                // SAFETY: PipeWire owns this fd for at least the duration of
                // the process callback. Duplicate it before sending the
                // buffer to the compositor thread.
                let borrowed = unsafe { BorrowedFd::borrow_raw(data.fd()) };
                if let Ok(fd) = borrowed.try_clone_to_owned() {
                    let mut builder = smithay::backend::allocator::dmabuf::Dmabuf::builder(
                        (width as i32, height as i32),
                        smithay::backend::allocator::Fourcc::Argb8888,
                        smithay::backend::allocator::Modifier::Linear,
                        smithay::backend::allocator::dmabuf::DmabufFlags::empty(),
                    );
                    if builder.add_plane(fd, data.as_raw().mapoffset, stride) {
                        if let Some(dmabuf) = builder.build() {
                            let (done_tx, done_rx) = mpsc::sync_channel(1);
                            let sent = compositor_for_process
                                .send(ScreencastEvent::DmabufFrameRequested {
                                    source: source_for_process.clone(),
                                    dmabuf,
                                    draw_cursor,
                                    done: done_tx,
                                })
                                .is_ok();
                            if sent && done_rx.recv_timeout(Duration::from_millis(100)) == Ok(true)
                            {
                                let size = (stride as usize).saturating_mul(height as usize);
                                let chunk = data.chunk_mut();
                                *chunk.offset_mut() = 0;
                                *chunk.stride_mut() = stride as i32;
                                *chunk.size_mut() = size as u32;
                                return;
                            }
                        }
                    }
                }
                return;
            }

            target_for_process.request(&compositor_for_process, &source_for_process);
            let Some(destination) = data.data() else {
                return;
            };

            // Clone only the Arc while holding the cross-thread lock; copying
            // a full frame must never stall the compositor's replacement of
            // the latest slot.
            let frame = target_for_process.frame.lock().unwrap().clone();
            if frame
                .as_ref()
                .is_some_and(|frame| frame.width != width || frame.height != height)
            {
                // PipeWire negotiated a fixed size for this node. Continuing
                // after an output modeset would produce an endless black
                // stream and request needless captures forever; disconnect
                // this node so the session can be started again at the fresh
                // dimensions.
                target_for_process.close();
            }
            let written = copy_shm_frame(frame.as_deref(), width, height, destination);
            let chunk = data.chunk_mut();
            *chunk.offset_mut() = 0;
            *chunk.stride_mut() = expected_stride as i32;
            *chunk.size_mut() = written as u32;
        })
        .register()
        .map_err(|err| err.to_string())?;

    fn format_properties(width: u32, height: u32) -> Vec<pw::spa::pod::Property> {
        vec![
            pw::spa::pod::property!(
                pw::spa::param::format::FormatProperties::MediaType,
                Id,
                pw::spa::param::format::MediaType::Video
            ),
            pw::spa::pod::property!(
                pw::spa::param::format::FormatProperties::MediaSubtype,
                Id,
                pw::spa::param::format::MediaSubtype::Raw
            ),
            pw::spa::pod::property!(
                pw::spa::param::format::FormatProperties::VideoFormat,
                Id,
                pw::spa::param::video::VideoFormat::BGRA
            ),
            pw::spa::pod::property!(
                pw::spa::param::format::FormatProperties::VideoSize,
                Rectangle,
                pw::spa::utils::Rectangle { width, height }
            ),
            pw::spa::pod::property!(
                pw::spa::param::format::FormatProperties::VideoFramerate,
                Fraction,
                pw::spa::utils::Fraction {
                    num: STREAM_FRAMERATE,
                    denom: 1
                }
            ),
        ]
    }

    // Omitting a modifier advertises the format as SHM/MemFd-only.
    let format_plain = pw::spa::pod::Object {
        type_: pw::spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: pw::spa::param::ParamType::EnumFormat.as_raw(),
        properties: format_properties(width, height),
    };
    let plain_values = pw::spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &pw::spa::pod::Value::Object(format_plain),
    )
    .map_err(|err| err.to_string())?
    .0
    .into_inner();
    let mut params = [Pod::from_bytes(&plain_values).ok_or("invalid serialized video format")?];
    stream
        .connect(
            spa::utils::Direction::Output,
            None,
            pw::stream::StreamFlags::DRIVER | pw::stream::StreamFlags::MAP_BUFFERS,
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
            next_trigger = now + next_frame_delay(now.saturating_duration_since(frame_epoch));
        }
        if Instant::now() >= deadline && stream.node_id() == pw::constants::ID_ANY {
            let _ = started.try_send(Err("PipeWire did not assign a node id".into()));
            return Err("PipeWire did not assign a node id".into());
        }
    }
}

#[cfg(test)]
mod cadence_tests {
    use super::*;

    #[test]
    fn memfd_buffer_sizes_saturate_instead_of_overflowing() {
        assert_eq!(memfd_buffer_layout(1920, 1080), (1920 * 1080 * 4, 1920 * 4));
        assert_eq!(memfd_buffer_layout(0, 0), (0, 0));
        assert_eq!(memfd_buffer_layout(20_000, 30_000), (i32::MAX, 80_000));
        assert_eq!(
            memfd_buffer_layout(u32::MAX, u32::MAX),
            (i32::MAX, i32::MAX)
        );
    }

    #[test]
    fn missing_or_incomplete_capture_never_publishes_video_or_changes_pixels() {
        let mut destination = [0xa5; 16];
        assert_eq!(copy_shm_frame(None, 2, 2, &mut destination), 0);
        for (width, height, stride, len) in [
            (3, 2, 12, 24),
            (2, 3, 8, 24),
            (2, 2, 7, 16),
            (2, 2, 8, 15),
            (u32::MAX, u32::MAX, u32::MAX, 0),
        ] {
            let frame = ScreencastFrame {
                pixels: vec![1; len],
                width,
                height,
                stride,
            };
            assert_eq!(copy_shm_frame(Some(&frame), 2, 2, &mut destination), 0);
            assert_eq!(destination, [0xa5; 16]);
        }
        let frame = ScreencastFrame {
            pixels: vec![1; 16],
            width: 2,
            height: 2,
            stride: 8,
        };
        assert_eq!(
            copy_shm_frame(Some(&frame), 2, 2, &mut destination[..15]),
            0
        );
        assert_eq!(destination, [0xa5; 16]);
        assert_eq!(copy_shm_frame(Some(&frame), 0, 2, &mut destination), 0);
    }

    #[test]
    fn complete_capture_copies_padded_rows_and_accepts_real_black_images() {
        let frame = ScreencastFrame {
            pixels: vec![
                1, 2, 3, 4, 5, 6, 7, 8, 99, 99, 99, 99, 9, 10, 11, 12, 13, 14, 15, 16,
            ],
            width: 2,
            height: 2,
            stride: 12,
        };
        let mut destination = [0xa5; 20];
        assert_eq!(copy_shm_frame(Some(&frame), 2, 2, &mut destination), 16);
        assert_eq!(
            destination[..16],
            [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
        );
        assert_eq!(destination[16..], [0xa5; 4]);
        let black = ScreencastFrame {
            pixels: vec![0; 16],
            width: 2,
            height: 2,
            stride: 8,
        };
        assert_eq!(copy_shm_frame(Some(&black), 2, 2, &mut destination), 16);
        assert_eq!(destination[..16], [0; 16]);
    }

    #[test]
    fn rational_frame_grid_does_not_accumulate_rounding_or_work_time() {
        let mut deadline = Duration::ZERO;
        for frame in 1..=300 {
            // Simulate producer work after each deadline, without sleeping.
            let completed = deadline + Duration::from_millis(2);
            deadline = completed + next_frame_delay(completed);
            assert_eq!(
                deadline.as_nanos(),
                (frame * 1_000_000_000_u128).div_ceil(u128::from(STREAM_FRAMERATE))
            );
        }
        assert_eq!(deadline, Duration::from_secs(10));
    }

    #[test]
    fn overdue_frames_skip_to_a_future_boundary_without_a_burst() {
        for elapsed in [
            Duration::ZERO,
            Duration::from_millis(534),
            Duration::from_secs(60 * 60 * 24 * 365),
            Duration::new(u64::MAX, 999_999_999),
        ] {
            let delay = next_frame_delay(elapsed);
            assert!(!delay.is_zero());
            assert!(
                delay
                    <= Duration::from_nanos(
                        1_000_000_000_u64.div_ceil(u64::from(STREAM_FRAMERATE))
                    )
            );
        }
        let elapsed = Duration::from_millis(534);
        assert_eq!(
            elapsed + next_frame_delay(elapsed),
            Duration::from_nanos(566_666_667)
        );
    }
}
