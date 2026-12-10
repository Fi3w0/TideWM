//! The compositor's open-file limit.
//!
//! Every Wayland client costs several descriptors (socket, shm and dmabuf
//! fds, explicit-sync fences, cursor and keymap duplicates), so the usual
//! 1024 soft `RLIMIT_NOFILE` runs out with around a hundred clients. At
//! startup the soft limit is raised to the hard limit (capped, see
//! [`MAX_SOFT_LIMIT`]). Programs started by TideWM get the original limit
//! back before exec, because many of them (`select()` users, old Xlib
//! programs) misbehave with a very large soft limit.
//!
//! niri does the same (`store_and_increase_nofile_rlimit` in
//! `utils/spawning.rs`); this module also reports usage for `tidectl perf`
//! and rate-limits the warning for fd exhaustion.

use std::{
    io,
    os::unix::process::CommandExt,
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

/// Upper bound for the raised soft limit. A hard limit of "infinity" (or
/// the 2^30 some container runtimes set) would make per-process fd tables
/// and `close_range` loops in children needlessly expensive. The kernel's
/// default `fs.nr_open` is 1048576, which is already far above any
/// realistic client count.
pub(crate) const MAX_SOFT_LIMIT: u64 = 1 << 20;

/// `RLIMIT_NOFILE` as the kernel reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NofileLimit {
    pub soft: u64,
    pub hard: u64,
}

/// What [`raise_soft_limit`] did, for the startup log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Raise {
    /// The soft limit was already at its target.
    Unchanged(NofileLimit),
    Raised {
        from: NofileLimit,
        to: u64,
    },
}

/// Soft limit to ask for given the current limits, or `None` when the soft
/// limit already reaches it.
pub(crate) fn raise_target(limit: NofileLimit) -> Option<u64> {
    let target = limit.hard.min(MAX_SOFT_LIMIT);
    (target > limit.soft).then_some(target)
}

// The limit TideWM started with, restored in children. `RAISED` is written
// last, so a child that sees it set also sees both values.
static ORIGINAL_SOFT: AtomicU64 = AtomicU64::new(0);
static ORIGINAL_HARD: AtomicU64 = AtomicU64::new(0);
static RAISED: AtomicBool = AtomicBool::new(false);

fn get_limit() -> io::Result<NofileLimit> {
    let mut raw = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // Safety: `raw` is a valid, writable rlimit for the duration of the call.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut raw) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(NofileLimit {
        soft: from_rlim(raw.rlim_cur),
        hard: from_rlim(raw.rlim_max),
    })
}

/// `rlim_t` is 32 bits wide on 32-bit glibc: values that do not fit
/// saturate to the largest representable limit.
fn to_rlim(value: u64) -> libc::rlim_t {
    libc::rlim_t::try_from(value).unwrap_or(libc::rlim_t::MAX)
}

// `rlim_t` is `u32` or `u64` depending on the target and never wider, so
// widening with `as` is lossless; it is a no-op cast on 64-bit targets.
#[allow(clippy::unnecessary_cast)]
fn from_rlim(value: libc::rlim_t) -> u64 {
    value as u64
}

fn set_limit(soft: u64, hard: u64) -> io::Result<()> {
    let raw = libc::rlimit {
        rlim_cur: to_rlim(soft),
        rlim_max: to_rlim(hard),
    };
    // Safety: `raw` is a valid rlimit that outlives the call.
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raw) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The current limits of this process.
pub(crate) fn current() -> Option<NofileLimit> {
    get_limit().ok()
}

/// Raises the soft limit and remembers the original one for children. Fails
/// soft: on error the compositor keeps running with the limit it has.
pub(crate) fn raise_soft_limit() -> io::Result<Raise> {
    let original = get_limit()?;
    let Some(target) = raise_target(original) else {
        return Ok(Raise::Unchanged(original));
    };
    // Stored before the raise: a spawn that races a failed raise still
    // restores the unchanged limit, which is harmless.
    ORIGINAL_SOFT.store(original.soft, Ordering::Relaxed);
    ORIGINAL_HARD.store(original.hard, Ordering::Relaxed);
    RAISED.store(true, Ordering::Release);
    if let Err(err) = set_limit(target, original.hard) {
        RAISED.store(false, Ordering::Release);
        return Err(err);
    }
    Ok(Raise::Raised {
        from: original,
        to: target,
    })
}

