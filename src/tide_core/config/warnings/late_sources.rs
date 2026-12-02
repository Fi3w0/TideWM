use std::collections::HashMap;

use super::{at, Entry, SourcePosition, SourceScope};

/// Some values need the fully merged config before they can be checked.
/// Keep their locations until that second lowering pass.
#[derive(Debug, Default)]
pub(in crate::tide_core::config) struct LateSources {
    settings: HashMap<&'static str, SourcePosition>,
    binds: HashMap<String, SourcePosition>,
    modes: HashMap<String, HashMap<String, SourcePosition>>,
    pub(in crate::tide_core::config) env: HashMap<String, SourcePosition>,
    pub(in crate::tide_core::config) gpu: HashMap<String, SourcePosition>,
    pub(in crate::tide_core::config) switch_events: HashMap<String, SourcePosition>,
    pub(in crate::tide_core::config) workspace_names: Vec<Option<SourcePosition>>,
    pub(in crate::tide_core::config) workspace_gaps: Vec<Option<SourcePosition>>,
}

impl LateSources {
    pub(in crate::tide_core::config) fn from_entries(entries: &[Entry]) -> Self {
        let mut sources = Self::default();
        for entry in entries {
            match entry.kind() {
                Entry::Assign(key, _) => sources.record_setting(key, entry.source()),
                Entry::Bind(combo, _) => remember(&mut sources.binds, combo, entry.source()),
                Entry::Block(keyword, header, body) => match keyword.as_str() {
                    "env" => record_assignments(&mut sources.env, body),
                    "gpu" => record_assignments(&mut sources.gpu, body),
                    "switch_events" => record_assignments(&mut sources.switch_events, body),
                    "mode" => {
                        let mode = sources.modes.entry(header.trim().to_owned()).or_default();
                        for entry in body {
                            if let Entry::Bind(combo, _) = entry.kind() {
                                remember(mode, combo, entry.source());
                            }
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        sources
    }

    fn record_setting(&mut self, key: &str, source: Option<&SourcePosition>) {
        let key = match key {
            "workspace_name" => return self.workspace_names.push(source.cloned()),
            "workspace_gaps" => return self.workspace_gaps.push(source.cloned()),
            "adaptive_sync" | "vrr" | "variable_refresh_rate" => "adaptive_sync",
            "layout" => "layout",
            "master_side" => "master_side",
            "split_bias" => "split_bias",
            "drag_modifier" => "drag_modifier",
            "engine" => "engine",
            _ => return,
        };
        if let Some(source) = source {
            self.settings.insert(key, source.clone());
        } else {
            self.settings.remove(key);
        }
    }

    pub(in crate::tide_core::config) fn setting(&self, key: &str) -> SourceScope {
        at(self.settings.get(key))
    }

    pub(in crate::tide_core::config) fn bind(
        &self,
        mode: Option<&str>,
        combo: &str,
    ) -> Option<&SourcePosition> {
        match mode {
            Some(mode) => self.modes.get(mode)?.get(combo),
            None => self.binds.get(combo),
        }
    }
}

fn record_assignments(map: &mut HashMap<String, SourcePosition>, body: &[Entry]) {
    for entry in body {
        if let Entry::Assign(key, _) = entry.kind() {
            remember(map, key, entry.source());
        }
    }
}

fn remember(map: &mut HashMap<String, SourcePosition>, key: &str, source: Option<&SourcePosition>) {
    if let Some(source) = source {
        map.insert(key.to_owned(), source.clone());
    } else {
        map.remove(key);
    }
}
