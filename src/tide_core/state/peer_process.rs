//! The process on the other end of a Wayland connection, held as a pidfd so a
//! signal can never land on a different process that inherited its pid.

use std::{
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::net::UnixStream,
    },
    process,
};

use crate::config::WindowSignal;

/// Who connected, taken when the connection is accepted.
pub struct PeerProcess {
    /// The peer's pid from `SO_PEERCRED` at connect time.
    pub pid: i32,
    /// A handle to that exact process: `SO_PEERPIDFD` (Linux 6.5), else
    /// `pidfd_open` straight after accept. `None` on kernels with neither.
    pub pidfd: Option<OwnedFd>,
}

impl PeerProcess {
    /// Reads the peer of a freshly accepted connection. `None` when the
    /// kernel does not report credentials for it.
    pub(crate) fn of_stream(stream: &UnixStream) -> Option<Self> {
        let fd = stream.as_raw_fd();
        let pid = peer_pid(fd)?;
        let pidfd = peer_pidfd(fd).or_else(|| open_pidfd(pid));
        Some(Self { pid, pidfd })
    }

    /// Sends `signal` to the process the connection came from, through the
    /// pidfd when there is one.
    pub(crate) fn signal(&self, signal: WindowSignal) -> Result<(), String> {
        send_signal(self.pid, self.pidfd.as_ref(), signal)
    }
}

fn peer_pid(fd: RawFd) -> Option<i32> {
    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `credentials` and `length` are live locals of exactly the size
    // `SO_PEERCRED` writes (`length` says so), and `fd` is a socket the
    // caller holds open for the duration of the call.
    let result = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut credentials as *mut libc::ucred).cast(),
            &mut length,
        )
    };
    (result == 0 && credentials.pid > 0).then_some(credentials.pid)
}

fn peer_pidfd(fd: RawFd) -> Option<OwnedFd> {
    let mut pidfd: libc::c_int = -1;
    let mut length = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: `pidfd` and `length` are live locals sized for one `c_int`,
    // which is what `SO_PEERPIDFD` writes; `fd` stays open for the call.
    let result = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERPIDFD,
            (&mut pidfd as *mut libc::c_int).cast(),
            &mut length,
        )
    };
    if result != 0 || pidfd < 0 {
        return None;
    }
    // SAFETY: on success the kernel installed a new descriptor in this
    // process and `pidfd` is its number, owned by nobody else.
    Some(unsafe { OwnedFd::from_raw_fd(pidfd) })
}

fn open_pidfd(pid: i32) -> Option<OwnedFd> {
    // SAFETY: pidfd_open(2) takes a pid and flags, no pointers.
    let result = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if result < 0 {
        return None;
    }
    // SAFETY: on success the syscall returned a new descriptor that only
    // this call knows about.
    Some(unsafe { OwnedFd::from_raw_fd(result as RawFd) })
}

/// Sends `signal` through `pidfd` when given, else straight to `pid`.
/// Refuses pid 0 and 1 and the compositor itself here, so no caller can
/// forget to. A pidfd whose process has exited answers "already exited"
/// instead of hitting whatever reused the pid.
pub(crate) fn send_signal(
    pid: i32,
    pidfd: Option<&OwnedFd>,
    signal: WindowSignal,
) -> Result<(), String> {
    if pid <= 1 || pid == process::id() as i32 {
        return Err(format!("refusing to signal pid {pid}"));
    }
    let result = match pidfd {
        // SAFETY: pidfd_send_signal(2) takes a descriptor we own, a signal
        // number from the fixed `WindowSignal` list, a null siginfo and zero
        // flags: no memory is read or written.
        Some(fd) => unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                fd.as_raw_fd(),
                signal.number(),
                std::ptr::null::<libc::siginfo_t>(),
                0,
            )
        },
        // SAFETY: kill(2) takes two integers and touches no memory. `pid > 1`
        // was checked above, so it never addresses a process group or every
        // process, and `signal` comes from the fixed `WindowSignal` list.
        None => unsafe { libc::kill(pid, signal.number()) as libc::c_long },
    };
    if result == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        return Err(format!(
            "the window's client process (pid {pid}) has already exited"
        ));
    }
    Err(format!(
        "could not send {} to pid {pid}: {error}",
        signal.name()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn the_peer_of_a_socket_is_this_process_with_a_pidfd() {
        let (a, _b) = UnixStream::pair().unwrap();
        let peer = PeerProcess::of_stream(&a).expect("socketpair credentials");
        assert_eq!(peer.pid, process::id() as i32);
        assert!(peer.pidfd.is_some(), "pidfd_open works on a recent kernel");
    }

    #[test]
    fn signals_reach_the_target_process_with_the_requested_number() {
        for use_pidfd in [false, true] {
            let mut child = process::Command::new("sleep")
                .arg("30")
                .spawn()
                .expect("sleep is available");
            let pid = child.id() as i32;
            let pidfd = use_pidfd.then(|| open_pidfd(pid).expect("pidfd_open"));
            send_signal(pid, pidfd.as_ref(), WindowSignal::Kill).unwrap();
            let status = child.wait().unwrap();
            assert_eq!(status.signal(), Some(libc::SIGKILL), "pidfd {use_pidfd}");
        }
    }

    #[test]
    fn a_pidfd_never_signals_whoever_reuses_the_pid() {
        let mut child = process::Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("sleep is available");
        let pid = child.id() as i32;
        let pidfd = open_pidfd(pid).expect("pidfd_open");
        child.kill().unwrap();
        child.wait().unwrap();
        // The process is gone and reaped. Through the pidfd that is a clean
        // error, with no chance of reaching a new process with the same pid.
        let error = send_signal(pid, Some(&pidfd), WindowSignal::Term).unwrap_err();
        assert!(error.contains("already exited"), "{error}");
    }

    #[test]
    fn pid_zero_one_and_the_compositor_are_refused_whatever_the_handle() {
        for pid in [0, 1, -5, process::id() as i32] {
            let error = send_signal(pid, None, WindowSignal::Term).unwrap_err();
            assert!(
                error.starts_with("refusing to signal pid"),
                "{pid}: {error}"
            );
        }
    }
}
