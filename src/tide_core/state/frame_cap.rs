//! `rule { max_fps = N }`: caps how often an unfocused window gets
//! `wl_surface.frame` callbacks. Off unless a rule sets it, like every other
//! compositor's default, and a focused window always gets one per frame.
//! `max_fps = off` cancels a cap an earlier matching rule set. The focused
//! window is the last-focused toplevel, so it stays uncapped while a
//! layer-shell surface holds the keyboard.
//!
//! A client that paints on every callback ends up drawing at the cap, so the
//! output stops waking for it. The compositor never drops a callback: a frame
//! request the cap holds back stays queued on the surface, and a one-shot
//! timer answers it at the next allowed slot even if nothing else redraws.
//! Slots are wall-clock, measured from the last callback sent to the window.
//! A frame that renders anyway may answer one eighth of an interval early, so
//! the rate rounds to the nearest output frame instead of the next one (60 on
//! a 180 Hz output stays 60 and does not fall to 45). The timer waits the
//! full interval.
//!
//! The cap applies to the whole surface tree, subsurfaces and popups
//! included, because `Window::send_frame` answers all of them together.
//! Presentation feedback, commit timing and `wp_fifo` are not touched. A
//! client that paces itself only through `wp_fifo` waits for presentation,
//! not for frame callbacks, so this cap does not slow it.
//!
//! A placement can carry a `frame_throttle` of its own: the smallest gap
//! allowed between callbacks while that placement is on screen. The live
//! overview sets it on the cards it draws of hidden windows. It rides the
//! same slots and the same timer as the rule cap. When both apply the longer
//! gap wins, and a throttle holds even for a focused window, because it
//! belongs to the placement and not to the window.
//!
//! A hidden window under capture is not in the output's rendered placements,
//! so `send_window_frames` never reaches it. Each queued capture answers its
//! frame callbacks directly through `send_hidden_capture_frame`, at the rule
//! cap if any, and stays silent when `block_capture` applies or the session
//! is locked.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use smithay::{
    desktop::{PopupManager, Window},
    output::Output,
    reexports::{
        calloop::{
            timer::{TimeoutAction, Timer},
            RegistrationToken,
        },
        wayland_server::{protocol::wl_surface::WlSurface, Resource},
    },
    wayland::{
        compositor::{with_surface_tree_downward, SurfaceAttributes, TraversalAction},
        seat::WaylandFocus,
    },
};

use super::{SessionLock, Tide};
use crate::config::MaxFps;

/// How long a resolved cap is reused before the window's rules are matched
/// again, so a retitled window follows its rule without matching regexes on
/// every frame. Focus is read live and never cached, and a config reload
/// clears the cache outright.
const RESOLVE_TTL: Duration = Duration::from_millis(250);
/// Entries kept before dead surfaces are swept out of the caches.
const SWEEP_AT: usize = 128;

/// One held-back window the timer will answer.
struct Waiting {
    window: Window,
    output: Output,
    /// The placement's own throttle when it was held, so the timer answers
    /// on the same slot the render path used.
    throttle: Option<Duration>,
    /// Compositor time before which the timer does not answer, even when
    /// another window's slot fires it first.
    not_before: Duration,
}

#[derive(Default)]
pub(crate) struct FrameCap {
    /// Resolved cap per window surface and when it was resolved.
    resolved: HashMap<WlSurface, (Instant, Option<Duration>)>,
    /// When each window last received callbacks, as compositor time.
    last_sent: HashMap<WlSurface, Duration>,
    /// Windows with a frame request the cap is holding back.
    waiting: HashMap<WlSurface, Waiting>,
    /// The armed one-shot timer and when it fires.
    timer: Option<(RegistrationToken, Instant)>,
}

/// `true` while any surface of `window` has a frame callback queued.
fn has_pending_callbacks(window: &Window) -> bool {
    let Some(root) = window.wl_surface() else {
        return false;
    };
    let mut pending = false;
    let mut visit = |surface: &WlSurface| {
        with_surface_tree_downward(
            surface,
            (),
            |_, _, ()| TraversalAction::DoChildren(()),
            |_, states, ()| {
                pending |= !states
                    .cached_state
                    .get::<SurfaceAttributes>()
                    .current()
                    .frame_callbacks
                    .is_empty();
            },
            |_, _, ()| true,
        );
    };
    visit(&root);
    for (popup, _) in PopupManager::popups_for_surface(&root) {
        visit(popup.wl_surface());
    }
    pending
}

impl Tide {
    /// `true` when some `rule { max_fps }` exists, so configs that never use
    /// the option pay one scan of the rule list and nothing else.
    fn frame_cap_in_use(&self) -> bool {
        self.config
            .window_rules
            .iter()
            .any(|r| matches!(r.max_fps, Some(MaxFps::Fps(_))))
    }

