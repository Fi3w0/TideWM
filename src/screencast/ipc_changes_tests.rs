use std::sync::Arc;

use smithay::reexports::calloop::channel;

use super::*;
use crate::screencast::{retarget::Change, CursorMode, FrameTarget};

fn info(source: ScreencastSource, width: u32, height: u32) -> ScreencastSessionInfo {
    ScreencastSessionInfo {
        id: 0,
        source,
        window_app_id: Some("old.app".into()),
        client_pid: None,
        client_app: None,
        started_at: 1,
        width,
        height,
        fps: None,
        cursor_mode: CursorMode::Hidden,
        node_id: Some(5),
    }
}

fn request(source: ScreencastSource, width: u32, height: u32) -> Retarget {
    Retarget {
        source,
        width,
        height,
    }
}

fn drain(rx: &channel::Channel<ScreencastEvent>) -> Vec<ScreencastEvent> {
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    events
}

#[test]
fn retarget_updates_the_entry_posts_the_change_and_reports_it() {
    let (tx, rx) = channel::channel();
    let registry = Arc::new(ScreencastRegistry::new(tx));
    let control = FrameTarget::new(CursorMode::Hidden);
    let _registration = registry.register_controlled(
        info(ScreencastSource::Window(4), 800, 600),
        Box::new(|| {}),
        Some(control.clone()),
    );
    drain(&rx);

    registry
        .retarget(
            1,
            request(ScreencastSource::Output("DP-4".into()), 1920, 1080),
        )
        .unwrap();

    let listed = registry.list();
    assert_eq!(listed[0].source, ScreencastSource::Output("DP-4".into()));
    assert_eq!((listed[0].width, listed[0].height), (1920, 1080));
    assert_eq!(listed[0].window_app_id, None);
    assert_eq!(listed[0].node_id, Some(5), "the node does not change");

    let events = drain(&rx);
    assert_eq!(events.len(), 1);
    let ScreencastEvent::SessionChanged { info, previous } = &events[0] else {
        panic!("expected SessionChanged");
    };
    assert_eq!(previous, &ScreencastSource::Window(4));
    assert_eq!(info.source, ScreencastSource::Output("DP-4".into()));

    // The worker, still capturing the window, is told to switch.
    let change = control.take_change(&ScreencastSource::Window(4), false);
    assert_eq!(
        change,
        Some(Change::Retarget(request(
            ScreencastSource::Output("DP-4".into()),
            1920,
            1080
        )))
    );
}

#[test]
fn retarget_refuses_unknown_and_uncontrolled_streams() {
    let (tx, _rx) = channel::channel();
    let registry = Arc::new(ScreencastRegistry::new(tx));
    let target = request(ScreencastSource::Window(1), 10, 10);
    assert_eq!(
        registry.retarget(9, target.clone()).unwrap_err(),
        "unknown screencast id: 9"
    );
    let _registration = registry.register(
        info(ScreencastSource::Output("A".into()), 10, 10),
        Box::new(|| {}),
    );
    assert_eq!(
        registry.retarget(1, target).unwrap_err(),
        "screencast 1 cannot change its target"
    );
}

#[test]
fn window_casts_are_counted_across_start_retarget_and_stop() {
    let (tx, _rx) = channel::channel();
    let registry = Arc::new(ScreencastRegistry::new(tx));
    let control = FrameTarget::new(CursorMode::Hidden);
    assert!(!registry.is_window_cast(4));
    let registration = registry.register_controlled(
        info(ScreencastSource::Window(4), 10, 10),
        Box::new(|| {}),
        Some(control),
    );
    let output = registry.register(
        info(ScreencastSource::Output("A".into()), 10, 10),
        Box::new(|| {}),
    );
    assert!(registry.is_window_cast(4));
    assert!(!registry.is_window_cast(5), "another window is not cast");

    registry
        .retarget(1, request(ScreencastSource::Window(5), 10, 10))
        .unwrap();
    assert!(!registry.is_window_cast(4));
    assert!(registry.is_window_cast(5));

    registry
        .retarget(1, request(ScreencastSource::Output("A".into()), 10, 10))
        .unwrap();
    assert!(
        !registry.is_window_cast(5),
        "an output cast names no window"
    );

    registry
        .retarget(1, request(ScreencastSource::Window(5), 10, 10))
        .unwrap();
    drop(registration);
    assert!(!registry.is_window_cast(5));
    drop(output);
}

#[test]
fn a_stream_resizing_itself_updates_the_entry_and_reports_once() {
    let (tx, rx) = channel::channel();
    let registry = Arc::new(ScreencastRegistry::new(tx));
    let _registration =
        registry.register(info(ScreencastSource::Window(4), 800, 600), Box::new(|| {}));
    drain(&rx);

    registry.resized(1, 900, 600);
    registry.resized(1, 900, 600);
    registry.resized(77, 1, 1);

    assert_eq!(
        (registry.list()[0].width, registry.list()[0].height),
        (900, 600)
    );
    let events = drain(&rx);
    assert_eq!(events.len(), 1, "an unchanged size is not an event");
    assert!(matches!(
        &events[0],
        ScreencastEvent::SessionChanged { info, previous }
            if info.width == 900 && *previous == ScreencastSource::Window(4)
    ));
}
