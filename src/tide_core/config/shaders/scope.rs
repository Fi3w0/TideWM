//! Where a custom shader draws: over one window's backdrop (`window`) or
//! over a whole output's composited frame (`output`).

use super::super::{Config, ShaderDefinition};
use std::collections::HashMap;

/// Byte cap on an `output` matcher, the same size every output selector gets.
pub(crate) const MAX_OUTPUT_MATCHER_BYTES: usize = 256;

/// The `scope` of a `shader "<name>" { }` definition.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ShaderScope {
    /// Selected per window or layer with `rule { shader }`.
    #[default]
    Window,
    /// Post-processes a whole output's frame; see [`OutputShaderScope`].
    Output(OutputShaderScope),
}

/// The settings only an output-scope definition has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputShaderScope {
    /// Connector name or `make model serial` description, the same
    /// selectors an `output "<name>" { }` block takes. `None` matches every
    /// output.
    pub output: Option<String>,
    /// Whether the effect is on at startup (`enabled`, default `true`).
    /// `toggle-output-shader` flips it for the session.
    pub enabled: bool,
}

impl Default for OutputShaderScope {
    fn default() -> Self {
        Self {
            output: None,
            enabled: true,
        }
    }
}

impl ShaderScope {
    pub fn is_output(&self) -> bool {
        matches!(self, Self::Output(_))
    }

    /// The output-scope settings, `None` for a window effect.
    pub fn output_settings(&self) -> Option<&OutputShaderScope> {
        match self {
            Self::Output(settings) => Some(settings),
            Self::Window => None,
        }
    }
}

/// An `output` matcher the way a config value spells it: non-empty after
/// trimming, bounded, free of control characters.
pub(crate) fn valid_output_matcher(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()
        && value.len() <= MAX_OUTPUT_MATCHER_BYTES
        && !value.chars().any(char::is_control))
    .then(|| value.to_string())
}

/// Whether the user part of a wrapped fragment source reads `u_time` or
/// `u_delta`, which makes its output change without any new content. Only
/// the host header declares these in the part before the user's file, so the
/// search starts at the user's `#line 1 1` marker and stops at the host
/// epilogue; comments are already stripped there.
pub(crate) fn source_reads_clock(wrapped: &str) -> bool {
    let Some(start) = wrapped.find("#line 1 1\n") else {
        return false;
    };
    let user = &wrapped[start..];
    let user = user.split("#line 1 2\n").next().unwrap_or(user);
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    ["u_time", "u_delta"].iter().any(|name| {
        user.match_indices(name).any(|(at, _)| {
            let before = user[..at].chars().next_back();
            let after = user[at + name.len()..].chars().next();
            !before.is_some_and(is_ident) && !after.is_some_and(is_ident)
        })
    })
}

impl Config {
    /// The output-scope definition an output draws, among those that are on
    /// (`overrides` from `toggle-output-shader` over each `enabled`), match
    /// this output and can draw: the one with an `output` matcher before one
    /// without, then the first by name. One effect per output keeps the cost
    /// at one extra full-screen pass; combine effects with
    /// `source = "shader:<name>"` instead. `None` while `shaders { enabled }`
    /// is off.
    pub(crate) fn pick_output_shader(
        &self,
        overrides: &HashMap<String, bool>,
        matches: impl Fn(&str) -> bool,
        drawable: impl Fn(&str, &ShaderDefinition) -> bool,
    ) -> Option<&str> {
        if !self.shaders_enabled {
            return None;
        }
        self.shader_definitions
            .iter()
            .filter_map(|(name, definition)| {
                let scope = definition.scope.output_settings()?;
                let on = overrides.get(name).copied().unwrap_or(scope.enabled);
                let selected = scope.output.as_deref().is_none_or(&matches);
                (on && selected && drawable(name, definition))
                    .then_some((scope.output.is_none(), name.as_str()))
            })
            .min()
            .map(|(_, name)| name)
    }
}
