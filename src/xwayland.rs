//! xwayland-satellite integration.
//!
//! X11 apps run through a separate `xwayland-satellite` process and reach the
//! compositor as ordinary XDG surfaces. Satellite starts eagerly and binds its
//! own socket; avoiding the on-demand `-listenfd` handoff prevents its known
//! keyboard-initialization race with multi-layout XKB configurations.

use std::path::Path;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

const MAX_DISPLAY: u32 = 50;

/// How long the `--test-listenfd-support` probe may take before we give up
/// on the binary entirely.
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// How long a freshly spawned satellite may take to create its X11 socket
/// before we declare that display attempt failed. A timeout ends the search
/// (see `TIMED_OUT`); only an early exit moves on to the next display.
const READY_TIMEOUT: Duration = Duration::from_secs(5);

const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// `wait_until_ready_for` failure reason for a satellite that stayed alive
/// but never created its socket. `setup` treats this one as final: a wedged
/// binary would burn the same timeout on every remaining display number, so
/// X11 is disabled instead of retried.
const TIMED_OUT: &str = "timed out waiting for the X11 socket";

pub struct Satellite {
    /// PID of the spawned child, kept so the compositor can tell an X11
    /// window apart from a native Wayland one (`rule { xwayland = ... }`)
    /// by comparing a surface's client PID against this one -- every X11
    /// app arrives as one of satellite's own Wayland surfaces.
    pub pid: u32,
    /// DISPLAY value exported for this child, retained so SIGCHLD cleanup
    /// removes only the value TideWM itself installed.
    pub display_name: String,
}

/// Spawn `xwayland-satellite :N` eagerly and export `DISPLAY=:N` for every
/// process spawned afterward. Fails soft: any problem (binary missing, too
/// old, spawn error, display never coming up) logs a warning and returns
/// `None` so X11 apps just don't work rather than the compositor failing
/// to start.
///
/// `DISPLAY` is exported only after the X11 socket for the chosen display
/// actually exists and the child is still alive, so clients spawned right
/// after startup cannot race satellite's own socket setup, and a satellite
/// that dies immediately (for example because another X server grabbed the
/// display between our free-display check and its bind) leaves no poisoned
/// environment behind -- the next display number is tried instead.
pub fn setup(path: &str) -> Option<Satellite> {
    if !probe(path) {
        return None;
    }

    try_displays(|display| {
        if display_in_use(display) {
            return Attempt::Skip;
        }
        let display_name = format!(":{display}");

        let mut child = match crate::child_command(path)
            .arg(&display_name)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(err) => {
                tracing::warn!(%err, path, "Failed to spawn xwayland-satellite; X11 apps won't work");
                return Attempt::Stop;
            }
        };

        match wait_until_ready(&mut child, display) {
            Ok(()) => {
                let pid = child.id();
                tracing::info!(pid, display = %display_name, "Spawned xwayland-satellite");
                crate::track_child(child);
                // Threads already exist here, so this goes to the child
                // overlay instead of the process environment.
                crate::session_env::set_runtime("DISPLAY", &display_name);
                Attempt::Ready(Satellite { pid, display_name })
            }
            Err(reason) => attempt_after_failure(&display_name, reason),
        }
    })
}

/// Maps a failed readiness wait to the next step of the search, and says why.
/// A timeout is final: the next display would wait just as long.
fn attempt_after_failure<T>(display_name: &str, reason: &'static str) -> Attempt<T> {
    if reason == TIMED_OUT {
        tracing::warn!(
            display = %display_name,
            "xwayland-satellite never created its socket, disabling X11 instead of trying more displays"
        );
        return Attempt::Stop;
    }
    tracing::warn!(
        display = %display_name,
        reason,
        "xwayland-satellite did not bring up its display; trying the next one"
    );
    Attempt::Failed
}

/// What one display attempt in [`try_displays`] came to.
enum Attempt<T> {
    /// The display is taken by someone else; do not start anything on it.
    Skip,
    /// The satellite is up on this display.
    Ready(T),
    /// The attempt failed in a way another display number may fix, such as a
    /// raced bind that made the child exit early.
    Failed,
    /// Give up on X11 entirely: the binary cannot be spawned or it is wedged,
    /// and every later display number would only repeat the wait.
    Stop,
}

/// Runs `attempt` on display numbers in order until one is ready or one asks
/// to stop.
fn try_displays<T>(mut attempt: impl FnMut(u32) -> Attempt<T>) -> Option<T> {
    for display in 0..MAX_DISPLAY {
        match attempt(display) {
            Attempt::Ready(value) => return Some(value),
            Attempt::Stop => return None,
            Attempt::Skip | Attempt::Failed => {}
        }
    }
    tracing::warn!("no usable X11 display number found, disabling xwayland-satellite");
    None
}

/// Wait until the satellite's X11 socket exists while the child is still
/// alive. A child that exits first (bind failure on a raced display, crash)
/// and a socket that never appears are both failures; the child is reaped
/// or killed-and-reaped so nothing is left behind either way.
fn wait_until_ready(child: &mut Child, display: u32) -> Result<(), &'static str> {
    let socket = format!("/tmp/.X11-unix/X{display}");
    wait_until_ready_for(child, Path::new(&socket), READY_TIMEOUT)
}

