//! Per-client state and the trust check that gates privileged globals.

use smithay::{
    reexports::wayland_server::{
        backend::{ClientData, ClientId, DisconnectReason},
        Client,
    },
    wayland::{compositor::CompositorClientState, security_context::SecurityContext},
};

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
    /// Present only for clients accepted through a
    /// `wp_security_context_v1` listener. Privileged global filters use
    /// this marker; the metadata is also retained for diagnostics/policy.
    pub security_context: Option<SecurityContext>,
    /// The connecting process, held as a pidfd; see `PeerProcess`. `None` for
    /// in-process test clients.
    pub peer: Option<super::PeerProcess>,
    pub(crate) disconnect_sender: Option<smithay::reexports::calloop::channel::Sender<ClientId>>,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, client_id: ClientId, _reason: DisconnectReason) {
        if let Some(sender) = &self.disconnect_sender {
            let _ = sender.send(client_id);
        }
    }
}

/// Only clients connected to TideWM's ordinary socket are trusted with
/// desktop-control protocols. A sandboxed application still receives the
/// regular compositor/shell/input globals, but cannot become the session
/// locker or IME, inject keys, or scrape/control the clipboard globally.
pub(crate) fn trusted_client(client: &Client) -> bool {
    client
        .get_data::<ClientState>()
        .is_none_or(|state| state.security_context.is_none())
}
