//! The session lock gate for wlr-foreign-toplevel requests. A taskbar must
//! not close, maximize or fullscreen windows behind the lock screen.
//! Activate is refused by `activate_toplevel` itself, and minimize is a
//! no-op, so neither is listed here.

use wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_handle_v1::Request;

use crate::{state::SessionLock, Tide};

/// Whether `request` must be dropped because the session is locked.
pub(super) fn refuses(state: &Tide, request: &Request) -> bool {
    let refused = !matches!(state.session_lock, SessionLock::Unlocked)
        && matches!(
            request,
            Request::Close
                | Request::SetMaximized
                | Request::UnsetMaximized
                | Request::SetFullscreen { .. }
                | Request::UnsetFullscreen
        );
    if refused {
        tracing::debug!("wlr-foreign-toplevel request refused while locked");
    }
    refused
}
