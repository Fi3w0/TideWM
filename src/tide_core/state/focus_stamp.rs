//! When a window last took focus, for the `focus_time_ms` field of window
//! snapshots (and so of `focus-changed` events). The stamp lives in the
//! surface's own data map, so it needs no pruning when the window goes away.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use smithay::{reexports::wayland_server::protocol::wl_surface::WlSurface, wayland::compositor};

use super::Tide;

/// Milliseconds since compositor start plus one, so zero means never stamped.
#[derive(Default)]
struct FocusStamp(AtomicU64);

/// Records that `surface` took focus now, `since_start` after the compositor
/// started. Written next to `focus_history`, so cycling leaves it alone.
pub(super) fn note(surface: &WlSurface, since_start: Duration) {
    let stamp = since_start.as_millis().min(u128::from(u64::MAX - 1)) as u64 + 1;
    compositor::with_states(surface, |states| {
        states
            .data_map
            .get_or_insert_threadsafe(FocusStamp::default)
            .0
            .store(stamp, Ordering::Relaxed);
    });
}

impl Tide {
    /// Milliseconds since compositor start at which `surface` last took focus,
    /// ordered like `focus_rank`. `None` for a window that never held focus
    /// or has left the focus history.
    pub(crate) fn focus_time_ms(&self, surface: &WlSurface) -> Option<u64> {
        if !self.input.focus_history.contains(surface) {
            return None;
        }
        let stamp = compositor::with_states(surface, |states| {
            states
                .data_map
                .get::<FocusStamp>()
                .map(|stamp| stamp.0.load(Ordering::Relaxed))
        })?;
        stamp.checked_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use crate::handlers::pointer_fixture::Fixture;

    #[test]
    fn a_focused_window_reports_when_it_took_focus_and_a_fresh_one_does_not() {
        let (mut fixture, _) = Fixture::with_window();
        fixture.dispatch();
        let surface = fixture.state.focused_window_surface().expect("focused");
        let first = fixture.state.focus_time_ms(&surface).expect("stamped");
        // The same value reaches the `windows` query beside `focus_rank`.
        let windows = crate::ipc::test_response(&mut fixture.state, r#"{"request":"windows"}"#);
        let entry = &windows["data"][0];
        assert_eq!(entry["focus_rank"], 0);
        assert_eq!(entry["focus_time_ms"], first);

        // Refocusing moves the stamp forward, never back.
        std::thread::sleep(std::time::Duration::from_millis(5));
        fixture.state.input.focus_history.clear();
        assert_eq!(fixture.state.focus_time_ms(&surface), None);
        fixture.state.input.focus_history.push(surface.clone());
        assert_eq!(fixture.state.focus_time_ms(&surface), Some(first));
    }
}
