use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::element::{Id, RenderElementStates},
    desktop::utils::surface_primary_scanout_output,
    output::Output,
    reexports::wayland_server::{protocol::wl_surface::WlSurface, DisplayHandle, Resource},
    wayland::{
        compositor::{with_states, Barrier},
        fifo::{FifoBarrierCachedState, FifoManagerState},
    },
};

use crate::{state::ClientState, Tide};

#[derive(Default)]
pub(crate) struct Fifo {
    pending: HashMap<WlSurface, PendingBarrier>,
}

struct PendingBarrier {
    barrier: Barrier,
    committed_at: Instant,
    frame: Option<(Output, Instant)>,
}

pub(crate) fn register(display: &DisplayHandle) {
    // Smithay adds transaction blockers for wait_barrier and handles the
    // synchronized-subsurface exception.
    FifoManagerState::new::<Tide>(display);
}

impl Tide {
    pub(super) fn track_fifo_barrier(&mut self, surface: &WlSurface) {
        let barrier = with_states(surface, |states| {
            states
                .cached_state
                .get::<FifoBarrierCachedState>()
                .current()
                .barrier
                .clone()
        });
        let Some(barrier) = barrier.filter(|barrier| !barrier.is_signaled()) else {
            return;
        };
        let entry = self
            .fifo
            .pending
            .entry(surface.clone())
            .or_insert_with(|| PendingBarrier {
                barrier: barrier.clone(),
                committed_at: Instant::now(),
                frame: None,
            });
        if entry.barrier != barrier {
            // Smithay signals the superseded barrier when applying the commit.
            *entry = PendingBarrier {
                barrier,
                committed_at: Instant::now(),
                frame: None,
            };
        }
    }

    pub(super) fn forget_fifo_barrier(&mut self, surface: &WlSurface) {
        if let Some(entry) = self.fifo.pending.remove(surface) {
            entry.barrier.signal();
        }
    }

    /// Associate only barriers whose surfaces made it into this frame.
    /// A later commit cannot inherit the in-flight frame of an older one.
    pub(crate) fn queue_fifo_frame(
        &mut self,
        output: &Output,
        states: &RenderElementStates,
    ) -> bool {
        let mut queued = false;
        for (surface, entry) in &mut self.fifo.pending {
            if entry.frame.is_none()
                && states.element_was_presented(Id::from_wayland_resource(surface))
            {
                entry.frame = Some((output.clone(), Instant::now()));
                queued = true;
            }
        }
        queued
    }

    pub(crate) fn fifo_frame_pending(&self, output: &Output) -> bool {
        self.fifo.pending.values().any(|entry| {
            entry
                .frame
                .as_ref()
                .is_some_and(|(queued_output, _)| queued_output == output)
        })
    }

    pub(crate) fn finish_fifo_frame(&mut self, output: &Output) {
        self.signal_fifo(|_, entry| {
            entry
                .frame
                .as_ref()
                .is_some_and(|(queued_output, _)| queued_output == output)
        });
    }

    /// Winit calls this after all outputs have had a chance to submit. A
    /// surface skipped by every output still makes progress on this tick.
    pub(crate) fn nested_fifo_tick(&mut self) {
        self.signal_fifo(|_, _| true);
    }

    /// Native callback fallback for hidden, unpowered or disconnected
    /// surfaces. Give a just-committed visible surface one repaint opportunity
    /// when its previous output is still powered.
    pub(crate) fn native_fifo_tick(
        &mut self,
        active_frame_period: impl Fn(&Output) -> Option<Duration>,
    ) {
        self.signal_fifo(|surface, entry| {
            if let Some((output, queued_at)) = &entry.frame {
                return active_frame_period(output).is_none_or(|period| {
                    // A missing DRM event must not permanently stop a client.
                    queued_at.elapsed() >= (period * 2).max(Duration::from_secs(1))
                });
            }
            with_states(surface, |states| {
                surface_primary_scanout_output(surface, states)
            })
            .and_then(|output| active_frame_period(&output))
            .is_none_or(|period| entry.committed_at.elapsed() >= period * 2)
        });
    }

    #[allow(clippy::mutable_key_type)] // Client IDs are stable protocol identities.
    fn signal_fifo(&mut self, ready: impl Fn(&WlSurface, &PendingBarrier) -> bool) {
        if self.fifo.pending.is_empty() {
            return;
        }
        let mut seen = HashSet::new();
        let mut clients = Vec::new();
        self.fifo.pending.retain(|surface, entry| {
            let Some(client) = surface.client() else {
                return false;
            };
            if !ready(surface, entry) {
                return true;
            }
            entry.barrier.signal();
            if seen.insert(client.id()) {
                clients.push(client);
            }
            false
        });

        let display = self.display_handle.clone();
        for client in clients {
            if let Some(client_state) = client.get_data::<ClientState>() {
                client_state
                    .compositor_state
                    .blocker_cleared(self, &display);
            }
        }
    }
}

#[cfg(test)]
#[path = "fifo_test.rs"]
mod tests;
