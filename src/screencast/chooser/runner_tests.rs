use super::*;

fn sh(script: &str) -> Command {
    let mut command = Command::new("sh");
    command.arg("-c").arg(script);
    command
}

fn limits(timeout_ms: u64) -> Limits {
    Limits {
        timeout: Duration::from_millis(timeout_ms),
        max_line: 1024,
    }
}

fn run_script(script: &str, request: &[u8], timeout_ms: u64) -> Result<String, RunError> {
    run(
        sh(script),
        request.to_vec(),
        &limits(timeout_ms),
        &AtomicBool::new(false),
    )
}

/// Runs a script that must fail fast, returning how long it took.
fn timed(script: &str, request: &[u8], timeout_ms: u64) -> (Result<String, RunError>, Duration) {
    let start = Instant::now();
    let result = run_script(script, request, timeout_ms);
    (result, start.elapsed())
}

#[test]
fn returns_the_first_line_of_a_clean_run() {
    assert_eq!(
        run_script("cat >/dev/null; echo '{\"a\":1}'; echo second", b"{}", 5000),
        Ok("{\"a\":1}".to_string())
    );
}

#[test]
fn request_reaches_stdin_and_stdin_closes() {
    // `cat` only exits when stdin closes.
    assert_eq!(run_script("cat", b"hello\n", 5000), Ok("hello".to_string()));
}

#[test]
fn child_sees_the_chooser_marker() {
    assert_eq!(
        run_script("echo $TIDEWM_CHOOSER", b"", 5000),
        Ok("1".to_string())
    );
}

#[test]
fn an_answer_without_a_newline_is_still_an_answer() {
    assert_eq!(run_script("printf abc", b"", 5000), Ok("abc".to_string()));
}

#[test]
fn nonzero_exit_fails_even_with_an_answer() {
    assert_eq!(
        run_script("echo '{}'; exit 3", b"", 5000),
        Err(RunError::BadExit("status 3".into()))
    );
}

#[test]
fn silence_is_not_an_answer() {
    assert_eq!(run_script("true", b"", 5000), Err(RunError::NoAnswer));
}

#[test]
fn non_utf8_is_rejected() {
    assert_eq!(
        run_script("printf '\\377\\376\\n'", b"", 5000),
        Err(RunError::NotUtf8)
    );
}

#[test]
fn a_missing_program_fails_to_spawn() {
    let result = run(
        Command::new("/nonexistent/tidewm-chooser"),
        Vec::new(),
        &limits(1000),
        &AtomicBool::new(false),
    );
    assert!(matches!(result, Err(RunError::Spawn(_))), "{result:?}");
}

#[test]
fn an_oversized_line_is_cut_off_and_the_child_killed() {
    let (result, took) = timed(
        "head -c 100000 /dev/zero | tr '\\0' a; sleep 30",
        b"",
        20_000,
    );
    assert_eq!(result, Err(RunError::TooLarge));
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn an_endless_unterminated_stream_is_cut_off() {
    let (result, took) = timed("yes | tr -d '\\n'", b"", 20_000);
    assert_eq!(result, Err(RunError::TooLarge));
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn a_chooser_that_never_answers_is_killed_at_the_deadline() {
    let (result, took) = timed("sleep 30", b"", 300);
    assert_eq!(result, Err(RunError::Timeout));
    assert!(took >= Duration::from_millis(300), "{took:?}");
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn a_slow_partial_line_times_out() {
    let (result, took) = timed("printf '{\"version\":1,'; sleep 30", b"", 300);
    assert_eq!(result, Err(RunError::Timeout));
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn an_answer_followed_by_a_hang_times_out() {
    let (result, took) = timed("echo '{}'; sleep 30", b"", 300);
    assert_eq!(result, Err(RunError::Timeout));
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn a_shell_wrappers_children_die_with_it() {
    // The marker file is written only if the grandchild outlives the kill.
    let dir = std::env::temp_dir().join(format!("tidewm-chooser-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let marker = dir.join("survived");
    let script = format!("(sleep 1.2; touch '{}') & wait", marker.display());
    let (result, _) = timed(&script, b"", 300);
    assert_eq!(result, Err(RunError::Timeout));
    thread::sleep(Duration::from_millis(1800));
    let survived = marker.exists();
    std::fs::remove_dir_all(&dir).ok();
    assert!(!survived, "a grandchild outlived the chooser");
}

#[test]
fn a_chooser_that_ignores_a_huge_request_still_answers() {
    let request = vec![b'x'; 4 * 1024 * 1024];
    assert_eq!(
        run_script("sleep 0.2; echo ok", &request, 10_000),
        Ok("ok".to_string())
    );
}

#[test]
fn a_stderr_flood_does_not_block_the_chooser() {
    assert_eq!(
        run_script(
            "head -c 3000000 /dev/zero | tr '\\0' e >&2; echo ok",
            b"",
            10_000
        ),
        Ok("ok".to_string())
    );
}

#[test]
fn a_newer_request_cancels_the_run() {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let canceller = thread::spawn(move || {
        thread::sleep(Duration::from_millis(150));
        flag.store(true, Ordering::Release);
    });
    let start = Instant::now();
    let result = run(sh("sleep 30"), Vec::new(), &limits(20_000), &cancel);
    canceller.join().unwrap();
    assert_eq!(result, Err(RunError::Cancelled));
    assert!(start.elapsed() < Duration::from_secs(5));
}
