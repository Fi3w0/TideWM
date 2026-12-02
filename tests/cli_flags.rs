//! Command-line behavior of the two shipped binaries that has to be checked
//! through a real process: exit codes, streams, and what must not happen
//! (a blocked read, a created file, a socket connection).

use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
};

/// A scratch directory that is removed afterwards.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("tidewm-cli-{name}-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs `child` to completion, failing the test instead of hanging when it
/// does not exit within `limit`.
fn finish(mut child: Child, limit: Duration) -> Output {
    let start = Instant::now();
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            panic!("process did not exit within {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn run(mut command: Command) -> Output {
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    finish(child, Duration::from_secs(20))
}

/// `TideWM` with an empty environment plus `HOME` pointing at `home`, so no
/// real configuration or session is ever reachable.
fn tidewm(home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_TideWM"));
    command.env_clear().env("HOME", home).args(args);
    command
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn validate_accepts_a_clean_file_and_rejects_a_broken_one() {
    let scratch = Scratch::new("validate");
    let good = scratch.path().join("good.wave");
    std::fs::write(&good, "engine = classic\n").unwrap();
    let out = run(tidewm(
        scratch.path(),
        &["--validate", "-c", good.to_str().unwrap()],
    ));
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "ok\n");

    let bad = scratch.path().join("bad.wave");
    std::fs::write(&bad, "engine = \nebb {\n").unwrap();
    let out = run(tidewm(
        scratch.path(),
        &["--validate", "-c", bad.to_str().unwrap()],
    ));
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).starts_with("error: "),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn validate_reports_a_missing_file_without_creating_anything() {
    let scratch = Scratch::new("validate-missing");
    let missing = scratch.path().join("nope.wave");
    let out = run(tidewm(
        scratch.path(),
        &["--validate", "-c", missing.to_str().unwrap()],
    ));
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("cannot read config"),
        "{}",
        text(&out.stderr)
    );
    let entries: Vec<_> = std::fs::read_dir(scratch.path()).unwrap().collect();
    assert!(entries.is_empty(), "validation created {entries:?}");
}

