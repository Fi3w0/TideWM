//! Keeps the compositor alive when accepting a client runs out of
//! descriptors.
//!
//! Smithay's `ListeningSocketSource` returns the `accept` error from its
//! event callback, and calloop ends the whole event loop on a callback error.
//! With the open-file limit exhausted (`EMFILE`/`ENFILE`) that would make a
//! burst of new clients take the session down. This wrapper turns that one
//! error into a rate-limited warning and leaves the connection in the
//! backlog; the next wakeup retries once descriptors are free again.

use std::io;

use smithay::reexports::calloop::{EventSource, Poll, PostAction, Readiness, Token, TokenFactory};

pub(super) struct AcceptGuard<S>(pub S);

impl<S> EventSource for AcceptGuard<S>
where
    S: EventSource<Error = io::Error>,
{
    type Event = S::Event;
    type Metadata = S::Metadata;
    type Ret = S::Ret;
    type Error = io::Error;

    fn process_events<F>(
        &mut self,
        readiness: Readiness,
        token: Token,
        callback: F,
    ) -> Result<PostAction, Self::Error>
    where
        F: FnMut(Self::Event, &mut Self::Metadata) -> Self::Ret,
    {
        match self.0.process_events(readiness, token, callback) {
            Err(err) if crate::fd_limit::is_fd_exhaustion(&err) => {
                crate::fd_limit::note_if_exhausted("Wayland socket accept", &err);
                Ok(PostAction::Continue)
            }
            other => other,
        }
    }

    fn register(
        &mut self,
        poll: &mut Poll,
        token_factory: &mut TokenFactory,
    ) -> smithay::reexports::calloop::Result<()> {
        self.0.register(poll, token_factory)
    }

    fn reregister(
        &mut self,
        poll: &mut Poll,
        token_factory: &mut TokenFactory,
    ) -> smithay::reexports::calloop::Result<()> {
        self.0.reregister(poll, token_factory)
    }

    fn unregister(&mut self, poll: &mut Poll) -> smithay::reexports::calloop::Result<()> {
        self.0.unregister(poll)
    }
}
