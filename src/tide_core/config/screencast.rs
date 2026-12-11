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

/// Accepted `max_fps` range. Real displays refresh between a few hertz and a
/// few hundred; 1000 leaves room without letting a typo ask for millions.
const MIN_MAX_FPS: u32 = 1;
const MAX_MAX_FPS: u32 = 1_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreencastConfig {
    /// External program that picks the source, empty for the built-in
    /// picker. Split like `spawn` (quotes, no shell); write `sh -c '...'`
    /// for a pipeline. See `screencast::chooser` for the protocol.
    pub chooser_cmd: String,
    /// Deliver chooser requests to shells over IPC (`screencast-choose`
    /// event, `screencast-answer` action) instead of spawning
    /// `chooser_cmd`. Wins over `chooser_cmd` when both are set.
    pub chooser_ipc: bool,
    /// The chooser can answer with a region of a monitor. Offers `region`
    /// selections, and asks the chooser even when one monitor is the only
    /// source. Off keeps answering a lone monitor without a prompt.
    pub chooser_regions: bool,
    /// Longest the chooser may take before it is killed (or its IPC request
    /// expires) and the built-in picker takes over.
    pub chooser_timeout_ms: u32,
    /// Honour and return portal restore tokens (`persist_mode` /
    /// `restore_data`). Off disables skipping the picker and returning tokens.
    pub restore: bool,
    /// Initial state of the "remember" choice for pickers and choosers.
    pub remember_default: bool,
    /// Highest frame rate a cast offers and sends. `None` follows the refresh
    /// rate of the output being shown.
    pub max_fps: Option<u32>,
    /// Offer DMA-BUF buffers to screencast consumers. Off makes every new
    /// stream offer shared memory (MemFd) only.
    pub dmabuf: bool,
}

impl Default for ScreencastConfig {
    fn default() -> Self {
        Self {
            chooser_cmd: String::new(),
            chooser_ipc: false,
            chooser_regions: false,
            chooser_timeout_ms: 120_000,
            restore: true,
            remember_default: true,
            max_fps: None,
            dmabuf: true,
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
            "chooser_ipc" => set_bool(&mut config.chooser_ipc, key, value),
            "chooser_regions" => set_bool(&mut config.chooser_regions, key, value),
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
            "dmabuf" => set_bool(&mut config.dmabuf, key, value),
            "max_fps" => match value.trim().parse::<u32>() {
                Ok(fps) if (MIN_MAX_FPS..=MAX_MAX_FPS).contains(&fps) => config.max_fps = Some(fps),
                _ => tracing::warn!(
                    "Invalid screencast max_fps = {value}; expected {MIN_MAX_FPS} to {MAX_MAX_FPS}, keeping previous value"
                ),
            },
        });
    }
}

#[cfg(test)]
#[path = "screencast_tests.rs"]
mod tests;