/// Raises the limit at startup and logs the outcome. Call after tracing is
/// set up and before any thread or client exists.
pub(crate) fn raise_and_log() {
    match raise_soft_limit() {
        Ok(Raise::Raised { from, to }) => tracing::info!(
            soft_from = from.soft,
            soft_to = to,
            hard = from.hard,
            "Raised the open file limit; spawned programs get the original soft limit"
        ),
        Ok(Raise::Unchanged(limit)) => tracing::debug!(
            soft = limit.soft,
            hard = limit.hard,
            "Open file limit already at its maximum"
        ),
        Err(err) => tracing::warn!(
            %err,
            "Could not raise the open file limit; many clients may exhaust descriptors"
        ),
    }
}

/// Makes `command` start with the limit TideWM started with. Every program
/// TideWM launches goes through `child_command`, which calls this.
pub(crate) fn restore_on_exec(command: &mut Command) {
    // Safety: the hook performs atomic loads and one `setrlimit` syscall,
    // captures nothing, and allocates nothing, so it is safe between fork
    // and exec.
    unsafe {
        command.pre_exec(|| {
            restore_in_child();
            Ok(())
        });
    }
}

/// Pre-exec hook body: puts the original limit back in a child. Only
/// atomic loads and one `setrlimit` call, so it is safe between fork and
/// exec. A failure is ignored: the child then keeps the raised limit,
/// which is only a compatibility nuisance.
pub(crate) fn restore_in_child() {
    if !RAISED.load(Ordering::Acquire) {
        return;
    }
    let raw = libc::rlimit {
        rlim_cur: to_rlim(ORIGINAL_SOFT.load(Ordering::Relaxed)),
        rlim_max: to_rlim(ORIGINAL_HARD.load(Ordering::Relaxed)),
    };
    // Safety: `raw` is a valid rlimit on the stack; `setrlimit` is a plain
    // syscall wrapper and async-signal-safe.
    unsafe {
        libc::setrlimit(libc::RLIMIT_NOFILE, &raw);
    }
}

/// Number of descriptors this process has open, or `None` without procfs.
pub(crate) fn open_fd_count() -> Option<u64> {
    let entries = std::fs::read_dir("/proc/self/fd").ok()?.count() as u64;
    // The directory handle used for the listing is itself in the list.
    Some(entries.saturating_sub(1))
}

/// True for "out of descriptors" errors: per-process `EMFILE` and
/// system-wide `ENFILE`.
pub(crate) fn is_fd_exhaustion(err: &io::Error) -> bool {
    matches!(
        err.raw_os_error(),
        Some(code) if code == libc::EMFILE || code == libc::ENFILE
    )
}

/// Counts events and says when a warning is due: the first one at once,
/// then at most one per interval, carrying the number of events since.
#[derive(Default)]
pub(crate) struct WarnLimiter {
    last: Option<Instant>,
    pending: u64,
}

impl WarnLimiter {
    const INTERVAL: Duration = Duration::from_secs(10);

    pub(crate) fn note(&mut self, now: Instant) -> Option<u64> {
        self.pending += 1;
        if self
            .last
            .is_some_and(|last| now.duration_since(last) < Self::INTERVAL)
        {
            return None;
        }
        self.last = Some(now);
        Some(std::mem::take(&mut self.pending))
    }
}

static EXHAUSTION_WARNING: Mutex<Option<WarnLimiter>> = Mutex::new(None);
static ACCEPT_WARNING: Mutex<Option<WarnLimiter>> = Mutex::new(None);

/// Number of events to report if a warning is due now.
fn warning_due(limiter: &Mutex<Option<WarnLimiter>>) -> Option<u64> {
    let mut guard = limiter
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard
        .get_or_insert_with(WarnLimiter::default)
        .note(Instant::now())
}

/// Logs one rate-limited warning when `err` is fd exhaustion; other errors
/// are ignored. `what` names the failed operation.
pub(crate) fn note_if_exhausted(what: &str, err: &io::Error) {
    if !is_fd_exhaustion(err) {
        return;
    }
    let Some(failures) = warning_due(&EXHAUSTION_WARNING) else {
        return;
    };
    // The open count is left out on purpose: reading it needs a descriptor
    // for `/proc/self/fd`, which is exactly what just ran out.
    let limit = current();
    tracing::warn!(
        what,
        failures,
        soft_limit = limit.map(|limit| limit.soft),
        hard_limit = limit.map(|limit| limit.hard),
        %err,
        "Out of file descriptors; clients and IPC connections may fail"
    );
}

/// Logs a failed `accept` (rate limited): fd exhaustion with the limits, any
/// other error with its message.
pub(crate) fn note_accept_failure(what: &str, err: &io::Error) {
    if is_fd_exhaustion(err) {
        note_if_exhausted(what, err);
    } else if let Some(failures) = warning_due(&ACCEPT_WARNING) {
        tracing::warn!(what, failures, %err, "Accepting a connection failed; retrying shortly");
    }
}

