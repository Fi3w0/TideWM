use super::registry::{Binding, Claims, Registry};
use super::*;
use crate::config::Mods;
use smithay::input::keyboard::Keysym;

const OWNER: &str = ":1.7";

fn logo() -> Mods {
    Mods {
        logo: true,
        ..Mods::default()
    }
}

fn request(id: &str, trigger: Option<&str>) -> ShortcutRequest {
    ShortcutRequest {
        id: id.to_string(),
        description: format!("{id} description"),
        preferred_trigger: trigger.map(str::to_string),
    }
}

fn target(text: &str) -> ShortcutTarget {
    ShortcutTarget::parse(text).unwrap()
}

fn session(registry: &mut Registry, handle: &str, app: &str) {
    registry.create(handle, OWNER, app).unwrap();
}

fn bind(registry: &mut Registry, handle: &str, requests: Vec<ShortcutRequest>, claims: &Claims) {
    registry.bind(handle, OWNER, requests, claims).unwrap();
}

fn binding(registry: &Registry, handle: &str, id: &str) -> Binding {
    registry
        .sessions
        .iter()
        .find(|s| s.handle == handle)
        .and_then(|s| s.shortcuts.iter().find(|sc| sc.request.id == id))
        .map(|sc| sc.binding.clone())
        .unwrap()
}

#[test]
fn trigger_parses_spec_and_wave_spellings() {
    let spec = Trigger::parse("LOGO+SHIFT+F9").unwrap();
    assert_eq!(spec.keysym, Keysym::F9);
    assert!(spec.mods.logo && spec.mods.shift && !spec.mods.ctrl && !spec.mods.alt);
    assert_eq!(Trigger::parse("Super+Shift+f9").unwrap(), spec);
    let letter = Trigger::parse("CTRL+ALT+a").unwrap();
    assert_eq!(letter.keysym, Keysym::a);
    assert_eq!(Trigger::parse("ctrl+alt+A").unwrap(), letter);
    assert_eq!(
        Trigger::parse(" Mod4 + Return ").unwrap().keysym,
        Keysym::Return
    );
}

#[test]
fn trigger_display_parses_back() {
    for text in ["LOGO+SHIFT+F9", "CTRL+ALT+a", "XF86AudioMute", "ALT+space"] {
        let trigger = Trigger::parse(text).unwrap();
        assert_eq!(Trigger::parse(&trigger.to_string()).unwrap(), trigger);
    }
    assert_eq!(
        Trigger::parse("CTRL+ALT+a").unwrap().to_string(),
        "Ctrl+Alt+A"
    );
    assert_eq!(
        Trigger::parse("LOGO+SHIFT+F9").unwrap().to_string(),
        "Super+Shift+F9"
    );
}

#[test]
fn trigger_rejects_malformed_input() {
    use super::trigger::TriggerError;
    assert_eq!(Trigger::parse(""), Err(TriggerError::Empty));
    assert_eq!(Trigger::parse("CTRL+"), Err(TriggerError::NotOneKey));
    assert_eq!(Trigger::parse("CTRL"), Err(TriggerError::NotOneKey));
    assert_eq!(Trigger::parse("a+b"), Err(TriggerError::NotOneKey));
    assert_eq!(Trigger::parse("a+CTRL"), Err(TriggerError::NotOneKey));
    assert!(matches!(
        Trigger::parse("NUM+a"),
        Err(TriggerError::LockModifier(_))
    ));
    assert!(matches!(
        Trigger::parse("CTRL+NoSuchKey"),
        Err(TriggerError::UnknownKey(_))
    ));
    assert_eq!(
        Trigger::parse("CTRL+Shift_L"),
        Err(TriggerError::ModifierKey)
    );
    let long = format!("CTRL+{}", "a".repeat(MAX_TRIGGER_BYTES));
    assert_eq!(Trigger::parse(&long), Err(TriggerError::TooLong));
}

#[test]
fn only_non_typing_keys_auto_bind_without_ctrl_alt_or_logo() {
    for safe in [
        "F9",
        "SHIFT+F13",
        "XF86AudioMicMute",
        "Pause",
        "CTRL+a",
        "LOGO+space",
    ] {
        assert!(Trigger::parse(safe).unwrap().safe_to_auto_bind(), "{safe}");
    }
    for unsafe_trigger in ["a", "SHIFT+a", "space", "Return", "grave"] {
        assert!(
            !Trigger::parse(unsafe_trigger).unwrap().safe_to_auto_bind(),
            "{unsafe_trigger}"
        );
    }
}

