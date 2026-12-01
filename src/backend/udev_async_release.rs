//! Gives a tearing client back the buffer the arming frame left with
//! `DrmCompositor`.
//!
//! While async flips run, `DrmCompositor` keeps its last frame, and with it
//! the client buffer it scanned out when tearing armed. Smithay releases that
//! buffer only when its next frame lands. A client with two buffers then has
//! one on screen and one held there, so it cannot draw again and sends no
//! more commits. After every async flip this timer checks whether the client
//! stayed quiet for a few refresh periods and, if so, redraws: the armed
//! output sees the same buffer and hands off to one synchronous frame, which
//! releases the held buffer. A client that simply drew nothing new costs one
//! synchronous frame of the same picture, then tearing arms again. Clients
//! that have shown three or more live buffers have a spare and never get
//! this timer (`async_buffers.rs`), so slow games keep tearing.

use std::{cell::RefCell, rc::Rc, time::Duration};

use smithay::{
    output::Output,
    reexports::{
        calloop::{
            timer::{TimeoutAction, Timer},
            LoopHandle,
        },
        drm::control::crtc,
    },
};

use super::{
    output_refresh_period, render_surface, schedule_empty_frame_retry, surface_redraw_ready,
    DeviceData,
};
use crate::state::Tide;

/// Refresh periods an armed output waits for a new client buffer after an
/// async flip before it gives the arming buffer back.
const RELEASE_AFTER_REFRESHES: u32 = 3;

/// How long an armed output waits for a new client buffer, from its mode.
pub(super) fn release_window(output: &Output) -> Duration {
    output_refresh_period(output) * RELEASE_AFTER_REFRESHES
}

enum Check {
    Stop,
    Again,
    Render(Option<Duration>),
}

/// Arms the check for `crtc` when an async frame is on screen and no check
/// is waiting yet. Call it after every VBlank.
pub(super) fn schedule_release_check<'l>(
    loop_handle: &LoopHandle<'l, Tide>,
    device: Rc<RefCell<DeviceData>>,
    crtc: crtc::Handle,
) {
    let (delay, generation) = {
        let mut dev = device.borrow_mut();
        let dev = &mut *dev;
        let Some(surface) = dev.surfaces.get_mut(&crtc) else {
            return;
        };
        if surface.async_release_check_pending.is_some() {
            return;
        }
        let window = release_window(&surface.output);
        let Some(delay) = surface.async_state.arming_buffer_release_in(window) else {
            return;
        };
        dev.next_async_release_generation = dev.next_async_release_generation.wrapping_add(1);
        let generation = dev.next_async_release_generation;
        surface.async_release_check_pending = Some(generation);
        (delay, generation)
    };

    let weak_device = Rc::downgrade(&device);
    let check_loop_handle = loop_handle.clone();
    let inserted = loop_handle.insert_source(
        Timer::from_duration(delay),
        move |_, _, state: &mut Tide| {
            let Some(device) = weak_device.upgrade() else {
                return TimeoutAction::Drop;
            };
            let check = {
                let mut dev = device.borrow_mut();
                let active = dev.drm.is_active();
                let gpu = dev.gpu.clone();
                let Some(surface) = dev.surfaces.get_mut(&crtc) else {
                    return TimeoutAction::Drop;
                };
                // A surface plugged in on this CRTC since owns its own check.
                if surface.async_release_check_pending != Some(generation) {
                    return TimeoutAction::Drop;
                }
                surface.async_release_check_pending = None;
                let window = release_window(&surface.output);
                match surface.async_state.arming_buffer_release_in(window) {
                    _ if !active || surface.powered_off => Check::Stop,
                    None => Check::Stop,
                    Some(left) if !left.is_zero() => Check::Again,
                    Some(_) => {
                        surface.dirty = true;
                        // Otherwise the pending VBlank or the empty-frame
                        // timer renders the dirty surface.
                        if surface_redraw_ready(
                            surface.dirty,
                            surface.pending,
                            surface.empty_frame_retry_pending.is_some(),
                        ) {
                            let mut manager = gpu.manager.borrow_mut();
                            match manager.single_renderer(&gpu.primary_render_node) {
                                Ok(mut renderer) => Check::Render(render_surface(
                                    state,
                                    surface,
                                    renderer.as_mut(),
                                )),
                                Err(error) => {
                                    tracing::error!(%error, "Primary renderer unavailable for async release");
                                    Check::Stop
                                }
                            }
                        } else {
                            Check::Stop
                        }
                    }
                }
            };
            match check {
                Check::Stop | Check::Render(None) => {}
                Check::Again => {
                    schedule_release_check(&check_loop_handle, Rc::clone(&device), crtc)
                }
                Check::Render(Some(delay)) => schedule_empty_frame_retry(
                    &check_loop_handle,
                    Rc::clone(&device),
                    crtc,
                    delay,
                ),
            }
            TimeoutAction::Drop
        },
    );
    if let Err(error) = inserted {
        if let Some(surface) = device.borrow_mut().surfaces.get_mut(&crtc) {
            if surface.async_release_check_pending == Some(generation) {
                surface.async_release_check_pending = None;
            }
        }
        tracing::warn!(%error, ?crtc, "Failed to schedule async buffer release check");
    }
}