/// Testable form of [`wait_until_ready`] with the timeout injected so a
/// timeout can be exercised without sleeping for `READY_TIMEOUT`, and the
/// socket path is a parameter so tests never depend on `/tmp/.X11-unix`.
fn wait_until_ready_for(
    child: &mut Child,
    socket: &Path,
    timeout: Duration,
) -> Result<(), &'static str> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                tracing::debug!(?status, "xwayland-satellite exited during startup");
                return Err("child exited before creating its socket");
            }
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(%err, "error polling xwayland-satellite startup");
                return Err("error polling child");
            }
        }
        if socket.exists() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            kill_and_reap(child);
            return Err(TIMED_OUT);
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

fn kill_and_reap(child: &mut Child) {
    if let Err(err) = child.kill() {
        tracing::debug!(%err, "error killing xwayland-satellite child");
    }
    if let Err(err) = child.wait() {
        tracing::debug!(%err, "error reaping xwayland-satellite child");
    }
}

/// Poll a child with a deadline instead of blocking on `wait()` forever: a
/// wedged binary must not stall compositor startup. Kills and reaps the
/// child on timeout.
fn wait_with_timeout(child: &mut Child, timeout: Duration) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(%err, "error waiting for xwayland-satellite child");
                return None;
            }
        }
        if Instant::now() >= deadline {
            kill_and_reap(child);
            return None;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Cheap existence/version check: every `xwayland-satellite` since 0.7
/// recognizes `--test-listenfd-support` and exits zero on it. We don't
/// actually use listenfd downstream (see module docs), just its presence
/// as a version marker.
fn probe(path: &str) -> bool {
    let mut child = match crate::child_command(path)
        .args([":0", "--test-listenfd-support"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            tracing::warn!(
                %err, path,
                "xwayland-satellite not found -- X11 apps disabled \
                 (install xwayland-satellite, or set xwayland.enabled = false to silence)"
            );
            return false;
        }
    };

    match wait_with_timeout(&mut child, PROBE_TIMEOUT) {
        Some(status) if status.success() => true,
        Some(_) => {
            tracing::warn!(
                path,
                "xwayland-satellite is too old (need >= 0.7) -- X11 apps disabled"
            );
            false
        }
        None => {
            tracing::warn!(
                path,
                "xwayland-satellite probe did not exit in time -- X11 apps disabled"
            );
            false
        }
    }
}

/// Display-number pre-filter: both the lock file and the unix socket absent
/// means *probably* free. This is only a hint, not a guarantee -- another X
/// server can claim the display between this check and satellite's bind.
/// `wait_until_ready` detects that loss after the fact and `setup` retries
/// the next number, so the race costs one failed spawn instead of leaving
/// a dead `DISPLAY` exported.
fn display_in_use(n: u32) -> bool {
    std::path::Path::new(&format!("/tmp/.X{n}-lock")).exists()
        || std::path::Path::new(&format!("/tmp/.X11-unix/X{n}")).exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::Duration;

    /// A socket path under a directory that does not exist, so it can never
    /// appear whatever else runs on the machine.
    fn never_created_socket() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("tidewm-test-{}-missing/X0", std::process::id()))
    }

    #[test]
    fn a_timed_out_satellite_is_killed_and_reaped() {
        // `sleep 30` never creates the socket or exits, so the only way out
        // is the timeout.
        let mut child = Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("spawn sleep");
        let result = wait_until_ready_for(
            &mut child,
            &never_created_socket(),
            Duration::from_millis(150),
        );
        assert_eq!(result, Err(TIMED_OUT));
        // The child was killed and reaped, not left behind.
        assert!(matches!(child.try_wait(), Ok(Some(_))));
    }

    #[test]
    fn an_early_satellite_exit_is_not_a_timeout() {
        let mut child = Command::new("true").spawn().expect("spawn true");
        let result = wait_until_ready_for(
            &mut child,
            &never_created_socket(),
            Duration::from_millis(150),
        );
        assert_eq!(result, Err("child exited before creating its socket"));
        assert_ne!(result, Err(TIMED_OUT));
    }

    #[test]
    fn a_timeout_ends_the_search_but_an_early_exit_tries_the_next_display() {
        // Display 0: the child exits at once (raced bind), so display 1 is
        // tried. Display 1: the child hangs, so the search stops there and
        // display 2 is never attempted.
        let socket = never_created_socket();
        let mut attempts = Vec::new();
        let found: Option<u32> = try_displays(|display| {
            attempts.push(display);
            let mut child = if display == 0 {
                Command::new("true").spawn().expect("spawn true")
            } else {
                Command::new("sleep")
                    .arg("30")
                    .spawn()
                    .expect("spawn sleep")
            };
            match wait_until_ready_for(&mut child, &socket, Duration::from_millis(150)) {
                Ok(()) => Attempt::Ready(display),
                Err(reason) => attempt_after_failure(&format!(":{display}"), reason),
            }
        });
        assert_eq!(found, None);
        assert_eq!(attempts, vec![0, 1]);
    }
}
