//! `screencast { }`: how the portal backend asks the user for a source.
use super::{
    values::{parse_duration_ms, set_bool},
    warnings,
};
use crate::waves::Entry;

/// Shortest and longest chooser time limit. Under a second a person cannot
/// answer; over ten minutes a stuck program holds the portal request open.
const MIN_TIMEOUT_MS: u32 = 1_000;
const MAX_TIMEOUT_MS: u32 = 600_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreencastConfig {
    /// External program that picks the source, empty for the built-in
    /// picker. Split like `spawn` (quotes, no shell); write `sh -c '...'`
    /// for a pipeline. See `screencast::chooser` for the protocol.
    pub chooser_cmd: String,
    /// Longest the chooser may take before it is killed and the built-in
    /// picker takes over.
    pub chooser_timeout_ms: u32,
    /// Honour and return portal restore tokens (`persist_mode` /
    /// `restore_data`). Off disables skipping the picker and returning tokens.
    pub restore: bool,
    /// Initial state of the "remember" choice for pickers and choosers.
    pub remember_default: bool,
}

impl Default for ScreencastConfig {
    fn default() -> Self {
        Self {
            chooser_cmd: String::new(),
            chooser_timeout_ms: 120_000,
            restore: true,
            remember_default: true,
        }
    }
}

pub(super) fn apply_screencast_block(config: &mut ScreencastConfig, body: &[Entry]) {
    for (entry, _source) in warnings::located(body) {
        let Entry::Assign(key, value) = entry else {
            warnings::unexpected_entry(entry, "screencast", &[]);
            continue;
        };
        warnings::match_names!(key.as_str(), "key", "screencast", {
            "chooser_cmd" => config.chooser_cmd = value.trim().to_string(),
            "chooser_timeout" => match parse_duration_ms(value) {
                Some(ms) => {
                    config.chooser_timeout_ms = ms.clamp(MIN_TIMEOUT_MS, MAX_TIMEOUT_MS);
                    if ms != config.chooser_timeout_ms {
                        tracing::warn!(
                            "screencast chooser_timeout = {value} clamped to {}ms (1s minimum, 10m maximum)",
                            config.chooser_timeout_ms
                        );
                    }
                }
                None => tracing::warn!(
                    "Invalid screencast chooser_timeout = {value}; keeping previous value"
                ),
            },
            "restore" => set_bool(&mut config.restore, key, value),
            "remember_default" => set_bool(&mut config.remember_default, key, value),
        });
    }
}

#[cfg(test)]
#[path = "screencast_tests.rs"]
mod tests;
