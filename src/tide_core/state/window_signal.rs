//! `kill-window` and `signal-window`: signal the process on the other end of
//! a window's Wayland connection, and nothing else.

use smithay::reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource};

use crate::config::WindowSignal;

use super::{peer_process, ClientState, Tide};

impl Tide {
    /// Sends `signal` to `surface`'s client process. The target is
    /// the process recorded when the connection was accepted, reached
    /// through its pidfd so a recycled pid number can never be hit; never a
    /// request argument. Refused when the pid is not a single ordinary
    /// process (0, 1, or the compositor itself) or when the window belongs
    /// to the X11 bridge: every X11 app shares that one client, so signaling
    /// it would take all of them down.
    pub(crate) fn signal_window_client(
        &mut self,
        surface: &WlSurface,
        signal: WindowSignal,
    ) -> Result<(), String> {
        if self.is_xwayland_surface(surface) {
            return Err(
                "that window is an X11 window: its client is the shared X11 bridge, signaling it would close every X11 app"
                    .to_string(),
            );
        }
        let client = surface
            .client()
            .ok_or_else(|| "the window's client is gone".to_string())?;
        let pid = match client
            .get_data::<ClientState>()
            .and_then(|state| state.peer.as_ref())
        {
            Some(peer) => {
                peer.signal(signal)?;
                peer.pid
            }
            // A connection without a recorded peer (an in-process test
            // client, or a kernel that gave no credentials at accept): fall
            // back to the live credentials and a plain kill.
            None => {
                let pid = self
                    .client_pid(surface)
                    .ok_or_else(|| "the window's client is gone".to_string())?;
                peer_process::send_signal(pid, None, signal)?;
                pid
            }
        };
        tracing::info!(pid, signal = signal.name(), "Signaled window client");
        Ok(())
    }
}
