//! `tidectl doctor` check for the compositor's open-file headroom.

use super::{compositor_pid, Check, Verdict};
use std::path::Path;

/// Reads the compositor's descriptor usage and soft limit from procfs.
/// Reading procfs rather than asking over IPC keeps the check working when
/// descriptor exhaustion has already stopped the compositor from accepting
/// connections. `None` when the socket names no live process (a stale
/// socket), so a stopped compositor adds no line.
pub(super) fn check(socket: &Path) -> Option<Check> {
    let pid = compositor_pid(socket)?;
    if !Path::new(&format!("/proc/{pid}")).exists() {
        return None;
    }
    Some(match compositor_fd_usage(pid) {
        Some((open, soft)) => assessment(open, soft),
        None => Check::new(
            "file descriptors",
            Verdict::Skip,
            "could not read the compositor's fd usage".to_string(),
        ),
    })
}

/// Lowest soft `RLIMIT_NOFILE` that leaves room for a busy session: around
/// a hundred clients need several hundred descriptors.
const MIN_COMFORTABLE_FD_LIMIT: u64 = 4096;

/// Percentage of the soft limit above which the compositor is close to
/// refusing clients.
const FD_USAGE_WARN_PERCENT: u64 = 80;

/// Judges descriptor headroom: a low soft limit or high usage warns.
fn assessment(open: u64, soft: u64) -> Check {
    let percent = open.saturating_mul(100).checked_div(soft).unwrap_or(100);
    let (verdict, advice) = if percent >= FD_USAGE_WARN_PERCENT {
        (
            Verdict::Warn,
            "; close to the limit, new clients and IPC connections may fail with EMFILE",
        )
    } else if soft < MIN_COMFORTABLE_FD_LIMIT {
        (
            Verdict::Warn,
            "; soft limit is low for many clients (TideWM raises it to the hard limit at startup, check the session's hard limit)",
        )
    } else {
        (Verdict::Pass, "")
    };
    Check::new(
        "file descriptors",
        verdict,
        format!("{open} open of {soft} soft limit ({percent}%){advice}"),
    )
}

/// `(open descriptors, soft limit)` of a process, from procfs.
fn compositor_fd_usage(pid: i64) -> Option<(u64, u64)> {
    let open = std::fs::read_dir(format!("/proc/{pid}/fd")).ok()?.count() as u64;
    let limits = std::fs::read_to_string(format!("/proc/{pid}/limits")).ok()?;
    let soft = parse_soft_nofile(&limits)?;
    Some((open, soft))
}

/// Soft "Max open files" from `/proc/<pid>/limits`; `unlimited` is `u64::MAX`.
fn parse_soft_nofile(limits: &str) -> Option<u64> {
    let line = limits
        .lines()
        .find(|line| line.starts_with("Max open files"))?;
    let soft = line.split_whitespace().nth(3)?;
    if soft == "unlimited" {
        Some(u64::MAX)
    } else {
        soft.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assessment_warns_on_low_limits_and_high_usage() {
        assert_eq!(assessment(200, 524_288).verdict, Verdict::Pass);
        assert_eq!(assessment(100, 1024).verdict, Verdict::Warn);
        assert_eq!(assessment(900, 8192).verdict, Verdict::Pass);
        assert_eq!(assessment(7000, 8192).verdict, Verdict::Warn);
        assert_eq!(assessment(1, 0).verdict, Verdict::Warn);
    }

    #[test]
    fn soft_nofile_comes_from_the_limits_table() {
        let text = "Limit Soft Limit Hard Limit Units\nMax open files            1024                 524288               files\n";
        assert_eq!(parse_soft_nofile(text), Some(1024));
        assert_eq!(
            parse_soft_nofile("Max open files unlimited unlimited files"),
            Some(u64::MAX)
        );
        assert_eq!(parse_soft_nofile("nothing"), None);
    }
}
