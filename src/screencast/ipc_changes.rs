//! A live cast changing what it captures: the registry side (the stream is
//! pointed at a new source, or reports a new size) and the compositor side
//! (the `screencast-changed` event, and the `is_cast_target` rules of the
//! windows the cast left and reached).

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

use super::{live_window_app_id, session_json, ActiveEntry, ScreencastRegistry};
use super::{ScreencastEvent, ScreencastSessionInfo, ScreencastSource};
use crate::screencast::retarget::Retarget;
use crate::state::Tide;

impl ScreencastRegistry {
    pub(super) fn count_window_casts(&self, entries: &BTreeMap<u64, ActiveEntry>) {
        let count = entries
            .values()
            .filter(|entry| matches!(entry.info.source, ScreencastSource::Window(_)))
            .count();
        self.window_casts.store(count, Ordering::Release);
    }

    /// Whether a live stream captures window `id`.
    pub(crate) fn is_window_cast(&self, id: u64) -> bool {
        self.window_casts.load(Ordering::Acquire) > 0
            && self
                .entries
                .lock()
                .unwrap()
                .values()
                .any(|entry| entry.info.source == ScreencastSource::Window(id))
    }

    /// Points stream `id` at a new source and size. The stream's PipeWire
    /// thread renegotiates on the same node; the compositor is told through
    /// `SessionChanged`.
    pub(crate) fn retarget(&self, id: u64, request: Retarget) -> Result<(), String> {
        let (info, previous) = {
            let mut entries = self.entries.lock().unwrap();
            let Some(entry) = entries.get_mut(&id) else {
                return Err(format!("unknown screencast id: {id}"));
            };
            let Some(control) = &entry.control else {
                return Err(format!("screencast {id} cannot change its target"));
            };
            control.post_retarget(request.clone());
            let previous = std::mem::replace(&mut entry.info.source, request.source);
            entry.info.width = request.width;
            entry.info.height = request.height;
            entry.info.window_app_id = None;
            let info = entry.info.clone();
            self.count_window_casts(&entries);
            (info, previous)
        };
        let _ = self
            .compositor
            .send(ScreencastEvent::SessionChanged { info, previous });
        Ok(())
    }

    /// Records a size the stream renegotiated at by itself.
    pub(super) fn resized(&self, id: u64, width: u32, height: u32) {
        let info = {
            let mut entries = self.entries.lock().unwrap();
            let Some(entry) = entries.get_mut(&id) else {
                return;
            };
            if (entry.info.width, entry.info.height) == (width, height) {
                return;
            }
            entry.info.width = width;
            entry.info.height = height;
            entry.info.clone()
        };
        let previous = info.source.clone();
        let _ = self
            .compositor
            .send(ScreencastEvent::SessionChanged { info, previous });
    }
}

pub(crate) fn handle_session_changed(
    state: &mut Tide,
    mut info: ScreencastSessionInfo,
    previous: ScreencastSource,
) {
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
    state.emit_ipc_event(crate::ipc::IpcEvent::ScreencastChanged { data });
    state.refresh_cast_target_rules(&[&previous, &info.source]);
}

impl Tide {
    /// Whether a window cast is capturing `surface`: what `rule {
    /// is_cast_target }` matches. Output casts do not count.
    pub(crate) fn is_cast_target(&self, surface: &WlSurface) -> bool {
        let Some(screencast) = &self.screencast else {
            return false;
        };
        self.foreign_toplevel_numeric_ids
            .get(surface)
            .is_some_and(|id| screencast.registry().is_window_cast(*id))
    }

    /// Re-resolves the rules of every window among `sources` after a cast
    /// started, stopped or moved, so an `is_cast_target` rule restyles it at
    /// once.
    pub(crate) fn refresh_cast_target_rules(&mut self, sources: &[&ScreencastSource]) {
        let mut touched = false;
        for source in sources {
            let ScreencastSource::Window(id) = source else {
                continue;
            };
            if let Some(surface) = self.window_surface_by_id(*id) {
                self.refresh_window_opacity_and_glass_for(&surface);
                touched = true;
            }
        }
        if touched {
            self.request_redraw();
        }
    }
}

#[cfg(test)]
#[path = "ipc_changes_tests.rs"]
mod tests;
