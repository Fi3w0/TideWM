use super::*;

fn frame() -> Arc<ScreencastFrame> {
    Arc::new(ScreencastFrame {
        pixels: vec![0; 4],
        width: 1,
        height: 1,
        stride: 4,
    })
}

#[test]
fn a_frame_requested_before_a_retarget_is_dropped_on_completion() {
    let target = FrameTarget::new(CursorMode::Hidden);
    target.pending.store(true, Ordering::Release);
    let old_request = target.for_request();

    target.switch_source();
    old_request.complete(Some(frame()));
    assert!(
        target.frame.lock().unwrap().is_none(),
        "the old source's frame is not shown"
    );
    assert!(
        !target.pending.load(Ordering::Acquire),
        "the stream may ask the new source for a frame"
    );

    let new_request = target.for_request();
    new_request.complete(Some(frame()));
    assert!(target.frame.lock().unwrap().is_some());
}

#[test]
fn switching_the_source_clears_the_held_frame() {
    let target = FrameTarget::new(CursorMode::Hidden);
    target.complete(Some(frame()));
    assert!(target.frame.lock().unwrap().is_some());
    target.switch_source();
    assert!(target.frame.lock().unwrap().is_none());
}

#[test]
fn a_gone_old_source_cannot_close_the_stream_after_a_retarget() {
    let target = FrameTarget::new(CursorMode::Hidden);
    let old_request = target.for_request();
    target.switch_source();
    // The window the request named was destroyed; the stream now captures
    // something else.
    old_request.close();
    assert!(!target.is_closed());
    // A request for the current source still ends the stream.
    target.for_request().close();
    assert!(target.is_closed());
}

#[test]
fn the_stream_own_handle_is_never_stale() {
    let target = FrameTarget::new(CursorMode::Hidden);
    target.switch_source();
    target.switch_source();
    target.complete(Some(frame()));
    assert!(target.frame.lock().unwrap().is_some());
}

#[test]
fn retarget_requests_reach_the_worker_through_the_handle() {
    let target = FrameTarget::new(CursorMode::Hidden);
    let worker = target.clone();
    let current = ScreencastSource::Window(1);
    target.post_retarget(Retarget {
        source: ScreencastSource::Output("A".into()),
        width: 1920,
        height: 1080,
    });
    assert!(matches!(
        worker.take_change(&current, true),
        Some(Change::Retarget(Retarget { width: 1920, .. }))
    ));
    assert!(worker.take_change(&current, true).is_none());
}

#[test]
fn a_completion_racing_a_switch_cannot_store_the_old_frame() {
    let target = FrameTarget::new(CursorMode::Hidden);
    target.pending.store(true, Ordering::Release);
    let old_request = target.for_request();

    // The switch holds the frame lock while it bumps the generation. A
    // completion that arrives meanwhile waits for the lock and must then
    // see the new generation instead of storing its frame.
    let held = target.frame.lock().unwrap();
    let worker = std::thread::spawn(move || old_request.complete(Some(frame())));
    std::thread::sleep(std::time::Duration::from_millis(100));
    target.generation.fetch_add(1, Ordering::AcqRel);
    drop(held);
    worker.join().unwrap();

    assert!(target.frame.lock().unwrap().is_none());
    assert!(!target.pending.load(Ordering::Acquire));
}
