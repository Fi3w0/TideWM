use super::*;

fn session_entry() -> Arc<SessionEntry> {
    Arc::new(SessionEntry {
        owner: OwnedUniqueName::try_from(":1.42").unwrap(),
        registered: AtomicBool::new(true),
        cursor_mode: Mutex::new(Some(CursorMode::Hidden)),
        sources: Mutex::new(Some(SourceRequest {
            types: SOURCE_TYPE_MONITOR,
            multiple: false,
        })),
        restore: Mutex::new(restore::SessionRestore::default()),
        stream: Mutex::new(PortalStreamState::Idle),
    })
}

#[test]
fn start_reservation_is_exclusive_and_rolls_back() {
    let entry = session_entry();
    let first = StartReservation::begin(entry.clone()).expect("first start reserves");
    assert!(StartReservation::begin(entry.clone()).is_none());

    drop(first);
    assert!(StartReservation::begin(entry).is_some());
}

#[test]
fn close_prevents_late_or_new_start() {
    let entry = session_entry();
    let in_flight = StartReservation::begin(entry.clone()).expect("start reserves");
    entry.close();
    drop(in_flight);

    assert!(StartReservation::begin(entry).is_none());
}

#[test]
fn duplicate_path_reservation_does_not_replace_original() {
    let path = OwnedObjectPath::try_from("/org/freedesktop/portal/session/test").unwrap();
    let original = session_entry();
    let duplicate = session_entry();
    let mut sessions = SessionMap::new();
    assert!(reserve_session(
        &mut sessions,
        path.clone(),
        original.clone()
    ));
    let accepted = reserve_session(&mut sessions, path.clone(), duplicate.clone());

    assert!(!accepted);
    assert!(!remove_session_if_same(&mut sessions, &path, &duplicate));
    assert!(Arc::ptr_eq(sessions.get(&path).unwrap(), &original));
}

#[test]
fn portal_interfaces_introspect_as_well_formed_xml() {
    use crate::tide_core::dbus_introspection_test::assert_introspection_well_formed;

    let (sender, _source) = smithay::reexports::calloop::channel::channel();
    let registry = Arc::new(crate::screencast::ipc::ScreencastRegistry::new(
        sender.clone(),
    ));
    let (portal, sessions) = Portal::new(
        Arc::new(Mutex::new(Vec::new())),
        sender,
        Arc::new(AtomicU64::new(1)),
        registry,
    );
    assert_introspection_well_formed(&portal);
    assert_introspection_well_formed(&SessionObject {
        path: OwnedObjectPath::try_from("/org/freedesktop/portal/session/test").unwrap(),
        sessions,
        entry: session_entry(),
    });
}

#[test]
fn portal_advertises_interface_version_six() {
    let (sender, _source) = smithay::reexports::calloop::channel::channel();
    let registry = Arc::new(crate::screencast::ipc::ScreencastRegistry::new(
        sender.clone(),
    ));
    let (portal, _sessions) = Portal::new(
        Arc::new(Mutex::new(Vec::new())),
        sender,
        Arc::new(AtomicU64::new(1)),
        registry,
    );
    assert_eq!(portal.version(), 6);
}
