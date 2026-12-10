use super::*;

#[test]
fn only_a_bounded_number_of_screenshots_run_at_once() {
    let running = Arc::new(AtomicUsize::new(0));
    let first = Slot::take(&running).unwrap();
    let second = Slot::take(&running).unwrap();
    assert!(Slot::take(&running).is_none());
    assert_eq!(running.load(Ordering::Acquire), MAX_SCREENSHOTS);
    drop(first);
    assert!(Slot::take(&running).is_some());
    drop(second);
}

#[test]
fn only_host_apps_and_apps_the_frontend_checked_may_capture() {
    // Host application: no app id, nothing to ask.
    assert!(may_capture("", false));
    assert!(may_capture("", true));
    // Sandboxed: only after the frontend's own permission check.
    assert!(may_capture("org.example.Shots", true));
    assert!(!may_capture("org.example.Shots", false));
}