#[test]
fn validate_does_not_block_on_a_fifo() {
    let scratch = Scratch::new("validate-fifo");
    let fifo = scratch.path().join("config.wave");
    match Command::new("mkfifo").arg(&fifo).status() {
        Ok(status) if status.success() => {}
        _ => {
            eprintln!("mkfifo is not available, skipping");
            return;
        }
    }
    // No writer ever opens the FIFO: a blocking open would hang here.
    let out = run(tidewm(
        scratch.path(),
        &["--validate", "-c", fifo.to_str().unwrap()],
    ));
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("not a regular file"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn validate_without_any_config_location_asks_for_a_path_and_creates_nothing() {
    let scratch = Scratch::new("validate-no-home");
    let tmp = scratch.path().join("tmp");
    std::fs::create_dir(&tmp).unwrap();
    // Neither HOME nor XDG_CONFIG_HOME: the normal lookup would create a
    // private directory under the temp dir.
    let mut command = Command::new(env!("CARGO_BIN_EXE_TideWM"));
    command.env_clear().env("TMPDIR", &tmp).arg("--validate");
    let out = run(command);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("-c"), "{}", text(&out.stderr));
    let entries: Vec<_> = std::fs::read_dir(&tmp).unwrap().collect();
    assert!(entries.is_empty(), "validation created {entries:?}");
}

#[test]
fn validate_refuses_help_and_version_next_to_it() {
    let scratch = Scratch::new("validate-help");
    for args in [
        ["--validate", "--help"],
        ["--help", "--validate"],
        ["--validate", "--version"],
    ] {
        let out = run(tidewm(scratch.path(), &args));
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(
            text(&out.stderr).contains("cannot be combined with --validate"),
            "{args:?}: {}",
            text(&out.stderr)
        );
    }
    // Standalone, both still print and exit 0.
    for flag in ["--help", "--version"] {
        let out = run(tidewm(scratch.path(), &[flag]));
        assert_eq!(out.status.code(), Some(0), "{flag}");
        assert!(text(&out.stdout).contains("TideWM"), "{flag}");
    }
}

fn tidectl(runtime: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tidectl"));
    command
        .env_clear()
        .env("XDG_RUNTIME_DIR", runtime)
        .args(args);
    command
}

#[test]
fn tidectl_help_and_version_win_by_position_before_any_other_flag() {
    let scratch = Scratch::new("tidectl-flags");
    let run_args = |args: &[&str]| run(tidectl(scratch.path(), args));

    let out = run_args(&["--help", "--socket"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("USAGE:"));

    let out = run_args(&["--version", "--help"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(text(&out.stdout).starts_with("tidectl "));
    assert!(!text(&out.stdout).contains("USAGE:"));

    let out = run_args(&["--help", "--version"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(text(&out.stdout).contains("USAGE:"));

    let out = run_args(&["-V"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(text(&out.stdout).starts_with("tidectl "));
}

#[test]
fn tidectl_subscribe_rejects_a_typo_before_it_looks_for_a_socket() {
    let scratch = Scratch::new("tidectl-subscribe");
    let socket = scratch.path().join("absent.sock");
    let out = run(tidectl(
        scratch.path(),
        &["--socket", socket.to_str().unwrap(), "subscribe", "windows"],
    ));
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(stderr.contains("unknown event 'windows'"), "{stderr}");
    assert!(!stderr.contains("absent.sock"), "{stderr}");
}

#[test]
fn validate_reports_located_warnings_and_suggestions_from_includes() {
    let scratch = Scratch::new("located-warnings");
    let main = scratch.path().join("config.wave");
    let included = scratch.path().join("input.wave");
    std::fs::write(
        &main,
        "include \"input.wave\"\nlayuot = bsp\nlayout = unknown\n         vrr = unknown\nworkspace_gaps = \"missing 4\"\n         inpt {\n    repeat_rate = 25\n}\n         theme {\n    primary = #ffffff\n}\n         bind Super+F10 { not-an-action }\n         shader example {\n    stage {\n        svae = name\n    }\n}\n",
    )
    .unwrap();
    std::fs::write(
        &included,
        "# Leading comment\ninput {\n    repeat_delay = [1, 2]\n         touchpda { }\n    touchpad {\n        tap_to_clik = true\n         accel_speed = 2\n    }\n}\n",
    )
    .unwrap();

    let args = ["--validate", "-c", main.to_str().unwrap()];
    let normal = run(tidewm(scratch.path(), &args));
    assert_eq!(normal.status.code(), Some(0), "{}", text(&normal.stderr));
    let strict = run(tidewm(scratch.path(), &[&args[..], &["--strict"]].concat()));
    assert_eq!(strict.status.code(), Some(1), "{}", text(&strict.stderr));
    assert_eq!(normal.stderr, strict.stderr);

    let stderr = text(&strict.stderr);
    for (path, line, message) in [
        (&included, 3, "Expected an integer"),
        (&included, 4, "did you mean \"touchpad\""),
        (&included, 6, "did you mean \"tap_to_click\""),
        (&included, 7, "Expected accel_speed from -1.0 to 1.0"),
        (&main, 2, "did you mean \"layout\""),
        (&main, 3, "Unknown layout"),
        (&main, 4, "Unknown adaptive_sync"),
        (&main, 5, "Invalid workspace or pixel value"),
        (&main, 6, "did you mean \"input\""),
        (&main, 12, "Unknown action"),
        (&main, 15, "did you mean \"save\""),
    ] {
        let prefix = format!("warning: {}:{line}: ", path.display());
        let matches = stderr
            .lines()
            .filter(|warning| warning.starts_with(&prefix) && warning.contains(message))
            .count();
        assert_eq!(matches, 1, "{prefix}{message}\n{stderr}");
    }
    assert_eq!(stderr.lines().count(), 11, "{stderr}");
}

#[test]
fn shipped_wave_example_validates_without_warnings() {
    let scratch = Scratch::new("validate-shipped-wave");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("share/defaults/ebb.wave");
    let out = run(tidewm(
        scratch.path(),
        &["--validate", "--strict", "-c", path.to_str().unwrap()],
    ));
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "ok\n");
    assert!(out.stderr.is_empty(), "{}", text(&out.stderr));
}
