use super::*;

#[test]
fn connection_limit_warning_logs_once_per_interval_with_a_count() {
    let start = Instant::now();
    let mut warning = DroppedClientWarning::default();
    assert_eq!(warning.note(start), Some(1), "the first drop warns at once");
    for _ in 0..238 {
        assert_eq!(warning.note(start + Duration::from_secs(1)), None);
    }
    assert_eq!(
        warning.note(start + DroppedClientWarning::INTERVAL),
        Some(239),
        "the next warning reports every client dropped since the last"
    );
    assert_eq!(warning.note(start + DroppedClientWarning::INTERVAL), None);
}

#[test]
fn depth_updates_are_atomic_and_validate_types_ranges_and_path_expansion() {
    let original = config::DepthConfig::default();
    let update: DepthUpdate = serde_json::from_value(json!({
        "enabled": true, "image": "art with spaces.gif",
        "fit": "contain", "look": "last-frame", "wake": "hover",
        "color": "102030", "after_ms": 100,
        // Old tier fields are accepted and ignored.
        "show_title": false, "tier_interval_ms": 200, "max_tier": 3
    }))
    .unwrap();
    let next = update
        .apply(&original, std::path::Path::new("/tmp/config"))
        .unwrap();
    assert!(next.enabled);
    assert_eq!(next.sink_after_ms, 100);
    assert_eq!(next.look, Some(config::DepthLook::LastFrame));
    assert_eq!(next.wake, config::DepthWake::Hover);
    assert_eq!(next.color, Some([16.0 / 255.0, 32.0 / 255.0, 48.0 / 255.0]));
    assert_eq!(
        next.background,
        Some(PathBuf::from("/tmp/config/art with spaces.gif"))
    );
    assert_eq!(next.background_fit, config::DepthBackgroundFit::Contain);
    assert!(!original.enabled);
    for value in [
        json!({"enabled":true,"color":"not a color"}),
        json!({"sink_after_ms":86400001}),
    ] {
        let update: DepthUpdate = serde_json::from_value(value).unwrap();
        assert!(update
            .apply(&original, std::path::Path::new("/tmp"))
            .is_err());
        assert!(!original.enabled);
    }
    for bad in [
        json!({"request":"set-depth","background_fit":"stretch"}),
        json!({"request":"set-depth","look":"blur"}),
        json!({"request":"set-depth","wake":"never"}),
    ] {
        assert!(serde_json::from_value::<Request>(bad).is_err());
    }
    let clear: DepthUpdate = serde_json::from_value(json!({"background":"none"})).unwrap();
    assert!(clear
        .apply(&next, std::path::Path::new("/tmp"))
        .unwrap()
        .background
        .is_none());
}

use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

/// Marker type satisfying both `ClientData` (for the throwaway test
/// client) and `Dispatch<WlSurface, ()>` (for resource creation) --
/// `request` is never called since these tests never dispatch a real
/// client's bytes.
struct DummyDispatch;

impl smithay::reexports::wayland_server::backend::ClientData for DummyDispatch {}

impl smithay::reexports::wayland_server::Dispatch<WlSurface, ()> for DummyDispatch {
    fn request(
        _state: &mut Self,
        _client: &smithay::reexports::wayland_server::Client,
        _resource: &WlSurface,
        _request: <WlSurface as smithay::reexports::wayland_server::Resource>::Request,
        _data: &(),
        _dhandle: &smithay::reexports::wayland_server::DisplayHandle,
        _data_init: &mut smithay::reexports::wayland_server::DataInit<'_, Self>,
    ) {
        unreachable!("test surfaces never receive real protocol requests")
    }
}