    /// The gap that holds `surface` now: the longer of its rule cap and the
    /// placement's throttle. `None` is full rate.
    pub(super) fn frame_gap(
        &self,
        surface: &WlSurface,
        throttle: Option<Duration>,
    ) -> Option<Duration> {
        let cap = self
            .frame_cap_in_use()
            .then(|| self.frame_cap_interval(surface))
            .flatten();
        match (cap, throttle) {
            (Some(cap), Some(throttle)) => Some(cap.max(throttle)),
            (cap, throttle) => cap.or(throttle),
        }
    }

    /// Whether a held-back window is still shown, so the timer should
    /// answer it: mapped on the desktop or drawn as an overview card.
    fn frame_cap_wanted(&self, surface: &WlSurface) -> bool {
        surface.is_alive() && (self.window_is_visible(surface) || self.overview_shows(surface))
    }

    /// The window's cap as a minimum gap between callbacks, or `None` while
    /// it is the focused window or no rule caps it. A layer surface (bar,
    /// launcher, OSD) holding the keyboard does not unfocus the window under
    /// it: `intended_window_surface` is the last-focused toplevel, so the
    /// cap lifts for it the whole time and returns only once focus moves to
    /// another window or the window goes away.
    fn frame_cap_interval(&self, surface: &WlSurface) -> Option<Duration> {
        if self.intended_window_surface().as_ref() == Some(surface) {
            return None;
        }
        let now = Instant::now();
        if let Some((at, cap)) = self.frame_cap.borrow().resolved.get(surface) {
            if now.duration_since(*at) < RESOLVE_TTL {
                return *cap;
            }
        }
        let cap = match self.resolve_window_rules_for(surface).max_fps {
            Some(MaxFps::Fps(fps)) => Some(Duration::from_secs(1) / fps.max(1)),
            Some(MaxFps::Off) | None => None,
        };
        let mut state = self.frame_cap.borrow_mut();
        if state.resolved.len() >= SWEEP_AT || state.last_sent.len() >= SWEEP_AT {
            state.resolved.retain(|surface, _| surface.is_alive());
            state.last_sent.retain(|surface, _| surface.is_alive());
        }
        state.resolved.insert(surface.clone(), (now, cap));
        cap
    }

    /// Compositor time at which `surface` may next get callbacks. A frame
    /// that renders anyway may answer one eighth of an interval early
    /// (`early`), which rounds the rate to the nearest output frame; the
    /// timer waits the full interval, since nothing quantizes it.
    fn frame_cap_due(&self, surface: &WlSurface, interval: Duration, early: bool) -> Duration {
        let last = self.frame_cap.borrow().last_sent.get(surface).copied();
        last.map_or(Duration::ZERO, |last| {
            let slack = if early { interval / 8 } else { Duration::ZERO };
            (last + interval).saturating_sub(slack)
        })
    }

    /// Called by `send_window_frames` before it answers `window`. `false`
    /// means the cap holds this window's callbacks back now; they stay
    /// queued and the timer answers them at the next slot.
    ///
    /// `throttle` is the placement's own `frame_throttle`.
    pub(crate) fn frame_cap_allows(
        &self,
        window: &Window,
        output: &Output,
        time: Duration,
        throttle: Option<Duration>,
    ) -> bool {
        if !self.frame_cap_in_use() && throttle.is_none() {
            // A held frame-only commit is answered here instead.
            let mut state = self.frame_cap.borrow_mut();
            if let Some(surface) = window.wl_surface().filter(|_| !state.waiting.is_empty()) {
                if state.waiting.remove(&*surface).is_some() {
                    state.last_sent.insert(surface.into_owned(), time);
                }
            }
            return true;
        }
        let Some(surface) = window.wl_surface().map(|s| s.into_owned()) else {
            return true;
        };
        // Nothing queued means nothing to hold back, and no slot is spent.
        if !has_pending_callbacks(window) {
            self.frame_cap.borrow_mut().waiting.remove(&surface);
            return true;
        }
        let due = self
            .frame_gap(&surface, throttle)
            .map(|interval| (interval, self.frame_cap_due(&surface, interval, true)));
        let allowed = due.is_none_or(|(_, due)| time >= due);
        let mut state = self.frame_cap.borrow_mut();
        if allowed {
            state.waiting.remove(&surface);
            state.last_sent.insert(surface, time);
            return true;
        }
        state.waiting.insert(
            surface.clone(),
            Waiting {
                window: window.clone(),
                output: output.clone(),
                throttle,
                not_before: Duration::ZERO,
            },
        );
        drop(state);
        if let Some((interval, _)) = due {
            let due = self.frame_cap_due(&surface, interval, false);
            self.arm_frame_cap_timer(self.start_time + due);
        }
        false
    }

    /// A capture of `surface` was queued: Depth counts the window as busy, and
    /// a window nobody draws gets its frame request answered so its client
    /// keeps painting for the capture.
    pub(crate) fn note_window_capture(&mut self, surface: &WlSurface, output: &Output) {
        self.note_depth_capture(surface);
        self.send_hidden_capture_frame(surface, output);
    }

