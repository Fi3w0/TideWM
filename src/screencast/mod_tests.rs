use super::*;

#[test]
fn capture_protection_uses_weak_liveness_not_frame_ownership() {
    let (sender, _) = channel::channel();
    let registry = Arc::new(ipc::ScreencastRegistry::new(sender.clone()));
    let state = ScreencastState {
        sender,
        active_targets: Default::default(),
        outputs: Default::default(),
        windows: Default::default(),
        registry,
        chooser: Default::default(),
    };
    let target = FrameTarget::new(CursorMode::Hidden);
    state.observe_target(&target);
    state.observe_target(&target);
    assert!(state.has_live_targets());
    assert_eq!(state.active_targets.borrow().len(), 1);
    target.close();
    assert!(!state.has_live_targets());
    let target = FrameTarget::new(CursorMode::Hidden);
    state.observe_target(&target);
    drop(target);
    assert!(!state.has_live_targets());
}

#[test]
fn failed_frame_clears_stale_pixels_and_close_is_terminal() {
    let target = FrameTarget::new(CursorMode::Hidden);
    target.complete(Some(Arc::new(ScreencastFrame {
        pixels: vec![1, 2, 3, 4],
        width: 1,
        height: 1,
        stride: 4,
    })));
    assert!(target.frame.lock().unwrap().is_some());

    target.complete(None);
    assert!(target.frame.lock().unwrap().is_none());

    target.close();
    assert!(target.is_closed());
    assert!(target.frame.lock().unwrap().is_none());
}

#[test]
fn skipped_frame_keeps_last_picture_and_allows_a_new_request() {
    let (sender, channel) = channel::channel();
    let target = FrameTarget::new(CursorMode::Hidden);
    target.complete(Some(Arc::new(ScreencastFrame {
        pixels: vec![9, 9, 9, 9],
        width: 1,
        height: 1,
        stride: 4,
    })));
    let source = ScreencastSource::Output("HDMI-A-2".into());

    target.request(&sender, &source);
    target.skip();
    assert!(!target.is_closed());
    assert_eq!(
        target.frame.lock().unwrap().as_ref().unwrap().pixels,
        [9, 9, 9, 9]
    );

    // A skipped request does not block the next one.
    target.request(&sender, &source);
    drop(sender);
    let requests = std::iter::from_fn(|| channel.recv().ok())
        .filter(|event| matches!(event, ScreencastEvent::FrameRequested { .. }))
        .count();
    assert_eq!(requests, 2);
}
