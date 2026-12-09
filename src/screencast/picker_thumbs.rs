//! Feeding the picker's live thumbnails, and only while it is open.
//!
//! Window cards draw the window's surfaces every frame, so they are as
//! live as the window. A window off screen gets frame callbacks from the
//! refresh timer so it keeps drawing. Monitor cards show a capture of the
//! output through the regular capture path (privacy exclusions included,
//! and never the picker itself), taken a few times a second and downscaled
//! into the card.

use std::{collections::HashMap, sync::atomic::Ordering, time::Duration};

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

impl Tide {
    /// The picker's thumbnails and panel for `output`, frontmost first.
    pub(crate) fn screencast_picker_frame(
        &mut self,
        output: &Output,
        renderer: &mut GlesRenderer,
    ) -> Vec<OutputRenderElements> {
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            return Vec::new();
        }
        let Some(picker) = self
            .screencast_picker
            .as_ref()
            .filter(|picker| picker.output_name() == output.name())
        else {
            return Vec::new();
        };
        let windows: Vec<(usize, Option<Window>)> = picker
            .visible_windows()
            .into_iter()
            .map(|(choice, id)| {
                let window = self
                    .window_surface_by_id(id)
                    .and_then(|surface| self.mapped_toplevel_window(&surface));
                (choice, window)
            })
            .collect();
        let program = if windows.is_empty() {
            None
        } else {
            crate::decoration::rounded_surface_program(
                &mut self.render.gpu.rounded_surface_program,
                renderer,
            )
        };
        let scale = output.current_scale().fractional_scale();
        let Some(picker) = self.screencast_picker.as_mut() else {
            return Vec::new();
        };
        picker.frame_elements(renderer, scale, &windows, program.as_ref())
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
            let target = FrameTarget::new(false);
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
