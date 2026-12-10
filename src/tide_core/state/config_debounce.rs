//! Coalesces config file events into one reload.
//!
//! The watcher reports every inotify event on the config and its includes.
//! One editor save is several of them (truncate, write, rename), and a
//! `tidectl reload` that follows the save reloads the same content by hand.
//! Each burst must produce a single reload, not one per event and not a
//! second one after the explicit reload.

use std::time::{Duration, Instant};

use smithay::reexports::calloop::timer::{TimeoutAction, Timer};

use super::Tide;

/// The event stream must be quiet this long before the reload runs.
pub(super) const QUIET: Duration = Duration::from_millis(150);

/// The debounce's state, one field on `Tide`.
pub(super) struct ConfigDebounce {
    /// The latest relevant filesystem event.
    pub(super) event: Instant,
    /// When the latest reload began, by any route.
    pub(super) reload: Instant,
    /// A trailing-reload timer is registered with the event loop.
    pub(super) timer_armed: bool,
}

impl Default for ConfigDebounce {
    fn default() -> Self {
        let long_ago = Instant::now() - Duration::from_secs(1);
        Self {
            event: long_ago,
            reload: long_ago,
            timer_armed: false,
        }
    }
}

/// Whether a reload that began at `last_reload` already read the files after
/// the latest filesystem event at `last_event`. Such a reload saw the final
/// content, so a debounced reload for that event would find nothing new.
pub(super) fn reload_covers_event(last_reload: Instant, last_event: Instant) -> bool {
    last_reload >= last_event
}

impl Tide {
    /// Records one relevant filesystem event and ensures a single trailing
    /// reload runs after the event stream has been quiet for 150ms. Editors
    /// that truncate then rewrite a file can otherwise make the first event
    /// load a partial file and have the completed write discarded by a
    /// leading-edge debounce. When an explicit reload (`tidectl reload`, a
    /// bound action) already ran after the last event, the trailing reload
    /// is skipped: it would only parse the same files again.
    pub fn note_config_event(&mut self) {
        self.config_debounce.event = Instant::now();
        if self.config_debounce.timer_armed {
            return;
        }
        self.config_debounce.timer_armed = true;
        let result = self.loop_handle.insert_source(
            Timer::from_duration(QUIET),
            move |_, _, state: &mut Tide| {
                let elapsed = state.config_debounce.event.elapsed();
                if elapsed < QUIET {
                    return TimeoutAction::ToDuration(QUIET - elapsed);
                }
                state.config_debounce.timer_armed = false;
                if reload_covers_event(state.config_debounce.reload, state.config_debounce.event) {
                    tracing::debug!("Config reload already ran after the last file event");
                } else {
                    state.reload_config();
                }
                TimeoutAction::Drop
            },
        );
        if let Err(err) = result {
            self.config_debounce.timer_armed = false;
            tracing::warn!(%err, "Failed to register config debounce timer; reloading immediately");
            self.reload_config();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use smithay::reexports::{calloop::EventLoop, wayland_server::Display};

    use super::{reload_covers_event, Tide, QUIET};
    use crate::handlers::pointer_fixture::run_isolated;

    #[test]
    fn a_reload_covers_events_that_came_before_it() {
        let event = Instant::now();
        let after = event + Duration::from_millis(5);
        assert!(reload_covers_event(after, event));
        assert!(reload_covers_event(event, event));
        assert!(
            !reload_covers_event(event, after),
            "an event after the reload started still needs its own reload"
        );
    }

    /// Dispatches the loop for `span`, in short steps so timers fire.
    fn run_for(event_loop: &mut EventLoop<'static, Tide>, state: &mut Tide, span: Duration) {
        let end = Instant::now() + span;
        while Instant::now() < end {
            event_loop
                .dispatch(Some(Duration::from_millis(10)), state)
                .unwrap();
        }
    }

    #[test]
    fn one_save_makes_one_reload() {
        if run_isolated(
            "TIDEWM_CONFIG_DEBOUNCE_CHILD",
            concat!(module_path!(), "::one_save_makes_one_reload"),
            "welcome_hint = false\n",
        ) {
            return;
        }
        let mut event_loop = EventLoop::try_new().unwrap();
        let mut state = Tide::new(&mut event_loop, Display::new().unwrap(), "winit");
        let settle = QUIET * 3;

        // 1. A burst of events 100ms apart is one reload, after the last.
        let before = state.config_debounce.reload;
        state.note_config_event();
        run_for(&mut event_loop, &mut state, Duration::from_millis(40));
        assert_eq!(state.config_debounce.reload, before, "reloaded mid-burst");
        state.note_config_event();
        let second_event = state.config_debounce.event;
        run_for(&mut event_loop, &mut state, settle);
        let burst_reload = state.config_debounce.reload;
        assert!(
            burst_reload >= second_event + QUIET,
            "the reload must wait for the stream to go quiet"
        );
        run_for(&mut event_loop, &mut state, settle);
        assert_eq!(
            state.config_debounce.reload, burst_reload,
            "a second reload ran"
        );

        // 2. An explicit reload right after the write absorbs the pending
        // trailing reload instead of being followed by a redundant one.
        state.note_config_event();
        state.reload_config();
        let explicit = state.config_debounce.reload;
        run_for(&mut event_loop, &mut state, settle);
        assert_eq!(
            state.config_debounce.reload, explicit,
            "a redundant reload ran"
        );
        assert!(!state.config_debounce.timer_armed);

        // 3. A later event is not swallowed by the earlier explicit reload.
        state.note_config_event();
        run_for(&mut event_loop, &mut state, settle);
        assert!(
            state.config_debounce.reload > explicit,
            "the new event was lost"
        );

        // 4. A failed explicit reload (`load-config-file` of a broken file)
        // applied nothing, so it must not cancel the pending watcher reload.
        let broken = std::env::temp_dir().join(format!(
            "tidewm-debounce-broken-{}.wave",
            std::process::id()
        ));
        std::fs::write(&broken, "gaps = {\n").unwrap();
        let settled = state.config_debounce.reload;
        state.note_config_event();
        let result = state.load_config_file(broken.to_str().unwrap());
        std::fs::remove_file(&broken).unwrap();
        assert!(result.is_err(), "the broken file must fail to load");
        assert_eq!(state.config_debounce.reload, settled, "a failure stamped");
        run_for(&mut event_loop, &mut state, settle);
        assert!(
            state.config_debounce.reload > settled,
            "the failed reload swallowed the watcher reload"
        );
    }
}