/// Surface stand-in for tests that don't touch Tide. `kind`/
/// `event_name`/`event_matches` only read the variant discriminant, not
/// the surface's content, but wayland-server has no "unbound" resource
/// constructor -- a `WlSurface` is only ever produced by creating a real
/// (if never-dispatched) protocol object on an in-process client. The
/// backing `Display` is leaked so the returned resource stays valid for
/// the life of the test process; nothing ever reads or writes its
/// socket half.
fn dummy_surface() -> WlSurface {
    use smithay::reexports::wayland_server::Display;

    let display: &'static mut Display<DummyDispatch> = Box::leak(Box::new(Display::new().unwrap()));
    let mut handle = display.handle();
    let (stream, _peer) = UnixStream::pair().unwrap();
    let client = handle
        .insert_client(stream, std::sync::Arc::new(DummyDispatch))
        .unwrap();
    client
        .create_resource::<WlSurface, (), DummyDispatch>(&handle, 1, ())
        .unwrap()
}

#[test]
fn version_request_parses_and_reports_the_ipc_revision() {
    match serde_json::from_str(r#"{"request":"version"}"#).unwrap() {
        Request::Version => {}
        other => panic!("expected Version, got {other:?}"),
    }
    let version = version_json();
    assert_eq!(version["ipc_version"], 1);
    assert_eq!(version["version"], env!("CARGO_PKG_VERSION"));
    assert!(version["dirty"].is_boolean());
    assert!(version["commit"].is_string() || version["commit"].is_null());
}

#[test]
fn cursor_position_request_parses() {
    match serde_json::from_str(r#"{"request":"cursor-position"}"#).unwrap() {
        Request::CursorPosition => {}
        other => panic!("expected CursorPosition, got {other:?}"),
    }
}

#[test]
fn binds_request_parses() {
    match serde_json::from_str(r#"{"request":"binds"}"#).unwrap() {
        Request::Binds => {}
        other => panic!("expected Binds, got {other:?}"),
    }
}

#[test]
fn binds_lists_top_level_and_mode_binds_sorted() {
    let mut config = config::Config::test_default();
    config.keybinds.clear();
    config.modes.clear();
    config
        .keybinds
        .push(config::Config::test_keybind("Super+Z", "close-window"));
    config
        .keybinds
        .push(config::Config::test_keybind("Super+A", "toggle-floating"));
    config.modes.insert(
        "nav".into(),
        vec![config::Config::test_keybind("Escape", "exit-mode")],
    );
    let binds = binds_json(&config);
    let binds = binds.as_array().unwrap();
    assert_eq!(binds.len(), 3);
    assert_eq!(binds[0]["mode"], serde_json::Value::Null);
    assert_eq!(binds[0]["combo"], "Super+A");
    assert_eq!(binds[0]["action"], "toggle-floating");
    assert_eq!(binds[0]["hold"], false);
    assert_eq!(binds[0]["hold_ms"], serde_json::Value::Null);
    assert_eq!(binds[1]["mode"], serde_json::Value::Null);
    assert_eq!(binds[1]["combo"], "Super+Z");
    assert_eq!(binds[1]["action"], "close-window");
    assert_eq!(binds[1]["hold"], false);
    assert_eq!(binds[1]["hold_ms"], serde_json::Value::Null);
    assert_eq!(binds[2]["mode"], "nav");
    assert_eq!(binds[2]["combo"], "Escape");
    assert_eq!(binds[2]["action"], "exit-mode");
    assert_eq!(binds[2]["hold"], false);
    assert_eq!(binds[2]["hold_ms"], serde_json::Value::Null);
}

