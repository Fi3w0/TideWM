//! Runs the chooser program and returns its one answer line.
//!
//! The program is user-configured but its output is untrusted, so every
//! resource it can touch is bounded: the answer is cut off past a byte
//! limit, the whole run has a deadline, and a program that ignores its stdin
//! or never answers is killed rather than waited for. It runs in its own
//! process group so a shell wrapper's children die with it.
//!
//! Nothing here touches compositor state. [`run`] blocks, so the caller runs
//! it on a worker thread.

use std::{
    fmt,
    io::{Read, Write},
    os::unix::process::{CommandExt, ExitStatusExt},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

/// How often a waiting run notices cancellation and exit.
const POLL: Duration = Duration::from_millis(15);
/// Time a terminated chooser gets to exit before SIGKILL.
const TERM_GRACE: Duration = Duration::from_millis(300);
/// Stderr lines forwarded to the log per run.
const MAX_LOGGED_STDERR_LINES: usize = 20;

pub(crate) struct Limits {
    pub(crate) timeout: Duration,
    /// Longest answer line, in bytes, not counting the newline.
    pub(crate) max_line: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RunError {
    Spawn(String),
    Timeout,
    /// A newer request replaced this one.
    Cancelled,
    TooLarge,
    /// Exit status 0 with nothing on stdout.
    NoAnswer,
    NotUtf8,
    BadExit(String),
    Io(String),
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(why) => write!(f, "could not start: {why}"),
            Self::Timeout => f.write_str("timed out"),
            Self::Cancelled => f.write_str("replaced by a newer request"),
            Self::TooLarge => f.write_str("answer is too long"),
            Self::NoAnswer => f.write_str("exited without an answer"),
            Self::NotUtf8 => f.write_str("answer is not UTF-8"),
            Self::BadExit(status) => write!(f, "exited with {status}"),
            Self::Io(why) => write!(f, "I/O error: {why}"),
        }
    }
}

enum Reading {
    Line(Vec<u8>),
    /// Stdout closed before a newline; whatever arrived is the candidate.
    Eof(Vec<u8>),
    TooLarge,
    Failed(String),
}

/// Starts `command`, feeds it `request`, and returns the first stdout line
/// once the program has exited with status 0. `cancel` is polled so a newer
/// request can end this one early.
pub(crate) fn run(
    mut command: Command,
    request: Vec<u8>,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<String, RunError> {
    command
        .env("TIDEWM_CHOOSER", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = command
        .spawn()
        .map_err(|err| RunError::Spawn(err.to_string()))?;
    let deadline = Instant::now() + limits.timeout;

    // Each pipe has its own thread so a child that never reads stdin, or
    // floods stderr, cannot stall the wait. They end when the pipes close.
    let stdin = child.stdin.take();
    thread::spawn(move || {
        if let Some(mut stdin) = stdin {
            // A chooser may answer without reading the request; a broken
            // pipe then is not an error.
            let _ = stdin.write_all(&request);
        }
    });
    if let Some(stderr) = child.stderr.take() {
        thread::spawn(move || forward_stderr(stderr));
    }
    let (tx, rx) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        let max = limits.max_line;
        thread::spawn(move || read_line(stdout, max, tx));
    } else {
        drop(tx);
    }

    let answer = loop {
        if let Err(err) = check(cancel, deadline) {
            terminate(&mut child);
            return Err(err);
        }
        let wait = deadline.saturating_duration_since(Instant::now()).min(POLL);
        match rx.recv_timeout(wait) {
            Ok(message) => break message,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break Reading::Eof(Vec::new()),
        }
    };
    let bytes = match answer {
        Reading::Line(bytes) | Reading::Eof(bytes) => bytes,
        Reading::TooLarge => {
            terminate(&mut child);
            return Err(RunError::TooLarge);
        }
        Reading::Failed(why) => {
            terminate(&mut child);
            return Err(RunError::Io(why));
        }
    };

    // The answer only counts once the program exits cleanly.
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(err) => {
                terminate(&mut child);
                return Err(RunError::Io(err.to_string()));
            }
        }
        if let Err(err) = check(cancel, deadline) {
            terminate(&mut child);
            return Err(err);
        }
        thread::sleep(POLL);
    };
    if !status.success() {
        return Err(RunError::BadExit(describe_status(status)));
    }
    if bytes.is_empty() {
        return Err(RunError::NoAnswer);
    }
    String::from_utf8(bytes).map_err(|_| RunError::NotUtf8)
}