#[test]
fn target_splits_at_the_first_colon() {
    let parsed = target("com.example.Voice:ptt:hold");
    assert_eq!(parsed.app_id, "com.example.Voice");
    assert_eq!(parsed.shortcut_id, "ptt:hold");
    assert_eq!(target(":ptt").app_id, "");
    assert!(ShortcutTarget::parse("no-colon").is_none());
    assert!(ShortcutTarget::parse("app:").is_none());
    assert!(ShortcutTarget::parse("app:bad\nid").is_none());
    assert!(matches!(
        crate::config::parse_action("global-shortcut:com.example.Voice:ptt"),
        Some(crate::config::Action::GlobalShortcut(t)) if t == target("com.example.Voice:ptt")
    ));
    assert!(matches!(
        crate::config::parse_action("global-shortcut com.example.Voice:ptt"),
        Some(crate::config::Action::GlobalShortcut(_))
    ));
    assert!(crate::config::parse_action("global-shortcut:nothing").is_none());
}

#[test]
fn preferred_trigger_binds_when_free() {
    let mut registry = Registry::default();
    session(&mut registry, "/s/1", "com.example.Voice");
    bind(
        &mut registry,
        "/s/1",
        vec![request("ptt", Some("LOGO+F9")), request("none", None)],
        &Claims::default(),
    );
    assert!(matches!(
        binding(&registry, "/s/1", "ptt"),
        Binding::Preferred(_)
    ));
    assert!(matches!(
        binding(&registry, "/s/1", "none"),
        Binding::Unbound(_)
    ));
    let reports = registry.list("/s/1", OWNER).unwrap();
    assert_eq!(reports[0].trigger_description, "Super+F9");
    assert_eq!(reports[1].trigger_description, "");
    let hit = registry.matching(logo(), Keysym::F9, None).unwrap();
    assert_eq!(hit.shortcut_id, "ptt");
    assert_eq!(hit.session, "/s/1");
    assert!(registry
        .matching(Mods::default(), Keysym::F9, None)
        .is_none());
}

#[test]
fn preferred_trigger_never_takes_a_wave_bind_or_another_session() {
    let wave = Trigger::parse("LOGO+Return").unwrap();
    let claims = Claims {
        taken: vec![(wave, "Wave bind SUPER+Return".into())],
        overrides: Vec::new(),
    };
    let mut registry = Registry::default();
    session(&mut registry, "/s/1", "one");
    session(&mut registry, "/s/2", "two");
    bind(
        &mut registry,
        "/s/1",
        vec![
            request("a", Some("LOGO+Return")),
            request("b", Some("LOGO+F9")),
        ],
        &claims,
    );
    bind(
        &mut registry,
        "/s/2",
        vec![request("c", Some("LOGO+F9"))],
        &claims,
    );
    assert!(
        matches!(binding(&registry, "/s/1", "a"), Binding::Unbound(reason) if reason.contains("Wave bind"))
    );
    assert!(matches!(
        binding(&registry, "/s/1", "b"),
        Binding::Preferred(_)
    ));
    assert!(
        matches!(binding(&registry, "/s/2", "c"), Binding::Unbound(reason) if reason.contains("one:b"))
    );
}

#[test]
fn a_held_trigger_survives_a_rebind_elsewhere_and_frees_on_close() {
    let claims = Claims::default();
    let mut registry = Registry::default();
    session(&mut registry, "/s/1", "one");
    session(&mut registry, "/s/2", "two");
    bind(
        &mut registry,
        "/s/2",
        vec![request("x", Some("LOGO+F9"))],
        &claims,
    );
    // The older session asks for the same chord later: the holder keeps it.
    let (_, changed) = registry
        .bind("/s/1", OWNER, vec![request("y", Some("LOGO+F9"))], &claims)
        .unwrap();
    assert!(changed.is_empty());
    assert!(matches!(
        binding(&registry, "/s/2", "x"),
        Binding::Preferred(_)
    ));
    assert!(matches!(
        binding(&registry, "/s/1", "y"),
        Binding::Unbound(_)
    ));
    // The holder leaves; the waiting shortcut gets the chord and is reported.
    registry.close("/s/2", OWNER).unwrap();
    assert_eq!(registry.resolve(&claims), vec![0]);
    assert!(matches!(
        binding(&registry, "/s/1", "y"),
        Binding::Preferred(_)
    ));
}

