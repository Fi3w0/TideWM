use super::*;

#[test]
fn stream_slots_stop_at_the_session_limit() {
    let slots = AtomicUsize::new(0);
    for _ in 0..MAX_STREAMS_PER_SESSION {
        assert!(take_stream_slot(&slots));
    }
    assert!(!take_stream_slot(&slots));
    assert_eq!(slots.load(Ordering::Acquire), MAX_STREAMS_PER_SESSION);
}

#[test]
fn session_registry_enforces_global_and_per_client_limits_and_prunes() {
    let mut registry = SessionRegistry::default();
    let owner = OwnedUniqueName::try_from(":1.10").unwrap();
    for id in 0..MAX_SESSIONS_PER_CLIENT {
        let path = OwnedObjectPath::try_from(format!("/test/{id}")).unwrap();
        assert!(registry.reserve(owner.clone(), path));
    }
    assert!(!registry.reserve(
        owner.clone(),
        OwnedObjectPath::try_from("/test/overflow").unwrap(),
    ));

    let removed = registry.take_owner(&owner);
    assert_eq!(removed.len(), MAX_SESSIONS_PER_CLIENT);
    assert!(registry.reserve(owner, OwnedObjectPath::try_from("/test/reused").unwrap()));

    let mut registry = SessionRegistry::default();
    for id in 0..MAX_SESSIONS {
        let owner = OwnedUniqueName::try_from(format!(":1.{}", id + 20)).unwrap();
        let path = OwnedObjectPath::try_from(format!("/global/{id}")).unwrap();
        assert!(registry.reserve(owner, path));
    }
    assert!(!registry.reserve(
        OwnedUniqueName::try_from(":1.999").unwrap(),
        OwnedObjectPath::try_from("/global/overflow").unwrap(),
    ));
}

#[test]
fn mutter_interfaces_introspect_as_well_formed_xml() {
    use crate::tide_core::dbus_introspection_test::assert_introspection_well_formed;

    let (sender, _source) = smithay::reexports::calloop::channel::channel();
    let ipc_registry = Arc::new(crate::screencast::ipc::ScreencastRegistry::new(
        sender.clone(),
    ));
    let outputs = Arc::new(Mutex::new(Vec::new()));
    let windows = Arc::new(Mutex::new(HashMap::new()));
    let next_id = Arc::new(AtomicU64::new(1));
    let sessions = Arc::new(Mutex::new(SessionRegistry::default()));
    assert_introspection_well_formed(&Mutter {
        outputs: outputs.clone(),
        windows: windows.clone(),
        compositor: sender.clone(),
        next_id: next_id.clone(),
        sessions: sessions.clone(),
        ipc_registry: ipc_registry.clone(),
    });
    assert_introspection_well_formed(&Session {
        outputs,
        windows,
        compositor: sender,
        next_id,
        owner: OwnedUniqueName::try_from(":1.42").unwrap(),
        path: OwnedObjectPath::try_from("/org/gnome/Mutter/ScreenCast/Session/u1").unwrap(),
        registry: sessions,
        ipc_registry,
        client_pid: None,
        client_app: None,
        closed: AtomicBool::new(false),
        starting: AtomicBool::new(false),
        stream_slots: AtomicUsize::new(0),
        streams: Mutex::new(Vec::new()),
    });
    assert_introspection_well_formed(&Stream {
        width: 1,
        height: 1,
        cursor_mode: 0,
    });
}
