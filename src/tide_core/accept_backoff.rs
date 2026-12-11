//! Keeps the compositor alive and quiet when accepting a connection fails.
//!
//! Both listening sockets (the Wayland one and the IPC one) are level
//! triggered. Smithay's `ListeningSocketSource` hands the `accept` error to
//! calloop, which then ends the whole event loop; and a source that logs and
//! returns `Continue` would be woken again at once because the connection is
//! still queued, spinning at full CPU while descriptors stay exhausted
//! (`EMFILE`/`ENFILE`) or memory is short (`ENOMEM`/`ENOBUFS`).
//!
//! [`AcceptBackoff`] turns a failed accept into a rate-limited warning,
//! disables the source, and re-enables it from a one-shot timer. The queued
//! connection stays in the backlog and is accepted after the pause.

use std::{cell::Cell, io, rc::Rc, time::Duration};

use smithay::reexports::calloop::{
    timer::{TimeoutAction, Timer},
    EventSource, LoopHandle, Poll, PostAction, Readiness, RegistrationToken, Token, TokenFactory,
};

/// Pause before a source that failed to accept is tried again.
pub(crate) const RETRY_DELAY: Duration = Duration::from_millis(250);

/// Shared by a listening source and the code that pauses it. `D` is the
/// event loop's data type.
pub(crate) struct AcceptBackoff<'l, D> {
    handle: LoopHandle<'l, D>,
    token: Rc<Cell<Option<RegistrationToken>>>,
    delay: Duration,
}

impl<D> Clone for AcceptBackoff<'_, D> {
    fn clone(&self) -> Self {
        Self {
            handle: self.handle.clone(),
            token: self.token.clone(),
            delay: self.delay,
        }
    }
}

impl<'l, D: 'l> AcceptBackoff<'l, D> {
    pub(crate) fn new(handle: LoopHandle<'l, D>) -> Self {
        Self::with_delay(handle, RETRY_DELAY)
    }

    fn with_delay(handle: LoopHandle<'l, D>, delay: Duration) -> Self {
        Self {
            handle,
            token: Rc::new(Cell::new(None)),
            delay,
        }
    }

    /// Records the token `insert_source` returned for the guarded source, so
    /// the timer can find it again.
    pub(crate) fn attach(&self, token: RegistrationToken) {
        self.token.set(Some(token));
    }

    /// Logs a failed accept (rate limited) and pauses the source. Returns the
    /// `PostAction` the source callback must return. A connection that was
    /// aborted before `accept` could take it needs no pause.
    pub(crate) fn failed(&self, what: &str, err: &io::Error) -> PostAction {
        if matches!(
            err.kind(),
            io::ErrorKind::ConnectionAborted | io::ErrorKind::Interrupted
        ) {
            return PostAction::Continue;
        }
        crate::fd_limit::note_accept_failure(what, err);
        let Some(token) = self.token.get() else {
            return PostAction::Continue;
        };
        let handle = self.handle.clone();
        let armed = self
            .handle
            .insert_source(Timer::from_duration(self.delay), move |_, _, _| {
                let _ = handle.enable(&token);
                TimeoutAction::Drop
            });
        match armed {
            Ok(_) => PostAction::Disable,
            // Without a timer the source would never come back: keep it
            // enabled and accept the spin over a deaf compositor.
            Err(_) => PostAction::Continue,
        }
    }
}

/// Wraps an accepting event source (Smithay's `ListeningSocketSource`) so a
/// failed accept pauses it through [`AcceptBackoff`] instead of ending the
/// event loop.
pub(crate) struct AcceptGuard<'l, S, D> {
    inner: S,
    what: &'static str,
    backoff: AcceptBackoff<'l, D>,
}

impl<'l, S, D: 'l> AcceptGuard<'l, S, D> {
    pub(crate) fn new(inner: S, what: &'static str, backoff: AcceptBackoff<'l, D>) -> Self {
        Self {
            inner,
            what,
            backoff,
        }
    }
}