#[test]
fn wave_override_replaces_the_preferred_trigger() {
    let mut registry = Registry::default();
    session(&mut registry, "/s/1", "com.example.Voice");
    let claims = Claims {
        taken: vec![(
            Trigger::parse("LOGO+m").unwrap(),
            "Wave bind SUPER+M".into(),
        )],
        overrides: vec![(target("com.example.Voice:ptt"), "SUPER+M".into())],
    };
    bind(
        &mut registry,
        "/s/1",
        vec![request("ptt", Some("LOGO+F9"))],
        &claims,
    );
    assert_eq!(
        binding(&registry, "/s/1", "ptt"),
        Binding::Wave("SUPER+M".into())
    );
    assert_eq!(
        registry.list("/s/1", OWNER).unwrap()[0].trigger_description,
        "SUPER+M"
    );
    // The app's own trigger stays unclaimed while Wave overrides it.
    assert!(registry.matching(logo(), Keysym::F9, None).is_none());
    // Dropping the override on reload falls back to the preferred trigger.
    assert_eq!(registry.resolve(&Claims::default()), vec![0]);
    assert!(matches!(
        binding(&registry, "/s/1", "ptt"),
        Binding::Preferred(_)
    ));
    let hits = registry.activations_for(&target("com.example.Voice:ptt"));
    assert_eq!(hits.len(), 1);
    assert!(registry
        .activations_for(&target("com.example.Voice:other"))
        .is_empty());
}

#[test]
fn session_limits_hold() {
    let mut registry = Registry::default();
    for n in 0..MAX_SESSIONS_PER_APP {
        session(&mut registry, &format!("/a/{n}"), "same.app");
    }
    assert!(registry.create("/a/extra", OWNER, "same.app").is_err());
    assert!(
        registry.create("/a/0", OWNER, "other.app").is_err(),
        "duplicate handle"
    );
    for n in MAX_SESSIONS_PER_APP..MAX_SESSIONS {
        session(&mut registry, &format!("/b/{n}"), &format!("app{n}"));
    }
    assert!(registry.create("/c/0", OWNER, "fresh.app").is_err());
}

#[test]
fn only_the_owner_may_use_a_session() {
    let mut registry = Registry::default();
    session(&mut registry, "/s/1", "app");
    assert!(registry
        .bind("/s/1", ":1.99", Vec::new(), &Claims::default())
        .is_err());
    assert!(registry.list("/s/1", ":1.99").is_err());
    assert!(registry.close("/s/1", ":1.99").is_none());
    assert!(registry.list("/s/unknown", OWNER).is_err());
}

#[test]
fn bind_requests_are_validated_and_capped() {
    let too_many: Vec<String> = (0..=MAX_SHORTCUTS_PER_SESSION)
        .map(|n| n.to_string())
        .collect();
    let raw: Vec<RawShortcut<'_>> = too_many
        .iter()
        .map(|id| RawShortcut {
            id,
            description: None,
            preferred_trigger: None,
        })
        .collect();
    assert!(shortcut_requests(&raw).is_err());

    let long_id = "x".repeat(MAX_SHORTCUT_ID_BYTES + 1);
    let long_description = "d".repeat(MAX_DESCRIPTION_BYTES + 1);
    let long_trigger = "t".repeat(MAX_TRIGGER_BYTES + 1);
    let raw = [
        RawShortcut {
            id: "",
            description: None,
            preferred_trigger: None,
        },
        RawShortcut {
            id: &long_id,
            description: None,
            preferred_trigger: None,
        },
        RawShortcut {
            id: "a",
            description: Some(&long_description),
            preferred_trigger: None,
        },
        RawShortcut {
            id: "b",
            description: None,
            preferred_trigger: Some(&long_trigger),
        },
        RawShortcut {
            id: "ok",
            description: Some("line\nbreak"),
            preferred_trigger: Some(" "),
        },
        RawShortcut {
            id: "ok",
            description: Some("duplicate"),
            preferred_trigger: None,
        },
    ];
    let requests = shortcut_requests(&raw).unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].id, "ok");
    assert_eq!(requests[0].description, "line break");
    assert_eq!(requests[0].preferred_trigger, None);
    assert!(!valid_app_id(&"a".repeat(MAX_APP_ID_BYTES + 1)));
    assert!(valid_app_id(""));
    assert!(!valid_session_handle(""));
}