#[test]
fn binds_report_flags_for_keys_and_the_wheel() {
    let mut config = config::Config::test_default();
    config.keybinds.clear();
    config.modes.clear();
    config.keybinds.push(config::Config::test_keybind(
        "XF86AudioMute:locked:cooldown=250",
        "spawn:true",
    ));
    config.keybinds.push(config::Config::test_keybind(
        "Alt_L:release",
        "close-window",
    ));
    config.keybinds.push(config::Config::test_keybind(
        "Super+H:repeat",
        "close-window",
    ));
    config
        .keybinds
        .push(config::Config::test_keybind("Alt_L", "close-window"));
    config.wheel_binds.push(config::Config::test_wheel_bind(
        "Super+WheelLeft:cooldown=100",
        "workspace-up",
    ));
    let binds = binds_json(&config);
    let binds = binds.as_array().unwrap();
    assert_eq!(binds.len(), 5);
    // A press bind sorts before the release bind on the same combo.
    assert_eq!(binds[0]["combo"], "Alt_L");
    assert_eq!(binds[0]["release"], false);
    assert_eq!(binds[1]["combo"], "Alt_L");
    assert_eq!(binds[1]["release"], true);
    assert_eq!(binds[2]["combo"], "Super+H");
    assert_eq!(binds[2]["repeat"], true);
    assert_eq!(binds[2]["locked"], false);
    assert_eq!(binds[2]["cooldown_ms"], serde_json::Value::Null);
    assert_eq!(binds[3]["combo"], "XF86AudioMute");
    assert_eq!(binds[3]["locked"], true);
    assert_eq!(binds[3]["cooldown_ms"], 250);
    assert_eq!(binds[4]["combo"], "Super+WheelLeft");
    assert_eq!(binds[4]["trigger"], "wheel");
    assert_eq!(binds[4]["wheel"], "left");
    assert_eq!(binds[4]["cooldown_ms"], 100);
}

#[test]
fn binds_reports_hold_and_effective_hold_ms() {
    let mut config = config::Config::test_default();
    config.keybinds.clear();
    config.modes.clear();
    config.input.hold_delay = 550;
    config
        .keybinds
        .push(config::Config::test_keybind("Super+Q:hold", "quit"));
    config
        .keybinds
        .push(config::Config::test_keybind("Super+Q", "close-window"));
    config.modes.insert(
        "nav".into(),
        vec![config::Config::test_keybind("Q:hold=800", "exit-mode")],
    );

    let binds = binds_json(&config);
    let binds = binds.as_array().unwrap();
    assert_eq!(binds.len(), 3);

    // Tap sorts before hold on the same combo.
    assert_eq!(binds[0]["mode"], serde_json::Value::Null);
    assert_eq!(binds[0]["combo"], "Super+Q");
    assert_eq!(binds[0]["action"], "close-window");
    assert_eq!(binds[0]["hold"], false);
    assert_eq!(binds[0]["hold_ms"], serde_json::Value::Null);

    assert_eq!(binds[1]["mode"], serde_json::Value::Null);
    assert_eq!(binds[1]["combo"], "Super+Q");
    assert_eq!(binds[1]["action"], "quit");
    assert_eq!(binds[1]["hold"], true);
    assert_eq!(binds[1]["hold_ms"], 550);

    assert_eq!(binds[2]["mode"], "nav");
    assert_eq!(binds[2]["combo"], "Q");
    assert_eq!(binds[2]["action"], "exit-mode");
    assert_eq!(binds[2]["hold"], true);
    assert_eq!(binds[2]["hold_ms"], 800);
}

#[test]
fn binds_lists_pointer_binds_after_keybinds_with_button_and_trigger() {
    let mut config = config::Config::test_default();
    config.keybinds.clear();
    config.modes.clear();
    config
        .keybinds
        .push(config::Config::test_keybind("Super+Q", "close-window"));
    config.pointer_binds = vec![
        config::Config::test_pointer_bind("Super+BTN_MIDDLE:drag", "begin-move"),
        config::Config::test_pointer_bind("Super+BTN_MIDDLE", "toggle-floating"),
    ];

    let binds = binds_json(&config);
    let binds = binds.as_array().unwrap();
    assert_eq!(binds.len(), 3);
    assert_eq!(binds[0]["combo"], "Super+Q");
    assert!(binds[0].get("trigger").is_none());
    assert_eq!(binds[1]["combo"], "Super+BTN_MIDDLE");
    assert_eq!(binds[1]["button"], "BTN_MIDDLE");
    assert_eq!(binds[1]["trigger"], "drag");
    assert_eq!(binds[1]["action"], "begin-move");
    assert_eq!(binds[1]["hold"], false);
    assert_eq!(binds[1]["hold_ms"], serde_json::Value::Null);
    assert_eq!(binds[2]["trigger"], "click");
    assert_eq!(binds[2]["action"], "toggle-floating");
}

