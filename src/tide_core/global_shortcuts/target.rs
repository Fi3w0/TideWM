//! `<app_id>:<shortcut_id>`, the name Wave binds and `tidectl` use for one
//! portal shortcut. App ids are reverse-DNS names and never hold `:`, so the
//! first `:` splits them; the shortcut id keeps any later ones. An app the
//! portal could not identify has an empty app id (`:push-to-talk`).

use std::fmt;

use super::validate::{valid_app_id, valid_shortcut_id};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ShortcutTarget {
    pub(crate) app_id: String,
    pub(crate) shortcut_id: String,
}

impl ShortcutTarget {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (app_id, shortcut_id) = text.trim().split_once(':')?;
        (valid_app_id(app_id) && valid_shortcut_id(shortcut_id)).then(|| Self {
            app_id: app_id.to_string(),
            shortcut_id: shortcut_id.to_string(),
        })
    }

    /// The `global-shortcut:<app_id>:<id>` action, or `global-shortcut
    /// <app_id>:<id>` as `tidectl global-shortcut <app_id>:<id>` sends it.
    pub(crate) fn parse_action(action: &str) -> Option<crate::config::Action> {
        let rest = action
            .strip_prefix("global-shortcut:")
            .or_else(|| action.strip_prefix("global-shortcut "))?;
        Self::parse(rest).map(crate::config::Action::GlobalShortcut)
    }

    pub(crate) fn is(&self, app_id: &str, shortcut_id: &str) -> bool {
        self.app_id == app_id && self.shortcut_id == shortcut_id
    }
}

impl fmt::Display for ShortcutTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.app_id, self.shortcut_id)
    }
}
