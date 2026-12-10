//! Picks: IPC requests that wait for the user (`pick-window`,
//! `pick-color`, `pick-region`) and answer with one line when they end.

use std::{io::Write, os::unix::net::UnixStream, time::Duration};

use serde_json::json;
use smithay::reexports::calloop::RegistrationToken;

use super::ipc::ConnectionLease;

/// What a waiting pick answers with when the click comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickKind {
    /// `pick-window`: the window under the click.
    Window,
    /// `pick-color`: the composited pixel under the click.
    Color,
}

/// A `pick-window` or `pick-color` request waiting for its click. One at a
/// time; a newer request of either kind replaces the waiting one.
pub(crate) struct WindowPick {
    pub(crate) kind: PickKind,
    pub(crate) stream: UnixStream,
    pub(crate) _connection_lease: ConnectionLease,
    pub(crate) timer: Option<RegistrationToken>,
}

impl WindowPick {
    /// Writes the one reply line, which ends the request. A client that
    /// cannot take one short line into an empty socket buffer has gone, and
    /// there is nobody to retry for.
    pub(crate) fn reply(mut self, result: Result<serde_json::Value, &str>) {
        reply_once(&mut self.stream, result);
    }
}

/// Writes the one reply line of a request that waited for the user (a pick).
pub(crate) fn reply_once(stream: &mut UnixStream, result: Result<serde_json::Value, &str>) {
    let reply = match result {
        Ok(data) => json!({ "ok": true, "data": data }),
        Err(error) => json!({ "ok": false, "error": error }),
    };
    let mut line = serde_json::to_vec(&reply).unwrap_or_default();
    line.push(b'\n');
    let _ = stream.set_nonblocking(true);
    if let Err(error) = stream.write_all(&line) {
        tracing::debug!(%error, "pick reply not delivered");
    }
}

/// Whether the client behind a waiting request hung up. A client that went
/// away must not swallow the user's next click.
pub(crate) fn client_gone(stream: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut poll = libc::pollfd {
        fd: stream.as_raw_fd(),
        events: 0,
        revents: 0,
    };
    // Safety: one valid pollfd for an owned live fd, nonblocking timeout.
    let failed = unsafe { libc::poll(&mut poll, 1, 0) } < 0;
    failed || poll.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
}

pub(crate) const PICK_DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const PICK_MAX_TIMEOUT: Duration = Duration::from_secs(120);