    /// Answers the frame request of a window a capture is about to read when
    /// the output is not drawing it. Visible windows get callbacks from
    /// `send_window_frames` instead; `block_capture` windows and locked
    /// sessions are left silent.
    pub(crate) fn send_hidden_capture_frame(&self, surface: &WlSurface, output: &Output) {
        let Some(window) = self.mapped_toplevel_window(surface) else {
            return;
        };
        if self.render_placements(output).is_some_and(|placements| {
            placements.iter().any(|placement| {
                placement
                    .surface()
                    .is_some_and(|candidate| candidate == surface)
            })
        }) {
            self.hidden_cast_forget(surface);
            return;
        }
        if self.resolve_window_rules_for(surface).block_capture
            || !matches!(self.session_lock, SessionLock::Unlocked)
        {
            self.hidden_cast_forget(surface);
            return;
        }
        let gap = self.frame_gap(surface, None).unwrap_or(Duration::ZERO);
        self.hidden_cast_note(&window, surface, output);
        if tracing::enabled!(target: "TideWM::screencast", tracing::Level::TRACE) {
            tracing::trace!(
                target: "TideWM::screencast",
                waiting = has_pending_callbacks(&window),
                "Answering a hidden window's frame request for its capture"
            );
        }
        window.send_frame(output, self.start_time.elapsed(), Some(gap), |_, _| None);
    }

    /// Arms the one-shot timer for `deadline`, unless one already fires
    /// at or before it.
    fn arm_frame_cap_timer(&self, deadline: Instant) {
        let mut state = self.frame_cap.borrow_mut();
        if state.timer.is_some_and(|(_, armed)| armed <= deadline) {
            return;
        }
        if let Some((token, _)) = state.timer.take() {
            self.loop_handle.remove(token);
        }
        let inserted =
            self.loop_handle
                .insert_source(Timer::from_deadline(deadline), |_, _, tide| {
                    tide.frame_cap_fire();
                    TimeoutAction::Drop
                });
        match inserted {
            Ok(token) => state.timer = Some((token, deadline)),
            Err(err) => tracing::warn!(%err, "Failed to register the max_fps frame timer"),
        }
    }

    /// Answers every held-back window whose slot has come, and re-arms for
    /// the earliest one that is still waiting.
    // `WlSurface` hashes by its object id, which never changes.
    #[allow(clippy::mutable_key_type)]
    fn frame_cap_fire(&mut self) {
        let now = self.start_time.elapsed();
        let waiting = {
            let mut state = self.frame_cap.borrow_mut();
            state.timer = None;
            std::mem::take(&mut state.waiting)
        };
        let mut next: Option<Duration> = None;
        for (surface, held) in waiting {
            // Windows that died or left the screen never got callbacks to
            // answer; the same rule the Depth trickle follows.
            // Answered meanwhile by a frame, the Depth trickle or a capture.
            if !self.frame_cap_wanted(&surface) || !has_pending_callbacks(&held.window) {
                continue;
            }
            let due = self
                .frame_gap(&surface, held.throttle)
                .map_or(Duration::ZERO, |interval| {
                    self.frame_cap_due(&surface, interval, false)
                })
                .max(held.not_before);
            if due > now {
                next = Some(next.map_or(due, |n| n.min(due)));
                self.frame_cap.borrow_mut().waiting.insert(surface, held);
                continue;
            }
            let output = held.output.clone();
            held.window
                .send_frame(&output, now, Some(Duration::ZERO), |_, _| {
                    Some(output.clone())
                });
            self.frame_cap.borrow_mut().last_sent.insert(surface, now);
        }
        if let Some(due) = next {
            self.arm_frame_cap_timer(self.start_time + due);
        }
    }

    /// Holds `window`'s frame request until one `gap` after its last answer
    /// and one `period` from now: how `frame_only_commit` answers a commit
    /// that changed nothing, once per slot and without a redraw.
    pub(super) fn hold_frame_request(
        &self,
        window: &Window,
        output: &Output,
        gap: Duration,
        period: Duration,
    ) {
        let Some(surface) = window.wl_surface().map(|s| s.into_owned()) else {
            return;
        };
        if !has_pending_callbacks(window) {
            return;
        }
        let mut state = self.frame_cap.borrow_mut();
        let last = state.last_sent.get(&surface).copied();
        let not_before = (last.unwrap_or_default() + gap).max(self.start_time.elapsed() + period);
        let (window, output, throttle) = (window.clone(), output.clone(), Some(gap));
        let held = Waiting {
            window,
            output,
            throttle,
            not_before,
        };
        state.waiting.insert(surface, held);
        drop(state);
        self.arm_frame_cap_timer(self.start_time + not_before);
    }

    /// A config reload may add, change or remove caps: forget every
    /// resolved one so existing windows pick up the new rules at once.
    pub(crate) fn frame_cap_reload(&self) {
        self.frame_cap.borrow_mut().resolved.clear();
    }
}
