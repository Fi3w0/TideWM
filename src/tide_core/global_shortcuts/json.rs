//! The `global-shortcuts` IPC listing.

use serde_json::{json, Value};

use super::registry::{Binding, Registry};

/// Sessions in creation order, each shortcut with its trigger, where the
/// trigger came from, and why a shortcut has none.
pub(crate) fn sessions_json(registry: &Registry) -> Value {
    Value::Array(
        registry
            .sessions
            .iter()
            .map(|session| {
                let shortcuts: Vec<Value> = session
                    .shortcuts
                    .iter()
                    .map(|shortcut| {
                        let (trigger, source, reason) = match &shortcut.binding {
                            Binding::Preferred(trigger) => {
                                (Some(trigger.to_string()), Some("preferred"), None)
                            }
                            Binding::Wave(combo) => (Some(combo.clone()), Some("wave"), None),
                            Binding::Unbound(reason) => (None, None, Some(reason.clone())),
                        };
                        json!({
                            "id": shortcut.request.id,
                            "description": shortcut.request.description,
                            "preferred_trigger": shortcut.request.preferred_trigger,
                            "trigger": trigger,
                            "source": source,
                            "unbound_reason": reason,
                        })
                    })
                    .collect();
                json!({
                    "session": session.handle,
                    "app_id": session.app_id,
                    "shortcuts": shortcuts,
                })
            })
            .collect(),
    )
}
