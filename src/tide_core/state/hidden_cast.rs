//! Frame callbacks for a hidden window that a capture keeps reading.
//!
//! A window nobody draws gets no callbacks from `send_window_frames`, so each
//! capture of it answers its frame request itself
//! (`send_hidden_capture_frame`). That alone ties the client to the capture
//! loop: the client paints once per capture and the capture reads whatever it
//! committed by then, so a reply that lands a little late is read one cycle
//! after, and a stream keeps repeating the previous picture where a visible
//! window would have a fresh one. A visible window is answered at the
//! output's refresh instead, independently of when the captures come.
//!
//! This module gives a hidden window under capture the same cadence. While
//! captures of it keep arriving, a timer answers its frame request at the
//! output's refresh rate, slowed to half the observed capture interval when
//! the stream runs slower than the output, and honouring `max_fps` and the
//! placement throttle through the same gap the capture answer uses. It stops
//! `LINGER` after the last capture, so a window nobody reads is not woken.
//! `block_capture` windows and locked sessions never enter it, and a window
//! that becomes visible leaves it at its next capture.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use smithay::{
    desktop::Window,
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::{protocol::wl_surface::WlSurface, Resource},
    },
};

use super::{SessionLock, Tide};

/// How long after its last capture a hidden window keeps being answered.
const LINGER: Duration = Duration::from_millis(250);
/// How often the `block_capture` rule is matched again while a window is kept.
const RULE_RECHECK: Duration = Duration::from_millis(100);
/// Used when the output reports no refresh rate.
const FALLBACK_PERIOD: Duration = Duration::from_micros(16_667);
/// Capture intervals outside this range are not a steady stream.
const INTERVAL_RANGE: (Duration, Duration) = (Duration::from_millis(1), Duration::from_millis(250));

struct Kept {
    window: Window,
    output: Output,
    last_capture: Instant,
    /// Smoothed time between captures.
    interval: Option<Duration>,
    /// When this window is answered next.
    due: Instant,
    rule_checked: Instant,
}

impl Kept {
    /// The gap between answers: the output's retrace, or half the capture
    /// interval when the stream is slower than that.
    fn period(&self) -> Duration {
        let retrace = output_period(&self.output);
        self.interval
            .map_or(retrace, |interval| retrace.max(interval / 2))
    }
}

#[derive(Default)]
pub(crate) struct HiddenCasts {
    kept: HashMap<WlSurface, Kept>,
    armed: bool,
}

fn output_period(output: &Output) -> Duration {
    output
        .current_mode()
        .and_then(|mode| u64::try_from(mode.refresh).ok())
        .filter(|refresh| *refresh > 0)
        .map_or(FALLBACK_PERIOD, |refresh| {
            Duration::from_nanos(1_000_000_000_000 / refresh)
        })
}

impl Tide {
    /// A capture of the hidden `window` was just answered: keep answering it
    /// until the captures stop.
    pub(super) fn hidden_cast_note(&self, window: &Window, surface: &WlSurface, output: &Output) {
        let now = Instant::now();
        let arm = {
            let mut casts = self.hidden_casts.borrow_mut();
            let entry = casts.kept.entry(surface.clone()).or_insert_with(|| Kept {
                window: window.clone(),
                output: output.clone(),
                last_capture: now,
                interval: None,
                due: now,
                rule_checked: now,
            });
            let gap = now.duration_since(entry.last_capture);
            if (INTERVAL_RANGE.0..=INTERVAL_RANGE.1).contains(&gap) {
                entry.interval = Some(entry.interval.map_or(gap, |old| (old * 3 + gap) / 4));
            }
            entry.last_capture = now;
            entry.output = output.clone();
            !std::mem::replace(&mut casts.armed, true)
        };
        if arm {
            self.arm_hidden_cast_timer(Duration::ZERO);
        }
    }

    /// The window is drawn by an output, blocked or under a lock: it takes
    /// no part in this.
    pub(super) fn hidden_cast_forget(&self, surface: &WlSurface) {
        self.hidden_casts.borrow_mut().kept.remove(surface);
    }

    fn arm_hidden_cast_timer(&self, delay: Duration) {
        let inserted = self
            .loop_handle
            .insert_source(Timer::from_duration(delay), |_, _, tide| {
                tide.hidden_cast_tick(Instant::now())
            });
        if let Err(err) = inserted {
            self.hidden_casts.borrow_mut().armed = false;
            tracing::warn!(%err, "Failed to register the hidden window cast timer");
        }
    }

    /// Answers every kept window whose slot has come. Returns when the timer
    /// fires next, or drops it once nothing is kept.
    // `WlSurface` hashes by its object id, which never changes.
    #[allow(clippy::mutable_key_type)]
    pub(crate) fn hidden_cast_tick(&mut self, now: Instant) -> TimeoutAction {
        let locked = !matches!(self.session_lock, SessionLock::Unlocked);
        let time = self.start_time.elapsed();
        let mut kept = std::mem::take(&mut self.hidden_casts.borrow_mut().kept);
        let mut next: Option<Instant> = None;
        kept.retain(|surface, entry| {
            if locked
                || !surface.is_alive()
                || now.saturating_duration_since(entry.last_capture) > LINGER
            {
                return false;
            }
            if now.saturating_duration_since(entry.rule_checked) >= RULE_RECHECK {
                entry.rule_checked = now;
                if self.resolve_window_rules_for(surface).block_capture {
                    return false;
                }
            }
            if now >= entry.due {
                let gap = self.frame_gap(surface, None).unwrap_or(Duration::ZERO);
                entry
                    .window
                    .send_frame(&entry.output, time, Some(gap), |_, _| None);
                entry.due = now + entry.period();
            }
            next = Some(next.map_or(entry.due, |soonest| soonest.min(entry.due)));
            true
        });
        let mut casts = self.hidden_casts.borrow_mut();
        casts.kept = kept;
        match next {
            Some(due) => TimeoutAction::ToDuration(due.saturating_duration_since(now)),
            None => {
                casts.armed = false;
                TimeoutAction::Drop
            }
        }
    }
}
