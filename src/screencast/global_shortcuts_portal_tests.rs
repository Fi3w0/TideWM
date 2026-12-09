use super::*;
use crate::screencast::global_shortcuts_session::ShortcutSession;
use zbus::names::OwnedUniqueName;
use zbus::object_server::Interface;

fn portal() -> ShortcutsPortal {
    let (sender, _source) = smithay::reexports::calloop::channel::channel();
    ShortcutsPortal::new(sender).0
}

fn introspect<T: Interface>(interface: &T) -> String {
    let mut xml = String::new();
    interface.introspect_to_writer(&mut xml, 0);
    xml
}

#[test]
fn interfaces_introspect_as_well_formed_xml() {
    use crate::tide_core::dbus_introspection_test::assert_introspection_well_formed;

    let (sender, _source) = smithay::reexports::calloop::channel::channel();
    let (portal, sessions) = ShortcutsPortal::new(sender.clone());
    assert_introspection_well_formed(&portal);
    assert_introspection_well_formed(&ShortcutSession {
        path: OwnedObjectPath::try_from("/org/freedesktop/portal/desktop/session/1_1/t").unwrap(),
        owner: OwnedUniqueName::try_from(":1.1").unwrap(),
        compositor: sender,
        sessions,
    });
}

#[test]
fn interface_matches_the_backend_xml() {
    let xml = introspect(&portal());
    for expected in [
        r#"<interface name="org.freedesktop.impl.portal.GlobalShortcuts">"#,
        r#"<method name="CreateSession">"#,
        r#"<method name="BindShortcuts">"#,
        r#"<arg name="shortcuts" type="a(sa{sv})" direction="in"/>"#,
        r#"<method name="ListShortcuts">"#,
        r#"<signal name="Activated">"#,
        r#"<arg name="timestamp" type="t"/>"#,
        r#"<signal name="Deactivated">"#,
        r#"<signal name="ShortcutsChanged">"#,
        r#"<property name="version" type="u" access="read"/>"#,
    ] {
        assert!(xml.contains(expected), "missing {expected} in:\n{xml}");
    }
}

#[test]
fn shortcut_results_carry_description_and_trigger() {
    let (code, results) = shortcut_results(vec![ShortcutReport {
        id: "ptt".into(),
        description: "Push to talk".into(),
        trigger_description: "Super+F9".into(),
    }]);
    assert_eq!(code, RESPONSE_SUCCESS);
    let list: Vec<(String, HashMap<String, OwnedValue>)> = results["shortcuts"]
        .try_clone()
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(list[0].0, "ptt");
    assert_eq!(str_option(&list[0].1, "description"), Some("Push to talk"));
    assert_eq!(
        str_option(&list[0].1, "trigger_description"),
        Some("Super+F9")
    );
}

#[test]
fn string_options_ignore_other_types() {
    let mut options = HashMap::new();
    options.insert("description".to_string(), owned_str("Mute".into()));
    options.insert("preferred_trigger".to_string(), OwnedValue::from(7u32));
    assert_eq!(str_option(&options, "description"), Some("Mute"));
    assert_eq!(str_option(&options, "preferred_trigger"), None);
    assert_eq!(str_option(&options, "missing"), None);
}