#[test]
fn content_type_names_are_lowercase() {
    use smithay::reexports::wayland_protocols::wp::content_type::v1::server::wp_content_type_v1::Type;
    assert_eq!(content_type_name(Type::None), "none");
    assert_eq!(content_type_name(Type::Photo), "photo");
    assert_eq!(content_type_name(Type::Video), "video");
    assert_eq!(content_type_name(Type::Game), "game");
}

#[test]
fn event_kind_deserializes_from_kebab_case() {
    // Matches the rename_all on the enum and the wire format documented
    // in the module docs. A typo here would silently parse-fail and the
    // subscriber would get "all events" instead of the filtered set.
    let parsed: EventKind = serde_json::from_str("\"window\"").unwrap();
    assert_eq!(parsed, EventKind::Window);
    assert_eq!(
        serde_json::from_str::<EventKind>("\"workspace\"").unwrap(),
        EventKind::Workspace
    );
    assert_eq!(
        serde_json::from_str::<EventKind>("\"focus\"").unwrap(),
        EventKind::Focus
    );
    assert_eq!(
        serde_json::from_str::<EventKind>("\"urgent\"").unwrap(),
        EventKind::Urgent
    );
    assert_eq!(
        serde_json::from_str::<EventKind>("\"depth\"").unwrap(),
        EventKind::Depth
    );
    assert_eq!(
        serde_json::from_str::<EventKind>("\"config\"").unwrap(),
        EventKind::Config
    );
    assert_eq!(
        serde_json::from_str::<EventKind>("\"bell\"").unwrap(),
        EventKind::Bell
    );
    assert_eq!(
        serde_json::from_str::<EventKind>("\"screencast\"").unwrap(),
        EventKind::Screencast
    );
}

#[test]
fn event_kind_all_lists_every_channel_once() {
    assert_eq!(EventKind::ALL.len(), 18);
    assert!(EventKind::ALL.contains(&EventKind::RegionPick));
    assert!(EventKind::ALL.contains(&EventKind::ScreencastChoose));
    assert!(EventKind::ALL.contains(&EventKind::Bell));
    // A duplicate or missing entry would make the subscribe ack lie
    // about the channel set.
    let names: HashSet<_> = EventKind::ALL.iter().map(|kind| kind.wire_name()).collect();
    assert_eq!(names.len(), EventKind::ALL.len());
}

/// The channel names `tidectl subscribe` accepts before it connects live in
/// `tidectl_completions::EVENTS`. That file is a binary-only module, so read
/// its source here: a channel added to `EventKind` without the tidectl list
/// (as `region-pick` once was) fails this test.
#[test]
fn tidectl_event_channels_match_event_kind() {
    let source = include_str!("../bin/tidectl_completions/mod.rs");
    let list = source
        .split("pub const EVENTS: &[&str] = &[")
        .nth(1)
        .and_then(|rest| rest.split("];").next())
        .expect("EVENTS list in tidectl_completions");
    let mut tidectl: Vec<&str> = list
        .split('"')
        .enumerate()
        .filter_map(|(i, part)| (i % 2 == 1).then_some(part))
        .collect();
    let mut compositor: Vec<&str> = EventKind::ALL.iter().map(|kind| kind.wire_name()).collect();
    tidectl.sort_unstable();
    compositor.sort_unstable();
    assert_eq!(tidectl, compositor);
}

#[test]
fn system_bell_is_its_own_channel() {
    let event = IpcEvent::SystemBell { surface: None };
    assert!(event_matches(&HashSet::from([EventKind::Bell]), &event));
    assert!(!event_matches(&HashSet::from([EventKind::Window]), &event));
}

