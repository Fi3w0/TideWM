//! Persistent panic log written to the user's state directory.
//!
//! On a native session TideWM's stderr goes to a display-manager log that the
//! next login overwrites, so a session-ending panic otherwise leaves no trace.

use std::{
    backtrace::Backtrace,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    panic::{self, PanicHookInfo},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_LOG_BYTES: u64 = 256 * 1024;

/// Installs a panic hook that appends a crash report to the persistent log
/// before chaining to the previous hook so stderr output stays unchanged.
pub fn install() {
    let state_home = std::env::var_os("XDG_STATE_HOME");
    let home = std::env::var_os("HOME");
    let Some(path) = log_path_from(state_home, home) else {
        return;
    };
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let unix_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_secs());
        let current = std::thread::current();
        let thread = current.name().unwrap_or("<unnamed>");
        let location = info
            .location()
            .map(|loc| (loc.file(), loc.line(), loc.column()));
        let message = panic_text(info);
        let backtrace = Backtrace::force_capture().to_string();
        let report = format_report(
            unix_secs,
            env!("CARGO_PKG_VERSION"),
            thread,
            location,
            &message,
            &backtrace,
        );
        // Never panic or block inside a panic hook; discard any I/O failure.
        let _ = append_report(&path, &report);
        previous(info);
    }));
}

fn log_path_from(state_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    if let Some(state_home) = state_home.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(state_home);
        if path.is_absolute() {
            return Some(path.join("tidewm").join("crash.log"));
        }
    }
    if let Some(home) = home.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(home);
        if path.is_absolute() {
            return Some(path.join(".local/state/tidewm/crash.log"));
        }
    }
    None
}

fn format_report(
    unix_secs: u64,
    version: &str,
    thread: &str,
    location: Option<(&str, u32, u32)>,
    message: &str,
    backtrace: &str,
) -> String {
    let location = match location {
        Some((file, line, column)) => format!("{file}:{line}:{column}"),
        None => "unknown".to_string(),
    };
    format!(
        "=== TideWM panic ===\n\
         unix_time: {unix_secs}\n\
         version: {version}\n\
         thread: {thread}\n\
         location: {location}\n\
         message: {message}\n\
         backtrace:\n\
         {backtrace}\n\n"
    )
}

fn panic_text(info: &PanicHookInfo<'_>) -> String {
    if let Some(&text) = info.payload().downcast_ref::<&str>() {
        text.to_string()
    } else if let Some(text) = info.payload().downcast_ref::<String>() {
        text.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

fn rotated_path(path: &Path) -> PathBuf {
    let mut rotated = path.as_os_str().to_os_string();
    rotated.push(".1");
    PathBuf::from(rotated)
}

fn append_report(path: &Path, report: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > MAX_LOG_BYTES {
            let _ = fs::rename(path, rotated_path(path));
        }
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(report.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn log_path_prefers_state_home_and_falls_back_to_home() {
        assert_eq!(
            log_path_from(
                Some(OsString::from("/var/state")),
                Some(OsString::from("/home/fiw")),
            ),
            Some(PathBuf::from("/var/state/tidewm/crash.log"))
        );
        assert_eq!(
            log_path_from(None, Some(OsString::from("/home/fiw"))),
            Some(PathBuf::from("/home/fiw/.local/state/tidewm/crash.log"))
        );
        assert_eq!(
            log_path_from(Some(OsString::from("")), Some(OsString::from("/home/fiw"))),
            Some(PathBuf::from("/home/fiw/.local/state/tidewm/crash.log"))
        );
        assert_eq!(
            log_path_from(
                Some(OsString::from("relative/state")),
                Some(OsString::from("/home/fiw")),
            ),
            Some(PathBuf::from("/home/fiw/.local/state/tidewm/crash.log"))
        );
        assert_eq!(log_path_from(None, Some(OsString::from(""))), None);
        assert_eq!(
            log_path_from(None, Some(OsString::from("relative/home"))),
            None
        );
        assert_eq!(
            log_path_from(
                Some(OsString::from("relative/state")),
                Some(OsString::from("relative/home")),
            ),
            None
        );
        assert_eq!(log_path_from(None, None), None);
    }

    #[test]
    fn format_report_includes_all_fields_and_unknown_location() {
        let report = format_report(
            1_796_800_000,
            "0.92.37",
            "main",
            Some(("src/capture.rs", 1115, 57)),
            "internal error: entered unreachable code",
            "0: frame_a\n1: frame_b",
        );
        assert_eq!(
            report,
            "=== TideWM panic ===\n\
             unix_time: 1796800000\n\
             version: 0.92.37\n\
             thread: main\n\
             location: src/capture.rs:1115:57\n\
             message: internal error: entered unreachable code\n\
             backtrace:\n\
             0: frame_a\n\
             1: frame_b\n\n"
        );

        let unknown = format_report(0, "0.92.37", "<unnamed>", None, "boom", "trace");
        assert!(unknown.contains("unix_time: 0\n"));
        assert!(unknown.contains("version: 0.92.37\n"));
        assert!(unknown.contains("thread: <unnamed>\n"));
        assert!(unknown.contains("location: unknown\n"));
        assert!(unknown.contains("message: boom\n"));
        assert!(unknown.contains("backtrace:\ntrace\n\n"));
    }

    #[test]
    fn append_report_creates_appends_and_rotates() {
        let dir = std::env::temp_dir().join(format!("tidewm-crash-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("tidewm").join("crash.log");

        append_report(&path, "first report\n").unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        append_report(&path, "second report\n").unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "first report\nsecond report\n"
        );

        let rotated = dir.join("tidewm").join("crash.log.1");
        fs::write(&rotated, "older backup").unwrap();
        let oversized = vec![b'x'; MAX_LOG_BYTES as usize + 1];
        fs::write(&path, &oversized).unwrap();
        append_report(&path, "after rotation\n").unwrap();

        assert!(rotated.exists());
        assert_eq!(
            fs::read(&rotated).unwrap().len(),
            MAX_LOG_BYTES as usize + 1
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "after rotation\n");

        let _ = fs::remove_dir_all(&dir);
    }
}