fn shortcuts_with_session() -> GlobalShortcuts {
    let mut shortcuts = GlobalShortcuts::default();
    shortcuts.registry.create("/s/1", OWNER, "app").unwrap();
    shortcuts
        .registry
        .bind(
            "/s/1",
            OWNER,
            vec![request("ptt", Some("LOGO+F9"))],
            &Claims::default(),
        )
        .unwrap();
    shortcuts
}

#[test]
fn press_and_release_signal_once_each() {
    let mut shortcuts = shortcuts_with_session();
    let hit = shortcuts
        .registry
        .matching(logo(), Keysym::F9, None)
        .unwrap();
    shortcuts.press(75, vec![hit.clone()], 10);
    shortcuts.press(75, vec![hit.clone()], 12);
    assert!(!shortcuts.release(76, 11), "another key is not ours");
    assert!(shortcuts.release(75, 20));
    assert!(
        !shortcuts.release(75, 21),
        "a release is only consumed once"
    );
    assert_eq!(
        shortcuts.sent,
        vec![
            PortalSignal::Activated(hit.clone(), 10),
            PortalSignal::Deactivated(hit, 20),
        ]
    );
}

#[test]
fn closing_a_session_mid_press_still_swallows_the_release() {
    let mut shortcuts = shortcuts_with_session();
    let hit = shortcuts
        .registry
        .matching(logo(), Keysym::F9, None)
        .unwrap();
    shortcuts.press(75, vec![hit], 10);
    let config = crate::config::Config::test_default();
    shortcuts.handle_request(
        PortalRequest::Close {
            session: "/s/1".into(),
            owner: OWNER.into(),
        },
        &config,
    );
    assert!(shortcuts.registry.sessions.is_empty());
    shortcuts.sent.clear();
    assert!(shortcuts.release(75, 20));
    assert!(shortcuts.sent.is_empty());
}

#[test]
fn owner_disconnect_drops_its_sessions_and_releases_stuck_keys() {
    let mut shortcuts = shortcuts_with_session();
    shortcuts.registry.create("/s/2", ":1.8", "other").unwrap();
    let hit = shortcuts
        .registry
        .matching(logo(), Keysym::F9, None)
        .unwrap();
    shortcuts.press(75, vec![hit.clone()], 10);
    shortcuts.release_all(30);
    assert_eq!(
        shortcuts.sent.last(),
        Some(&PortalSignal::Deactivated(hit, 30))
    );
    let config = crate::config::Config::test_default();
    shortcuts.handle_request(
        PortalRequest::OwnerGone {
            owner: OWNER.into(),
        },
        &config,
    );
    assert_eq!(shortcuts.registry.sessions.len(), 1);
    assert_eq!(shortcuts.registry.sessions[0].owner, ":1.8");
}

#[test]
fn tap_fires_every_session_holding_the_shortcut() {
    let mut shortcuts = shortcuts_with_session();
    shortcuts.registry.create("/s/2", OWNER, "app").unwrap();
    shortcuts
        .registry
        .bind(
            "/s/2",
            OWNER,
            vec![request("ptt", None)],
            &Claims::default(),
        )
        .unwrap();
    assert_eq!(shortcuts.tap(&target("app:ptt"), 5), 2);
    assert_eq!(shortcuts.sent.len(), 4);
    assert_eq!(shortcuts.tap(&target("app:missing"), 5), 0);
}

#[test]
fn wave_binds_and_reserved_chords_are_claimed() {
    let mut config = crate::config::Config::test_default();
    config.keybinds = vec![
        crate::config::Config::test_keybind("SUPER+F9", "close-window"),
        crate::config::Config::test_keybind("SUPER+M", "global-shortcut:app:ptt"),
    ];
    let claims = tide::claims_from_config(&config);
    let f9 = Trigger::parse("LOGO+F9").unwrap();
    assert!(claims.taken.iter().any(|(t, _)| *t == f9));
    assert!(claims
        .taken
        .iter()
        .any(|(t, _)| *t == Trigger::parse("CTRL+ALT+F3").unwrap()));
    assert!(claims
        .taken
        .iter()
        .any(|(t, _)| *t == Trigger::parse("CTRL+ALT+Escape").unwrap()));
    assert_eq!(
        claims.overrides,
        vec![(target("app:ptt"), "SUPER+M".to_string())]
    );
}
