//! Feeding the picker's live thumbnails, and only while it is open.
//!
//! Window cards draw the window's surfaces every frame, so they are as
//! live as the window. A window off screen gets frame callbacks from the
//! refresh timer so it keeps drawing. Monitor cards show a capture of the
//! output through the regular capture path (privacy exclusions included,
//! and never the picker itself), taken a few times a second and downscaled
//! into the card. The fade in and out and the dim on every output are
//! drawn here too.

use std::{
    collections::HashMap,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::gles::GlesRenderer,
    desktop::Window,
    output::Output,
    reexports::calloop::timer::{TimeoutAction, Timer},
};

use super::FrameTarget;
use crate::{
    backend::udev::OutputRenderElements,
    capture::{CaptureCompletion, PendingCapture},
    state::{SessionLock, Tide},
};

/// How often monitor previews refresh and hidden windows get a frame.
const REFRESH: Duration = Duration::from_millis(250);
/// The picker's fade in and out, before `animations.slowdown`.
const FADE: Duration = Duration::from_millis(160);

/// Cubic ease-out over `t` in `0..=1`.
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

impl Tide {
    /// The picker for `output`, frontmost first: on its own output the
    /// badges, thumbnails, panel and shadow, then on every output the dim.
    /// With animations on it fades in, and an answered picker fades out.
    pub(crate) fn screencast_picker_frame(
        &mut self,
        output: &Output,
        renderer: &mut GlesRenderer,
    ) -> Vec<OutputRenderElements> {
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            return Vec::new();
        }
        let animate = self.config.animations.enabled;
        let fade = FADE.mul_f32(self.config.animations.slowdown.max(0.1));
        let progress = |since: Instant| {
            if animate {
                (since.elapsed().as_secs_f32() / fade.as_secs_f32()).min(1.0)
            } else {
                1.0
            }
        };
        let (closing, eased) = match (&self.screencast_picker, &self.screencast_picker_closing) {
            (Some(picker), _) => (false, ease_out(progress(picker.opened()))),
            (None, Some((_, since))) => {
                let done = progress(*since);
                if done >= 1.0 {
                    self.screencast_picker_closing = None;
                    self.request_redraw();
                    return Vec::new();
                }
                (true, 1.0 - ease_out(done))
            }
            (None, None) => return Vec::new(),
        };
        if eased < 1.0 || closing {
            self.request_output_redraw(output);
        }
        let windows = self.picker_windows(output, closing);
        let program = if windows.is_empty() {
            None
        } else {
            crate::decoration::rounded_surface_program(
                &mut self.render.gpu.rounded_surface_program,
                renderer,
            )
        };
        let scale = output.current_scale().fractional_scale();
        let size = self
            .space
            .output_geometry(output)
            .map_or((0, 0), |geometry| (geometry.size.w, geometry.size.h));
        let picker = if closing {
            self.screencast_picker_closing
                .as_mut()
                .map(|(picker, _)| picker)
        } else {
            self.screencast_picker.as_mut()
        };
        let Some(picker) = picker else {
            return Vec::new();
        };
        let mut elements = if picker.output_name() == output.name() {
            picker.frame_elements(renderer, (scale, eased), &windows, program.as_ref())
        } else {
            Vec::new()
        };
        let dim = picker.dim_element(&output.name(), size, (scale, eased));
        elements.push(OutputRenderElements::Dim(dim));
        elements
    }

    /// The mapped window behind each visible window card of the picker
    /// (open or `closing`) shown on `output`.
    fn picker_windows(&self, output: &Output, closing: bool) -> Vec<(usize, Option<Window>)> {
        let picker = if closing {
            self.screencast_picker_closing
                .as_ref()
                .map(|(picker, _)| picker)
        } else {
            self.screencast_picker.as_ref()
        };
        let Some(picker) = picker.filter(|picker| picker.output_name() == output.name()) else {
            return Vec::new();
        };
        picker
            .visible_windows()
            .into_iter()
            .map(|(choice, id)| {
                let window = self
                    .window_surface_by_id(id)
                    .and_then(|surface| self.mapped_toplevel_window(&surface));
                (choice, window)
            })
            .collect()
    }

    /// Starts the refresh timer for the picker `serial`. It stops itself
    /// once that picker is gone.
    pub(super) fn start_picker_thumbnails(&mut self, serial: u64) {
        let mut targets: HashMap<usize, FrameTarget> = HashMap::new();
        let registered = self
            .loop_handle
            .insert_source(Timer::immediate(), move |_, _, state| {
                if state.refresh_picker_thumbnails(serial, &mut targets) {
                    TimeoutAction::ToDuration(REFRESH)
                } else {
                    TimeoutAction::Drop
                }
            });
        if let Err(err) = registered {
            tracing::warn!(%err, "Picker thumbnail timer failed; previews stay static");
        }
    }

    /// One refresh: hands finished monitor captures to the picker, queues
    /// the next ones, wakes hidden windows and redraws the picker. Returns
    /// false once the picker `serial` is gone.
    fn refresh_picker_thumbnails(
        &mut self,
        serial: u64,
        targets: &mut HashMap<usize, FrameTarget>,
    ) -> bool {
        let Some(picker) = self
            .screencast_picker
            .as_ref()
            .filter(|picker| picker.serial() == serial)
        else {
            return false;
        };
        let output_name = picker.output_name().to_string();
        let screens = picker.visible_screens();
        let windows = picker.visible_windows();

        // Monitors off screen (another tab, scrolled away) stop capturing.
        targets.retain(|choice, _| screens.iter().any(|(wanted, _)| wanted == choice));
        let mut next = Vec::new();
        for (choice, name) in screens {
            if let Some(target) = targets.get(&choice) {
                let closed = target.closed.load(Ordering::Acquire);
                if target.pending.load(Ordering::Acquire) && !closed {
                    continue;
                }
                let frame = target.frame.lock().unwrap().take();
                if let Some(picker) = self.screencast_picker.as_mut() {
                    picker.screen_frame(choice, frame.as_deref());
                }
            }
            next.push((choice, name));
        }
        for (choice, name) in next {
            let Some(output) = self.output_by_name(&name) else {
                if let Some(picker) = self.screencast_picker.as_mut() {
                    picker.screen_frame(choice, None);
                }
                continue;
            };
            let target = FrameTarget::new(super::CursorMode::Hidden);
            target.pending.store(true, Ordering::Release);
            targets.insert(choice, target.clone());
            self.queue_capture(PendingCapture {
                client_id: None,
                output,
                window: None,
                draw_cursor: false,
                region: None,
                completion: CaptureCompletion::Screencast(vec![target]),
            });
        }

        let Some(output) = self.output_by_name(&output_name) else {
            return true;
        };
        let time = self.start_time.elapsed();
        for (_, id) in windows {
            let Some(surface) = self.window_surface_by_id(id) else {
                continue;
            };
            if self.window_is_visible(&surface) {
                continue;
            }
            if let Some(window) = self.mapped_toplevel_window(&surface) {
                window.send_frame(&output, time, Some(Duration::ZERO), |_, _| None);
            }
        }
        self.request_output_redraw(&output);
        true
    }
}
