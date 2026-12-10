//! `kill-window` and `signal-window`: signal the process on the other end of
//! the focused window's Wayland connection, and nothing else.

use crate::config::WindowSignal;

use super::Tide;

impl Tide {
    /// Sends `signal` to the focused window's client process. The pid comes
    /// from the connection's kernel-verified credentials, never from a
    /// request argument. Refused when the pid is not a single ordinary
    /// process (0, 1, or the compositor itself) or when the window belongs
    /// to the X11 bridge: every X11 app shares that one client, so signaling
    /// it would take all of them down.
    pub(crate) fn signal_focused_client(&mut self, signal: WindowSignal) -> Result<(), String> {
        let surface = self
            .focused_window_surface()
            .ok_or_else(|| "no focused window".to_string())?;
        if self.is_xwayland_surface(&surface) {
            return Err(
                "that window is an X11 window: its client is the shared X11 bridge, signaling it would close every X11 app"
                    .to_string(),
            );
        }
        let pid = self
            .client_pid(&surface)
            .ok_or_else(|| "the window's client is gone".to_string())?;
        if pid <= 1 || pid == std::process::id() as i32 {
            return Err(format!("refusing to signal pid {pid}"));
        }
        send_signal(pid, signal)?;
        tracing::info!(pid, signal = signal.name(), "Signaled window client");
        Ok(())
    }
}

pub(super) fn send_signal(pid: i32, signal: WindowSignal) -> Result<(), String> {
    // SAFETY: kill(2) takes two integers and touches no memory. The caller
    // guarantees `pid > 1`, so it never addresses a process group or every
    // process, and `signal` comes from the fixed `WindowSignal` list.
    let result = unsafe { libc::kill(pid, signal.number()) };
    if result == 0 {
        Ok(())
    } else {
        Err(format!(
            "could not send {} to pid {pid}: {}",
            signal.name(),
            std::io::Error::last_os_error()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signals_reach_the_target_process_with_the_requested_number() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("sleep is available");
        let pid = child.id() as i32;
        send_signal(pid, WindowSignal::Kill).unwrap();
        let status = child.wait().unwrap();
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(libc::SIGKILL));
    }
}