fn check(cancel: &AtomicBool, deadline: Instant) -> Result<(), RunError> {
    if cancel.load(Ordering::Acquire) {
        Err(RunError::Cancelled)
    } else if Instant::now() >= deadline {
        Err(RunError::Timeout)
    } else {
        Ok(())
    }
}

fn read_line(mut stdout: impl Read, max: usize, tx: mpsc::Sender<Reading>) {
    let mut line = Vec::new();
    let mut chunk = [0u8; 4096];
    let message = loop {
        match stdout.read(&mut chunk) {
            Ok(0) => break Reading::Eof(line),
            Ok(count) => {
                let chunk = &chunk[..count];
                let newline = chunk.iter().position(|byte| *byte == b'\n');
                line.extend_from_slice(&chunk[..newline.unwrap_or(count)]);
                if line.len() > max {
                    break Reading::TooLarge;
                }
                if newline.is_some() {
                    break Reading::Line(line);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err) => break Reading::Failed(err.to_string()),
        }
    };
    let _ = tx.send(message);
}

/// Logs the first few stderr lines and discards the rest, so a chatty
/// chooser neither fills the pipe nor the log.
fn forward_stderr(mut stderr: impl Read) {
    let mut text = Vec::new();
    let mut chunk = [0u8; 2048];
    let mut logged = 0;
    while let Ok(count) = stderr.read(&mut chunk) {
        if count == 0 {
            break;
        }
        text.extend_from_slice(&chunk[..count]);
        while let Some(end) = text.iter().position(|byte| *byte == b'\n') {
            let rest = text.split_off(end + 1);
            if logged < MAX_LOGGED_STDERR_LINES {
                let line = String::from_utf8_lossy(&text);
                let line: String = line.trim_end().chars().take(300).collect();
                tracing::debug!(line, "screencast chooser stderr");
                logged += 1;
            }
            text = rest;
        }
        // An unterminated line is dropped once it grows past a page.
        text.truncate(4096);
    }
}

fn describe_status(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("status {code}"),
        (None, Some(signal)) => format!("signal {signal}"),
        _ => "an unknown status".to_string(),
    }
}

/// Stops the chooser and its process group, then reaps it: SIGTERM, a short
/// grace, then SIGKILL.
fn terminate(child: &mut Child) {
    signal_group(child, libc::SIGTERM);
    let end = Instant::now() + TERM_GRACE;
    while Instant::now() < end {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    signal_group(child, libc::SIGKILL);
    let _ = child.kill();
    let _ = child.wait();
}

/// Signals the chooser's process group. The child leads its own group (see
/// `process_group(0)` in [`run`]) and is not yet reaped when this runs, so
/// its pid cannot have been recycled.
fn signal_group(child: &Child, signal: libc::c_int) {
    let Ok(pid) = libc::pid_t::try_from(child.id()) else {
        return;
    };
    if pid <= 1 {
        return;
    }
    // Safety: `kill` takes plain integers and touches no memory. A negative
    // pid addresses the group led by the unreaped child checked above.
    unsafe {
        libc::kill(-pid, signal);
    }
}

/// A cancel flag shared between a pending chooser and the runner.
pub(crate) type CancelFlag = Arc<AtomicBool>;

#[cfg(test)]
#[path = "runner_tests.rs"]
mod tests;
