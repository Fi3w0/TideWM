use smithay::wayland::security_context::{
    SecurityContext, SecurityContextHandler, SecurityContextListenerSource,
};

use crate::Tide;

impl SecurityContextHandler for Tide {
    fn context_created(&mut self, source: SecurityContextListenerSource, context: SecurityContext) {
        let result = self
            .loop_handle
            .insert_source(source, move |client_stream, _, state| {
                let client_state = crate::state::ClientState {
                    security_context: Some(context.clone()),
                    peer: crate::state::PeerProcess::of_stream(&client_stream),
                    ..Default::default()
                };
                if let Err(err) = state
                    .display_handle
                    .insert_client(client_stream, std::sync::Arc::new(client_state))
                {
                    tracing::warn!(%err, "Failed to register security-context Wayland client");
                }
            });
        if let Err(err) = result {
            tracing::warn!(%err, "Failed to register security-context listener");
        }
    }
}
