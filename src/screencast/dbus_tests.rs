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