#[test]
fn screencast_events_use_their_own_channel_and_names() {
    let started = IpcEvent::ScreencastStarted {
        data: json!({"id": 1}),
    };
    let stopped = IpcEvent::ScreencastStopped {
        data: json!({"id": 1}),
    };
    assert_eq!(started.kind(), EventKind::Screencast);
    assert_eq!(started.event_name(), "screencast-started");
    assert_eq!(stopped.kind(), EventKind::Screencast);
    assert_eq!(stopped.event_name(), "screencast-stopped");
    let only = HashSet::from([EventKind::Screencast]);
    assert!(event_matches(&only, &started));
    assert!(event_matches(&only, &stopped));
    assert!(!event_matches(
        &HashSet::from([EventKind::Window]),
        &started
    ));
}

#[cfg(not(feature = "screencast"))]
#[test]
fn screencast_ipc_reports_not_built_without_feature() {
    use crate::handlers::pointer_fixture::{run_isolated, Fixture};
    const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\n\
animations {\n enabled = false\n}\n";
    if run_isolated(
        "TIDEWM_SCREENCAST_DISABLED_CHILD",
        concat!(
            module_path!(),
            "::screencast_ipc_reports_not_built_without_feature"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let list = test_response(&mut fixture.state, r#"{"request":"screencasts"}"#);
    assert_eq!(list["ok"], false, "{list}");
    assert_eq!(list["error"], "screencast support not built");

    let stop = test_response(
        &mut fixture.state,
        r#"{"request":"action","action":"screencast-stop:1"}"#,
    );
    assert_eq!(stop["ok"], false, "{stop}");
    assert_eq!(stop["error"], "screencast support not built");

    let forget = test_response(
        &mut fixture.state,
        r#"{"request":"action","action":"screencast-forget"}"#,
    );
    assert_eq!(forget["ok"], false, "{forget}");
    assert_eq!(forget["error"], "screencast support not built");
}

#[test]
fn unknown_event_kind_is_rejected_not_silently_defaulted() {
    // A typo in a subscribe filter must fail loudly (the deserializer
    // returns Err), not fall back to a default variant -- otherwise a
    // widget subscribing to "windows" (plural) would silently get
    // nothing it asked for.
    assert!(serde_json::from_str::<EventKind>("\"windows\"").is_err());
    assert!(serde_json::from_str::<EventKind>("\"WINDOW\"").is_err());
    assert!(serde_json::from_str::<EventKind>("\"scratchpad\"").is_err());
}

#[test]
fn window_rules_request_parses_a_window_id() {
    match serde_json::from_str(r#"{"request":"window-rules","window_id":7}"#).unwrap() {
        Request::WindowRules { window_id: 7 } => {}
        other => panic!("expected WindowRules, got {other:?}"),
    }
    assert!(serde_json::from_str::<Request>(r#"{"request":"window-rules"}"#).is_err());
}

#[test]
fn subscribe_with_no_events_field_means_all() {
    // The wire format documented in the module docs: omitting `events`
    // is the same as listing all six channels.
    let parsed: Request = serde_json::from_str(r#"{"request":"subscribe"}"#).unwrap();
    match parsed {
        Request::Subscribe { events: None } => {}
        other => panic!("expected Subscribe with no events, got {other:?}"),
    }
}

#[test]
fn pick_color_parses_with_an_optional_timeout_and_rejects_bad_ones() {
    match serde_json::from_str(r#"{"request":"pick-color"}"#).unwrap() {
        Request::PickColor { timeout_ms: None } => {}
        other => panic!("expected PickColor, got {other:?}"),
    }
    match serde_json::from_str(r#"{"request":"pick-color","timeout_ms":5000}"#).unwrap() {
        Request::PickColor {
            timeout_ms: Some(5000),
        } => {}
        other => panic!("expected PickColor with a timeout, got {other:?}"),
    }
    // Out-of-range numbers are clamped to 1..=120 s by `begin_pick`;
    // anything that is not an unsigned integer never parses.
    for bad in [
        r#"{"request":"pick-color","timeout_ms":-1}"#,
        r#"{"request":"pick-color","timeout_ms":"5"}"#,
        r#"{"request":"pick-color","timeout_ms":1e99}"#,
    ] {
        assert!(serde_json::from_str::<Request>(bad).is_err(), "{bad}");
    }
}

#[test]
fn pick_region_parses_like_the_other_picks() {
    match serde_json::from_str(r#"{"request":"pick-region","timeout_ms":5000}"#).unwrap() {
        Request::PickRegion {
            timeout_ms: Some(5000),
        } => {}
        other => panic!("expected PickRegion with a timeout, got {other:?}"),
    }
    assert!(
        serde_json::from_str::<Request>(r#"{"request":"pick-region","timeout_ms":-1}"#).is_err()
    );
}

#[test]
fn subscribe_with_explicit_filter_round_trips() {
    let parsed: Request =
        serde_json::from_str(r#"{"request":"subscribe","events":["workspace","focus"]}"#).unwrap();
    match parsed {
        Request::Subscribe { events: Some(list) } => {
            assert_eq!(list, vec![EventKind::Workspace, EventKind::Focus]);
        }
        other => panic!("expected Subscribe with events, got {other:?}"),
    }
}

#[test]
fn event_name_and_kind_are_consistent_per_variant() {
    let surface = dummy_surface();
    // Every variant's `kind()` must match its top-level channel, and
    // every `event_name()` must be the documented wire string -- a
    // widget routing on these strings would silently miss events
    // otherwise.
    let cases: Vec<(IpcEvent, EventKind, &'static str)> = vec![
        (
            IpcEvent::WindowOpened {
                surface: surface.clone(),
            },
            EventKind::Window,
            "window-opened",
        ),
        (
            IpcEvent::WindowClosed {
                window_id: None,
                app_id: None,
                title: None,
            },
            EventKind::Window,
            "window-closed",
        ),
        (
            IpcEvent::WindowChanged {
                surface: surface.clone(),
            },
            EventKind::Window,
            "window-changed",
        ),
        (
            IpcEvent::WorkspaceChanged {
                output: "eDP-1".into(),
                from: 1,
                to: 2,
            },
            EventKind::Workspace,
            "workspace-changed",
        ),
        (
            IpcEvent::FocusChanged {
                surface: Some(surface.clone()),
            },
            EventKind::Focus,
            "focus-changed",
        ),
        (
            IpcEvent::UrgentChanged {
                surface: surface.clone(),
                urgent: true,
            },
            EventKind::Urgent,
            "urgent-changed",
        ),
        (
            IpcEvent::DepthChanged {
                surface: surface.clone(),
                tier: 1,
            },
            EventKind::Depth,
            "depth-changed",
        ),
        (
            IpcEvent::SystemBell { surface: None },
            EventKind::Bell,
            "system-bell",
        ),
        (
            IpcEvent::ConfigReloaded,
            EventKind::Config,
            "config-reloaded",
        ),
        (
            IpcEvent::LayoutChanged {
                group: 1,
                names: vec!["English (US)".into(), "Russian".into()],
                codes: vec!["us".into(), "ru".into()],
            },
            EventKind::Layout,
            "layout-changed",
        ),
    ];
    for (event, kind, name) in cases {
        assert_eq!(event.kind(), kind, "mismatch for {name}");
        assert_eq!(event.event_name(), name, "name mismatch");
    }
}

#[test]
fn empty_filter_matches_everything() {
    // The "subscribe to all" semantic: an empty filter set must
    // accept every event variant. A regression here would silently
    // drop events from subscribers that sent `{}` or omitted `events`.
    let filter = HashSet::new();
    assert!(event_matches(
        &filter,
        &IpcEvent::WorkspaceChanged {
            output: "x".into(),
            from: 0,
            to: 1,
        }
    ));
    assert!(event_matches(&filter, &IpcEvent::ConfigReloaded));
    assert!(event_matches(
        &filter,
        &IpcEvent::FocusChanged { surface: None }
    ));
}

#[test]
fn explicit_filter_passes_only_listed_kinds() {
    let mut filter = HashSet::new();
    filter.insert(EventKind::Workspace);
    filter.insert(EventKind::Focus);

    assert!(event_matches(
        &filter,
        &IpcEvent::WorkspaceChanged {
            output: "x".into(),
            from: 0,
            to: 1,
        }
    ));
    assert!(event_matches(
        &filter,
        &IpcEvent::FocusChanged {
            surface: Some(dummy_surface())
        }
    ));

    // A bar that asked only for workspace/focus must not be pinged on
    // every window-opened or urgent change -- those are different
    // channels, even though they're per-window.
    assert!(!event_matches(
        &filter,
        &IpcEvent::WindowOpened {
            surface: dummy_surface()
        }
    ));
    assert!(!event_matches(
        &filter,
        &IpcEvent::UrgentChanged {
            surface: dummy_surface(),
            urgent: true,
        }
    ));
    assert!(!event_matches(&filter, &IpcEvent::ConfigReloaded));
}

#[test]
fn try_flush_drains_pending_into_the_kernel_buffer() {
    // Two-end Unix stream: we push bytes into the subscriber's
    // `pending`, call `try_flush`, then read them out the peer end.
    // This is the fast-path (peer is reading) that emit_ipc_event
    // exercises inline.
    let (subscriber_end, mut peer_end) = std::os::unix::net::UnixStream::pair().unwrap();
    subscriber_end.set_nonblocking(true).unwrap();
    peer_end.set_nonblocking(true).unwrap();

    let mut sub = IpcSubscriber {
        _connection_lease: ConnectionLease(Arc::new(AtomicUsize::new(1))),
        stream: subscriber_end,
        filter: HashSet::new(),
        pending: VecDeque::from(b"hello\n".to_vec()),
        read_token: None,
    };

    assert!(sub.try_flush());
    assert!(
        sub.pending.is_empty(),
        "fast-path drain should empty pending"
    );

    let mut got = [0u8; 8];
    let n = peer_end.read(&mut got).unwrap();
    assert_eq!(&got[..n], b"hello\n");
}

#[test]
fn try_flush_returns_false_when_peer_has_closed() {
    // Drop the peer before flushing -- a write must fail, and
    // try_flush must report that so emit_ipc_event retires the
    // subscriber instead of accumulating bytes forever.
    let (subscriber_end, peer_end) = std::os::unix::net::UnixStream::pair().unwrap();
    subscriber_end.set_nonblocking(true).unwrap();
    drop(peer_end);

    let mut sub = IpcSubscriber {
        _connection_lease: ConnectionLease(Arc::new(AtomicUsize::new(1))),
        stream: subscriber_end,
        filter: HashSet::new(),
        pending: VecDeque::from(b"never-delivered\n".to_vec()),
        read_token: None,
    };
    // On most kernels the first write to a closed AF_UNIX socketpair
    // end returns EPIPE/ECONNRESET immediately. If a particular kernel
    // ever did accept the write into a buffer before observing the
    // close, try_flush would still report true for that one call and
    // false on the next -- so loop a bounded number of times.
    for _ in 0..16 {
        if !sub.try_flush() {
            return;
        }
        let delivered_clean = sub.pending.is_empty();
        if delivered_clean {
            // Refill so the next try actually writes again.
            sub.pending.extend(b"more\n");
        }
    }
    panic!("try_flush never reported peer-closed after 16 attempts; kernel is buffering forever?");
}

#[test]
fn subscriber_holds_connection_slot_until_drop() {
    let active = Arc::new(AtomicUsize::new(1));
    let (subscriber_end, _peer_end) = UnixStream::pair().unwrap();
    let subscriber = IpcSubscriber {
        _connection_lease: ConnectionLease(active.clone()),
        stream: subscriber_end,
        filter: HashSet::new(),
        pending: VecDeque::new(),
        read_token: None,
    };

    assert_eq!(active.load(Ordering::Acquire), 1);
    drop(subscriber);
    assert_eq!(active.load(Ordering::Acquire), 0);
}

#[test]
fn wire_name_is_lowercase_kebab_for_every_kind() {
    // The ack's `events` array uses wire_name directly -- a stray
    // capital or hyphen here would mismatch the documented wire
    // format silently.
    assert_eq!(EventKind::Window.wire_name(), "window");
    assert_eq!(EventKind::Workspace.wire_name(), "workspace");
    assert_eq!(EventKind::Focus.wire_name(), "focus");
    assert_eq!(EventKind::Urgent.wire_name(), "urgent");
    assert_eq!(EventKind::Depth.wire_name(), "depth");
    assert_eq!(EventKind::Config.wire_name(), "config");
    assert_eq!(EventKind::Device.wire_name(), "device");
    assert_eq!(EventKind::Output.wire_name(), "output");
    assert_eq!(EventKind::Mode.wire_name(), "mode");
    assert_eq!(EventKind::Engine.wire_name(), "engine");
    assert_eq!(EventKind::Scroll.wire_name(), "scroll");
    // Every kind round-trips through the subscribe request's parser.
    for kind in EventKind::ALL {
        let parsed: EventKind = serde_json::from_value(json!(kind.wire_name())).unwrap();
        assert_eq!(parsed, kind);
    }
}

#[test]
fn state_change_events_have_their_own_channels() {
    let events = [
        (
            IpcEvent::OutputChanged {
                output: "DP-1".into(),
                change: "added",
            },
            EventKind::Output,
            "output-changed",
        ),
        (
            IpcEvent::ModeChanged {
                mode: Some("nav".into()),
            },
            EventKind::Mode,
            "mode-changed",
        ),
        (
            IpcEvent::EngineChanged {
                from: "classic",
                to: "scroll",
            },
            EventKind::Engine,
            "engine-changed",
        ),
        (
            IpcEvent::ScrollChanged {
                output: "DP-1".into(),
            },
            EventKind::Scroll,
            "scroll-changed",
        ),
    ];
    for (event, kind, name) in events {
        assert_eq!(event.kind(), kind);
        assert_eq!(event.event_name(), name);
        let only = HashSet::from([kind]);
        assert!(event_matches(&only, &event));
        assert!(!event_matches(&HashSet::from([EventKind::Window]), &event));
    }
}

#[test]
fn chooser_requests_reach_only_explicit_subscribers() {
    let request = IpcEvent::ScreencastChoose {
        data: json!({ "id": 3, "request": {} }),
    };
    let closed = IpcEvent::ScreencastChooseClosed {
        data: json!({ "id": 3, "reason": "timeout" }),
    };
    assert_eq!(request.event_name(), "screencast-choose");
    assert_eq!(closed.event_name(), "screencast-choose-closed");
    for event in [&request, &closed] {
        assert_eq!(event.kind(), EventKind::ScreencastChoose);
        assert!(event_matches(
            &HashSet::from([EventKind::ScreencastChoose]),
            event
        ));
        assert!(!event_matches(
            &HashSet::from([EventKind::Screencast]),
            event
        ));
        // A catch-all listener is not a picker front end.
        assert!(!event_matches(&HashSet::new(), event));
    }
    assert_eq!(EventKind::ScreencastChoose.wire_name(), "screencast-choose");
    // Every other event still reaches a catch-all listener.
    assert!(event_matches(&HashSet::new(), &IpcEvent::ConfigReloaded));
}
