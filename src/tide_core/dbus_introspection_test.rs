//! Strict XML check for the introspection data zbus generates from an
//! `#[interface]` impl.
//!
//! zbus copies each method's and property's doc comment into the XML as an
//! XML comment, and `--` is not allowed inside one, so a doc comment with
//! a spaced double dash makes the whole object unparseable for strict
//! clients (dbus-python, gdbus). Put such notes in plain `//` comments,
//! which zbus ignores. Every exported interface runs through
//! [`assert_introspection_well_formed`] from its own module's tests.

use quick_xml::events::Event;
use quick_xml::reader::Reader;
use zbus::object_server::Interface;

/// Introspects `interface` without a bus and parses the result strictly:
/// ill-formed comments, mismatched tags and bad tokens all fail.
pub(crate) fn assert_introspection_well_formed<T: Interface>(interface: &T) {
    let name = T::name();
    let mut xml = String::new();
    interface.introspect_to_writer(&mut xml, 0);
    assert!(
        xml.contains("<interface"),
        "{name} wrote no interface element:\n{xml}"
    );

    let mut reader = Reader::from_str(&xml);
    let config = reader.config_mut();
    config.check_comments = true;
    config.check_end_names = true;
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(err) => panic!(
                "{name} introspection XML is not well-formed at byte {}: {err}\n{xml}",
                reader.error_position()
            ),
        }
    }
}
