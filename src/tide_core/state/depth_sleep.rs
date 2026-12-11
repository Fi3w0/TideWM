//! Depth sleep: which windows may fall asleep, what a sleeping client is
//! told, and how the pointer wakes it. The clock and the drawing live in
//! `groups_depth.rs` and `visual/depth.rs`.
//!
//! A sleeping client gets no frame callback from rendering. Instead the
//! Depth tick trickles at most one per second to it, the way niri's
//! `send_throttle_frame_callbacks` serves invisible windows, so a client
//! blocked in `eglSwapBuffers` or a Vulkan FIFO present still moves on.
//! Deep looks also set `xdg_toplevel.suspended` (xdg-shell v6), which
//! Chromium, Firefox, Qt, GTK, mpv and SDL read as "occluded".

use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use smithay::reexports::{
    wayland_protocols::xdg::shell::server::xdg_toplevel,
    wayland_server::{protocol::wl_surface::WlSurface, Resource},
};

use crate::config::{DepthLook, DepthWake};

use super::Tide;

/// niri subtracts a millisecond from its throttle so a one-second timer
/// does not alias with it (`Niri::send_throttle_frame_callbacks`).
const SLEEP_FRAME_THROTTLE: Duration = Duration::from_millis(999);
/// A window read by a capture or screencast this recently is busy.
const CAPTURE_BUSY: Duration = Duration::from_secs(2);

impl Tide {
    pub(crate) fn depth_active(&self) -> bool {
        self.config.water_effects && self.config.depth.enabled
    }

    pub(crate) fn depth_asleep(&self, surface: &WlSurface) -> bool {
        self.depth_active()
            && self
                .render
                .windows
                .window_depths
                .get(surface)
                .is_some_and(|depth| depth.asleep())
    }

    /// Asleep under a look drawn instead of the client's pixels.
    pub(crate) fn depth_covers(&self, surface: &WlSurface) -> bool {
        self.config.depth.effective_look().covers() && self.depth_asleep(surface)
    }

    /// `0.0` greys a sleeping window under `look = desaturate`.
    pub(crate) fn depth_saturation(&self, surface: &WlSurface) -> f32 {
        if self.config.depth.effective_look() == DepthLook::Desaturate && self.depth_asleep(surface)
        {
            0.0
        } else {
            1.0
        }
    }

    /// Records that a capture or screencast just read this window.
    pub(crate) fn note_depth_capture(&mut self, surface: &WlSurface) {
        self.render
            .windows
            .depth_captured
            .insert(surface.clone(), Instant::now());
    }

    /// The focused window and its dialog ancestors (`xdg_toplevel.set_parent`,
    /// which xwayland-satellite also sets from X11 `WM_TRANSIENT_FOR`). A
    /// modal Save dialog holds focus while its parent is what the user is
    /// working in, so the whole chain counts as focused.
    #[allow(clippy::mutable_key_type)]
    fn depth_focus_chain(&self) -> HashSet<WlSurface> {
        let mut chain = HashSet::new();
        let mut next = self.focused_window_surface();
        // `insert` refusing a repeat ends a parent cycle.
        while let Some(surface) = next.filter(|surface| chain.insert(surface.clone())) {
            next = self.dialog_parent(&surface);
        }
        chain
    }

