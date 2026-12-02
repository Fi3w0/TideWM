use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use smithay::{
    reexports::{
        calloop::{
            timer::{TimeoutAction, Timer},
            RegistrationToken,
        },
        rustix::time::Timespec,
        wayland_server::{
            backend::ClientId, protocol::wl_surface::WlSurface, DisplayHandle, Resource,
        },
    },
    utils::{Monotonic, Time},
    wayland::{
        commit_timing::{CommitTimerStateUserData, CommitTimingManagerState},
        compositor::{add_blocker, with_states, Barrier},
    },
};

use crate::{state::ClientState, Tide};

const MAX_PENDING_PER_CLIENT: usize = 256;
const MAX_PENDING_TOTAL: usize = 2048;
/// A target further ahead than this is ignored and the commit applies at
/// once, so no client can park its own surface (or a long queue of commits
/// behind it) for an unbounded time. Real frame pacing targets are a few
/// frames ahead.
const MAX_HOLD: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct CommitTiming {
    pending: Vec<TimedCommit>,
}

struct TimedCommit {
    surface: WlSurface,
    client: ClientId,
    barrier: Barrier,
    token: RegistrationToken,
}

pub(crate) fn register(display: &DisplayHandle) {
    // Use Smithay's request and surface state handling. A monotonic timer
    // wakes the transaction even when the output has no redraw scheduled.
    CommitTimingManagerState::unmanaged::<Tide>(display);
}

impl Tide {
    pub(super) fn schedule_commit_timestamp(&mut self, surface: &WlSurface) {
        let timestamp = with_states(surface, |states| {
            states
                .data_map
                .get::<CommitTimerStateUserData>()?
                .borrow_mut()
                .timestamp
                .take()
        });
        let Some(timestamp) = timestamp else { return };
        // Smithay keeps the raw wire fields. Reject values the protocol calls
        // invalid before they reach `Duration` arithmetic.
        let spec = Timespec::from(Time::<Monotonic>::from(timestamp));
        if spec.tv_sec < 0 || !(0..1_000_000_000).contains(&spec.tv_nsec) {
            super::compositor::reject_commit(self, surface, "invalid commit timestamp");
            return;
        }
        let target = Duration::new(spec.tv_sec as u64, spec.tv_nsec as u32);
        let delay = target.saturating_sub(self.clock.now().into());
        if delay.is_zero() || delay > MAX_HOLD {
            return;
        }

        let Some(client) = surface.client() else {
            return;
        };
        let id = client.id();
        let pending = &self.commit_timing.pending;
        if pending.len() >= MAX_PENDING_TOTAL
            || pending.iter().filter(|entry| entry.client == id).count() >= MAX_PENDING_PER_CLIENT
        {
            super::compositor::reject_commit(self, surface, "too many pending commit timestamps");
            return;
        }
        let Some(deadline) = Instant::now().checked_add(delay) else {
            super::compositor::reject_commit(
                self,
                surface,
                "commit timestamp exceeds the timer range",
            );
            return;
        };

        let barrier = Barrier::new(false);
        let signal = barrier.clone();
        let token_slot = Rc::new(Cell::new(None));
        let callback_token = token_slot.clone();
        let timer = Timer::from_deadline(deadline);
        let Ok(token) = self.loop_handle.insert_source(timer, move |_, _, state| {
            state
                .commit_timing
                .pending
                .retain(|entry| Some(entry.token) != callback_token.get());
            signal.signal();
            if let Some(client_state) = client.get_data::<ClientState>() {
                let display = state.display_handle.clone();
                client_state
                    .compositor_state
                    .blocker_cleared(state, &display);
            }
            TimeoutAction::Drop
        }) else {
            super::compositor::reject_commit(self, surface, "failed to schedule commit timestamp");
            return;
        };

        token_slot.set(Some(token));
        self.commit_timing.pending.push(TimedCommit {
            surface: surface.clone(),
            client: id,
            barrier: barrier.clone(),
            token,
        });
        add_blocker(surface, barrier);
    }

    pub(super) fn cancel_commit_timestamps(&mut self, surface: &WlSurface) {
        self.commit_timing.pending.retain(|entry| {
            if &entry.surface != surface {
                return true;
            }
            self.loop_handle.remove(entry.token);
            entry.barrier.signal();
            false
        });
    }
}

#[cfg(test)]
#[path = "commit_timing_test.rs"]
mod tests;
