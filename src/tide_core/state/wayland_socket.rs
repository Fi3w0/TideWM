//! The Wayland listening socket, client intake and display dispatch source.

use std::{ffi::OsString, sync::Arc};

use smithay::{
    reexports::{
        calloop::{generic::Generic, EventLoop, Interest, Mode, PostAction},
        wayland_server::Display,
    },
    wayland::{compositor::CompositorClientState, socket::ListeningSocketSource},
};

use crate::tide_core::accept_backoff::{AcceptBackoff, AcceptGuard};

use super::{ClientState, Tide};

impl Tide {
    pub(super) fn init_wayland_listener(
        display: Display<Tide>,
        event_loop: &mut EventLoop<Tide>,
    ) -> OsString {
        // Creates a new listening socket, automatically choosing the next available `wayland` socket name.
        let listening_socket = ListeningSocketSource::new_auto().unwrap();

        // Get the name of the listening socket.
        // Clients will connect to this socket.
        let socket_name = listening_socket.socket_name().to_os_string();

        let loop_handle = event_loop.handle();

        let (disconnect_sender, disconnect_source) =
            smithay::reexports::calloop::channel::channel();
        loop_handle
            .insert_source(disconnect_source, |event, _, state: &mut Tide| {
                if let smithay::reexports::calloop::channel::Event::Msg(client_id) = event {
                    state.handle_client_disconnect(client_id);
                }
            })
            .expect("Failed to init the client-disconnect event source.");

        let sender_for_clients = disconnect_sender.clone();
        let backoff = AcceptBackoff::new(loop_handle.clone());
        let socket_token = loop_handle
            .insert_source(
                AcceptGuard::new(listening_socket, "Wayland socket accept", backoff.clone()),
                move |client_stream, _, state| {
                    // Inside the callback, you should insert the client into the display.
                    //
                    // You may also associate some data with the client when inserting the client.
                    let peer = super::PeerProcess::of_stream(&client_stream);
                    if let Err(err) = state.display_handle.insert_client(
                        client_stream,
                        Arc::new(ClientState {
                            compositor_state: CompositorClientState::default(),
                            security_context: None,
                            peer,
                            disconnect_sender: Some(sender_for_clients.clone()),
                        }),
                    ) {
                        if crate::fd_limit::is_fd_exhaustion(&err) {
                            crate::fd_limit::note_if_exhausted("Wayland client accept", &err);
                        } else {
                            tracing::warn!(%err, "Failed to register incoming Wayland client");
                        }
                    }
                },
            )
            .expect("Failed to init the wayland event source.");
        backoff.attach(socket_token);

        // You also need to add the display itself to the event loop, so that client events will be processed by wayland-server.
        loop_handle
            .insert_source(
                Generic::new(display, Interest::READ, Mode::Level),
                |_, display, state| {
                    // Safety: we don't drop the display
                    if let Err(err) = unsafe { display.get_mut().dispatch_clients(state) } {
                        tracing::error!(%err, "Wayland display dispatch failed; stopping cleanly");
                        state.loop_signal.stop();
                        return Ok(PostAction::Remove);
                    }
                    Ok(PostAction::Continue)
                },
            )
            .unwrap();

        socket_name
    }
}