    /// Windows that must stay awake: fullscreen, captured, holding an idle
    /// inhibitor (any surface of the same client), owning a running
    /// PipeWire audio or video stream, or a parent of the focused dialog.
    #[allow(clippy::mutable_key_type)]
    pub(super) fn depth_busy_windows(&mut self) -> HashSet<WlSurface> {
        self.render
            .windows
            .depth_captured
            .retain(|_, at| at.elapsed() < CAPTURE_BUSY);
        let media_pids = if self.render.windows.depth_media.is_empty() {
            HashSet::new()
        } else {
            let window_pids = self
                .render
                .windows
                .window_depths
                .keys()
                .filter_map(|surface| self.client_pid(surface))
                .collect();
            self.render.windows.depth_media.busy_pids(&window_pids)
        };
        let inhibiting: HashSet<_> = self
            .idle_inhibitors
            .keys()
            .filter_map(|surface| surface.client().map(|client| client.id()))
            .collect();
        let mut busy: HashSet<WlSurface> = self
            .render
            .windows
            .window_depths
            .keys()
            .filter(|surface| {
                self.fullscreen.contains_key(*surface)
                    || self.render.windows.depth_captured.contains_key(*surface)
                    || surface
                        .client()
                        .is_some_and(|client| inhibiting.contains(&client.id()))
                    || (!media_pids.is_empty()
                        && self
                            .client_pid(surface)
                            .is_some_and(|pid| media_pids.contains(&pid)))
            })
            .cloned()
            .collect();
        busy.extend(self.depth_focus_chain());
        busy
    }

    /// Tells the client whether it sleeps: `suspended` under a deep look,
    /// cleared otherwise. Covering looks also hand the window's rebuildable
    /// caches back through Ebb's trim at once instead of after Ebb's delay.
    pub(crate) fn sync_depth_rest(&mut self, surface: &WlSurface) {
        let asleep = self.depth_asleep(surface);
        let look = self.config.depth.effective_look();
        let suspend = asleep && look.deep();
        if let Some(window) = self.mapped_toplevel_window(surface) {
            if let Some(toplevel) = window.toplevel() {
                toplevel.with_pending_state(|state| {
                    if suspend {
                        state.states.set(xdg_toplevel::State::Suspended);
                    } else {
                        state.states.unset(xdg_toplevel::State::Suspended);
                    }
                });
                // Smithay sends only when the pending state differs.
                if toplevel.is_initial_configure_sent() {
                    toplevel.send_pending_configure();
                }
            }
        }
        if asleep && look.covers() {
            self.render.gpu.trim_surface_cache(surface, false);
        }
    }

    /// The rare frame callback for sleeping windows. Runs from the Depth
    /// tick, which both backends drive at least once a second even when
    /// nothing redraws. Smithay keeps the per-surface throttle clock, shared
    /// with `send_window_frames`, so the total stays at one per second.
    pub(crate) fn send_depth_sleep_frames(&self) {
        let Some(output) = self.space.outputs().next() else {
            return;
        };
        let time = self.start_time.elapsed();
        for (surface, depth) in &self.render.windows.window_depths {
            // Windows on hidden workspaces never got callbacks; keep it so.
            if !depth.asleep() || !self.window_is_visible(surface) {
                continue;
            }
            if let Some(window) = self.mapped_toplevel_window(surface) {
                window.send_frame(output, time, Some(SLEEP_FRAME_THROTTLE), |_, _| None);
            }
        }
    }

    /// `true` while `surface` belongs to a sleeping window under
    /// `wake = click`, so hover motion and scroll do not reach the app.
    pub(crate) fn depth_blocks_pointer(&self, surface: &WlSurface) -> bool {
        self.config.depth.wake == DepthWake::Click
            && self
                .surface_root(surface)
                .is_some_and(|root| self.depth_asleep(&root))
    }

    /// A press on a sleeping window under `wake = click` wakes and focuses
    /// it. `true` means the press is consumed and must not reach the app.
    pub(crate) fn depth_wake_on_click(&mut self, surface: &WlSurface) -> bool {
        if self.config.depth.wake != DepthWake::Click || !self.depth_asleep(surface) {
            return false;
        }
        self.note_depth_attention(surface);
        true
    }

    /// The pointer moved onto `surface`. Under `wake = hover` this wakes it;
    /// under `wake = click` it returns `true` so focus-follows-mouse leaves
    /// the sleeping window alone until it is clicked.
    pub(crate) fn depth_pointer_over(&mut self, surface: &WlSurface) -> bool {
        if !self.depth_asleep(surface) {
            return false;
        }
        match self.config.depth.wake {
            DepthWake::Hover => {
                self.note_depth_attention(surface);
                false
            }
            DepthWake::Click => true,
        }
    }
}
