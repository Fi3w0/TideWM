//! Which `scope = output` shader post-processes which output, and the
//! session toggle behind `toggle-output-shader`.
//!
//! This is the decision only. The backends own the offscreen pass that draws
//! the effect, so with every effect off nothing here costs a frame.

use std::collections::HashMap;

use smithay::output::Output;

use super::Tide;
use crate::config::ShaderDefinition;

/// Session state of the output effects: `toggle-output-shader` overrides of
/// each definition's configured `enabled`. Never written to the config.
#[derive(Default)]
pub(crate) struct OutputShaders {
    overrides: HashMap<String, bool>,
}

impl OutputShaders {
    fn is_on(&self, name: &str, configured: bool) -> bool {
        self.overrides.get(name).copied().unwrap_or(configured)
    }
}

impl Tide {
    /// The output-scope definition `output` draws this frame, if any.
    pub(crate) fn output_shader_for(&self, output: &Output) -> Option<&str> {
        if !self.config.shaders_enabled {
            return None;
        }
        self.config.pick_output_shader(
            &self.output_shaders.overrides,
            |selector| self.output_matches_selector(output, selector),
            |name, definition| {
                self.render
                    .gpu
                    .custom_shader_programs
                    .can_draw(name, &definition.stages)
            },
        )
    }

    /// Whether `output`'s effect changes with the clock alone, so the output
    /// needs a new frame every refresh. A static effect redraws only with its
    /// content.
    pub(crate) fn output_shader_animated(&self, output: &Output) -> bool {
        self.output_shader_for(output)
            .and_then(|name| self.config.shader_definitions.get(name))
            .is_some_and(ShaderDefinition::reads_clock)
    }

    /// `(output, effect, animated)` for every output an effect draws on.
    pub(crate) fn output_shader_rows(&self) -> Vec<(String, String, bool)> {
        self.space
            .outputs()
            .filter_map(|output| {
                let name = self.output_shader_for(output)?;
                let animated = self.output_shader_animated(output);
                Some((output.name(), name.to_string(), animated))
            })
            .collect()
    }

    /// Why `toggle-output-shader` would do nothing, for callers that can
    /// answer with an error (IPC); keybinds log the same text.
    pub(crate) fn output_shader_action_error(&self, name: Option<&str>) -> Option<String> {
        if !self.config.shaders_enabled {
            return Some("custom shaders are off: set shaders { enabled = true }".to_string());
        }
        let is_output = |definition: &ShaderDefinition| definition.scope.is_output();
        match name {
            Some(name) => match self.config.shader_definitions.get(name) {
                None => Some(format!("unknown shader: {name}")),
                Some(definition) if !is_output(definition) => {
                    Some(format!("shader {name} is not scope = output"))
                }
                Some(_) => None,
            },
            None => (!self.config.shader_definitions.values().any(is_output))
                .then(|| "no shader sets scope = output".to_string()),
        }
    }

    /// `toggle-output-shader[:<name>]`. A name flips that definition. With
    /// no name every effect goes off while any is showing, and every
    /// definition goes on otherwise.
    pub(crate) fn toggle_output_shader(&mut self, name: Option<&str>) {
        if let Some(reason) = self.output_shader_action_error(name) {
            tracing::warn!(reason, "toggle-output-shader ignored");
            return;
        }
        let output_scoped =
            |(_, definition): &(&String, &ShaderDefinition)| definition.scope.is_output();
        let all: Vec<(String, bool)> = self
            .config
            .shader_definitions
            .iter()
            .filter(output_scoped)
            .filter_map(|(name, definition)| {
                Some((name.clone(), definition.scope.output_settings()?.enabled))
            })
            .collect();
        // Overrides of definitions a reload removed would revive if the name
        // came back, so each toggle drops them.
        self.output_shaders
            .overrides
            .retain(|name, _| all.iter().any(|(known, _)| known == name));
        match name {
            Some(name) => {
                let configured = all.iter().any(|(known, enabled)| known == name && *enabled);
                let now_on = self.output_shaders.is_on(name, configured);
                self.output_shaders
                    .overrides
                    .insert(name.to_string(), !now_on);
            }
            None => {
                let showing = self
                    .space
                    .outputs()
                    .any(|output| self.output_shader_for(output).is_some());
                for (name, _) in all {
                    self.output_shaders.overrides.insert(name, !showing);
                }
            }
        }
        self.request_redraw();
    }
}