impl<'l, S, D: 'l> EventSource for AcceptGuard<'l, S, D>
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
        match self.inner.process_events(readiness, token, callback) {
            Err(err) => Ok(self.backoff.failed(self.what, &err)),
            Ok(action) => Ok(action),
        }
    }

    fn register(
        &mut self,
        poll: &mut Poll,
        token_factory: &mut TokenFactory,
    ) -> smithay::reexports::calloop::Result<()> {
        self.inner.register(poll, token_factory)
    }

    fn reregister(
        &mut self,
        poll: &mut Poll,
        token_factory: &mut TokenFactory,
    ) -> smithay::reexports::calloop::Result<()> {
        self.inner.reregister(poll, token_factory)
    }

    fn unregister(&mut self, poll: &mut Poll) -> smithay::reexports::calloop::Result<()> {
        self.inner.unregister(poll)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::reexports::calloop::{
        ping::{make_ping, PingSource},
        EventLoop,
    };
    use std::{cell::RefCell, time::Instant};

    /// A ping source whose first `failures` dispatches fail like an accept
    /// without descriptors would, without consuming the ping.
    struct Flaky {
        inner: PingSource,
        failures: Rc<Cell<u32>>,
    }

    impl EventSource for Flaky {
        type Event = ();
        type Metadata = ();
        type Ret = ();
        type Error = io::Error;

        fn process_events<F>(
            &mut self,
            readiness: Readiness,
            token: Token,
            callback: F,
        ) -> Result<PostAction, io::Error>
        where
            F: FnMut((), &mut ()),
        {
            if self.failures.get() > 0 {
                self.failures.set(self.failures.get() - 1);
                return Err(io::Error::from_raw_os_error(libc::EMFILE));
            }
            self.inner
                .process_events(readiness, token, callback)
                .map_err(io::Error::other)
        }

        fn register(
            &mut self,
            poll: &mut Poll,
            token_factory: &mut TokenFactory,
        ) -> smithay::reexports::calloop::Result<()> {
            self.inner.register(poll, token_factory)
        }

        fn reregister(
            &mut self,
            poll: &mut Poll,
            token_factory: &mut TokenFactory,
        ) -> smithay::reexports::calloop::Result<()> {
            self.inner.reregister(poll, token_factory)
        }

        fn unregister(&mut self, poll: &mut Poll) -> smithay::reexports::calloop::Result<()> {
            self.inner.unregister(poll)
        }
    }

    fn run_for(event_loop: &mut EventLoop<'static, ()>, span: Duration) {
        let end = Instant::now() + span;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            event_loop
                .dispatch(Some(left.min(Duration::from_millis(5))), &mut ())
                .expect("dispatch");
        }
    }

    #[test]
    fn a_failed_accept_pauses_the_source_then_resumes_it() {
        let mut event_loop: EventLoop<'static, ()> = EventLoop::try_new().expect("loop");
        let handle = event_loop.handle();
        let (ping, source) = make_ping().expect("ping");
        let failures = Rc::new(Cell::new(3));
        let dispatches = Rc::new(RefCell::new(0_u32));
        let backoff = AcceptBackoff::with_delay(handle.clone(), Duration::from_millis(150));
        let guard = AcceptGuard::new(
            Flaky {
                inner: source,
                failures: failures.clone(),
            },
            "test accept",
            backoff.clone(),
        );
        let seen = dispatches.clone();
        let token = handle
            .insert_source(guard, move |_, _, _| *seen.borrow_mut() += 1)
            .expect("insert");
        backoff.attach(token);
        ping.ping();

        // The first dispatch fails and pauses the source. While it is
        // paused the still-pending ping must not wake the loop again: a
        // level-triggered source left enabled would burn through all three
        // failures within a few milliseconds.
        run_for(&mut event_loop, Duration::from_millis(100));
        assert_eq!(failures.get(), 2, "one failure, then the source slept");
        assert_eq!(*dispatches.borrow(), 0);

        // Each retry fails once more (two more pauses), then the ping gets
        // through.
        run_for(&mut event_loop, Duration::from_millis(600));
        assert_eq!(failures.get(), 0);
        assert_eq!(*dispatches.borrow(), 1);
    }

    #[test]
    fn aborted_connections_do_not_pause_the_source() {
        let event_loop: EventLoop<'static, ()> = EventLoop::try_new().expect("loop");
        let backoff = AcceptBackoff::new(event_loop.handle());
        let aborted = io::Error::from(io::ErrorKind::ConnectionAborted);
        assert!(matches!(
            backoff.failed("test accept", &aborted),
            PostAction::Continue
        ));
    }
}
