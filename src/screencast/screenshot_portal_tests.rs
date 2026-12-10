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
