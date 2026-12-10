use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::wayland::xdg_system_bell::XdgSystemBellHandler;

use crate::Tide;

//
// xdg-system-bell-v1
//
// A client (usually a terminal receiving `\a`) asks for the system bell.
// TideWM has no bell of its own: the ring becomes a `system-bell` IPC event
// so a shell decides whether to flash, play a sound or ignore it. Rings
// closer together than `BELL_MIN_INTERVAL` are dropped, so a client ringing
// in a loop cannot flood subscribers or Wave handlers.
//

/// Minimum gap between accepted system-bell rings.
const BELL_MIN_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

pub(super) fn bell_allowed(last: Option<std::time::Instant>, now: std::time::Instant) -> bool {
    last.is_none_or(|last| now.duration_since(last) >= BELL_MIN_INTERVAL)
}

impl XdgSystemBellHandler for Tide {
    fn ring(&mut self, surface: Option<WlSurface>) {
        let now = std::time::Instant::now();
        if !bell_allowed(self.last_bell, now) {
            return;
        }
        self.last_bell = Some(now);
        self.emit_ipc_event(crate::ipc::IpcEvent::SystemBell { surface });
    }
}