/// `{"open", "soft_limit", "hard_limit"}` for `tidectl perf`.
pub(crate) fn snapshot_json() -> serde_json::Value {
    let limit = current();
    serde_json::json!({
        "open": open_fd_count(),
        "soft_limit": limit.map(|limit| limit.soft),
        "hard_limit": limit.map(|limit| limit.hard),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(soft: u64, hard: u64) -> NofileLimit {
        NofileLimit { soft, hard }
    }

    #[test]
    fn raises_to_the_hard_limit() {
        assert_eq!(raise_target(limit(1024, 524_288)), Some(524_288));
    }

    #[test]
    fn leaves_a_soft_limit_that_is_already_at_the_hard_limit() {
        assert_eq!(raise_target(limit(4096, 4096)), None);
    }

    #[test]
    fn caps_an_unlimited_or_huge_hard_limit() {
        assert_eq!(raise_target(limit(1024, u64::MAX)), Some(MAX_SOFT_LIMIT));
        assert_eq!(
            raise_target(limit(1024, 1_073_741_816)),
            Some(MAX_SOFT_LIMIT)
        );
    }

    #[test]
    fn never_lowers_a_soft_limit_above_the_cap() {
        assert_eq!(raise_target(limit(MAX_SOFT_LIMIT * 2, u64::MAX)), None);
    }

    #[test]
    fn recognizes_fd_exhaustion_errors_only() {
        assert!(is_fd_exhaustion(&io::Error::from_raw_os_error(
            libc::EMFILE
        )));
        assert!(is_fd_exhaustion(&io::Error::from_raw_os_error(
            libc::ENFILE
        )));
        assert!(!is_fd_exhaustion(&io::Error::from_raw_os_error(
            libc::EAGAIN
        )));
        assert!(!is_fd_exhaustion(&io::Error::other("no code")));
    }

    #[test]
    fn warning_limiter_reports_first_then_at_most_once_per_interval() {
        let mut limiter = WarnLimiter::default();
        let start = Instant::now();
        assert_eq!(limiter.note(start), Some(1));
        assert_eq!(limiter.note(start + Duration::from_secs(1)), None);
        assert_eq!(limiter.note(start + Duration::from_secs(9)), None);
        assert_eq!(limiter.note(start + Duration::from_secs(11)), Some(3));
        assert_eq!(limiter.note(start + Duration::from_secs(12)), None);
    }

    #[test]
    fn counts_this_processs_open_descriptors() {
        let before = open_fd_count().expect("procfs");
        let file = std::fs::File::open("/proc/self/limits").expect("open");
        assert_eq!(open_fd_count(), Some(before + 1));
        drop(file);
        assert_eq!(open_fd_count(), Some(before));
    }

    /// Soft and hard "Max open files" from a `/proc/<pid>/limits` text.
    fn parse_limits_line(text: &str) -> (u64, u64) {
        let line = text
            .lines()
            .find(|line| line.starts_with("Max open files"))
            .expect("limits line");
        let mut fields = line.split_whitespace().skip(3);
        let mut next = || {
            let field = fields.next().expect("limit field");
            if field == "unlimited" {
                u64::MAX
            } else {
                field.parse().expect("number")
            }
        };
        (next(), next())
    }

    #[test]
    fn spawned_children_get_the_original_limit_back() {
        let Some(hard) = current().map(|limit| limit.hard).filter(|hard| *hard > 512) else {
            return;
        };
        // Start from a small soft limit so the raise is visible, then raise
        // the way startup does.
        let original = 512;
        set_limit(original, hard).expect("lower the soft limit");
        let raised = raise_soft_limit().expect("raise");
        assert!(matches!(raised, Raise::Raised { .. }), "{raised:?}");
        assert!(current().expect("limits").soft > original);

        let output = crate::child_command("sh")
            .args(["-c", "cat /proc/self/limits"])
            .output()
            .expect("spawn child");
        let (soft, child_hard) = parse_limits_line(&String::from_utf8_lossy(&output.stdout));
        assert_eq!(soft, original);
        assert_eq!(child_hard, hard);

        // The compositor itself keeps the raised limit.
        assert!(current().expect("limits").soft > original);
    }

    #[test]
    fn parses_the_proc_limits_line() {
        let text = "Limit Soft Limit Hard Limit Units\nMax open files            1024                 524288               files\n";
        assert_eq!(parse_limits_line(text), (1024, 524_288));
    }
}
