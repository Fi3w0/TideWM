//! The outcome of the last config reload, for scripts and agents: a failed
//! reload keeps the previous config and shows the on-screen panel, and this
//! records the same failure for `tidectl reload`, `diagnostics` and the
//! `config-reloaded` event until a later reload succeeds.

use serde_json::{json, Value};

use super::Tide;

/// A config file that failed to load, as the loader reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConfigError {
    /// The loader's whole message, for example
    /// `in file /x/config.wave at line 3: expected a value`.
    full: String,
    /// The part after the location, or the whole message when the loader
    /// gave none.
    message: String,
    file: Option<String>,
    line: Option<u32>,
}

impl ConfigError {
    /// Splits `in file <path> at line <n>: <message>`; any other shape
    /// (a Lua error, an unreadable file) keeps the text as the message.
    pub(crate) fn parse(raw: &str) -> Self {
        let located = raw.strip_prefix("in file ").and_then(|rest| {
            let (file, rest) = rest.split_once(" at line ")?;
            let (line, message) = rest.split_once(": ")?;
            Some((file, line.parse::<u32>().ok()?, message))
        });
        match located {
            Some((file, line, message)) => Self {
                full: raw.to_string(),
                message: message.to_string(),
                file: Some(file.to_string()),
                line: Some(line),
            },
            None => Self {
                full: raw.to_string(),
                message: raw.to_string(),
                file: None,
                line: None,
            },
        }
    }

    /// The failure the startup load reported, if any.
    pub(crate) fn startup(error: &Option<String>) -> Option<Self> {
        error.as_deref().map(Self::parse)
    }

    pub(crate) fn to_json(&self) -> Value {
        json!({ "message": self.message, "file": self.file, "line": self.line })
    }
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.full)
    }
}

impl Tide {
    /// `null` while the active config loaded cleanly, else the last failed
    /// reload's `{message, file, line}`.
    pub(crate) fn config_error_json(&self) -> Value {
        self.config_error
            .as_ref()
            .map_or(Value::Null, ConfigError::to_json)
    }

    /// The `config-reloaded` event payload.
    pub(crate) fn config_reloaded_json(&self) -> Value {
        json!({ "ok": self.config_error.is_none(), "error": self.config_error_json() })
    }

    /// Reloads for callers that only want the side effects.
    pub fn reload_config(&mut self) {
        let _ = self.try_reload_config();
    }

    /// Switches the running session to the config file at `path` and reloads
    /// it (`load-config-file`). A file that does not exist, or that fails to
    /// load, leaves the current configuration and path in place and returns
    /// why; the usual error overlay shows it too. Session-only: nothing is
    /// written, and a restart goes back to the normal path.
    pub(crate) fn load_config_file(&mut self, path: &str) -> Result<(), String> {
        let Some(target) = crate::config::session_config_path(path) else {
            tracing::warn!(path, "load-config-file: no such file");
            return Err(format!("load-config-file: no such file: {path}"));
        };
        let previous = crate::config::set_config_path_override(target.clone());
        let outcome = self.try_reload_config();
        if !self
            .config
            .source_paths
            .iter()
            .any(|loaded| loaded == &target)
        {
            // The new file did not load, so the old configuration is still
            // live: keep watching and reloading that one.
            crate::config::replace_config_path_override(previous);
            tracing::warn!(path = %target.display(), "load-config-file: keeping the previous config");
        } else {
            tracing::info!(path = %target.display(), "Loaded config file for this session");
        }
        outcome.map_err(|err| err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::ConfigError;

    #[test]
    fn splits_the_loader_location_from_the_message() {
        let error = ConfigError::parse(
            "in file /home/a b/config.wave at line 518: a nested block needs a `;`",
        );
        assert_eq!(
            error.to_json(),
            serde_json::json!({
                "message": "a nested block needs a `;`",
                "file": "/home/a b/config.wave",
                "line": 518,
            })
        );
        assert!(error.to_string().starts_with("in file /home/a b/"));
    }

    #[test]
    fn other_shapes_keep_the_whole_text() {
        for raw in [
            "runtime error: boom",
            "in file /x at line nope: bad",
            "in file /x at line 3",
        ] {
            let error = ConfigError::parse(raw);
            assert_eq!(
                error.to_json(),
                serde_json::json!({ "message": raw, "file": null, "line": null })
            );
        }
    }
}
