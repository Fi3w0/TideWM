mod lowering;
pub(super) use lowering::lower_shader_block;
mod scope;
pub(crate) use scope::{valid_output_matcher, MAX_OUTPUT_MATCHER_BYTES};
pub(crate) use scope::{OutputShaderScope, ShaderScope};
#[cfg(test)]
mod output_scope_tests;

use super::*;

/// A window or workspace rule's `shader` value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShaderAssignment {
    None,
    Named(String),
}

impl ShaderAssignment {
    pub(super) fn parse(value: &str) -> Option<Self> {
        match value.trim().to_lowercase() {
            name if name == "none" => Some(Self::None),
            name if valid_ripple_preset_name(&name) => Some(Self::Named(name)),
            _ => None,
        }
    }

    /// The effect name a window uses: its rule's assignment, else its
    /// workspace's default. `none` at the window level also opts out of the
    /// workspace default.
    pub fn resolve<'a>(rule: Option<&'a Self>, workspace: Option<&'a Self>) -> Option<&'a str> {
        match rule.or(workspace)? {
            Self::Named(name) => Some(name),
            Self::None => None,
        }
    }
}

/// One ordered stage of a custom effect (`shader "name" { stage { } }`).
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderStage {
    /// The `file` value exactly as written.
    pub file: String,
    /// `file` resolved against the main config directory at load time.
    pub path: PathBuf,
    pub params: Arc<[(String, crate::shader_effect::ShaderParam)]>,
    /// Positional input (`tex`). `None` reads the previous stage's output,
    /// or the backdrop for the first stage.
    pub input: Option<crate::shader_effect::StageTexture>,
    /// Name this stage's output can be read back by with `"get:name"`.
    pub save: Option<String>,
    /// Extra `sampler2D` bindings, declared by the host.
    pub textures: Arc<[(String, crate::shader_effect::StageTexture)]>,
    /// Host-wrapped GLSL once `path` passed the fragment contract. `None`
    /// before loading and after a read or contract failure.
    pub source: Option<Arc<str>>,
    /// Whether the file reads `u_time` or `u_delta`, so its output changes
    /// with the clock alone. Set with `source`; an output-scope effect that
    /// reads the clock redraws its output every frame.
    pub reads_clock: bool,
}

impl ShaderStage {
    /// Stores a loaded file's wrapped source and what it says about the clock.
    pub(crate) fn set_source(&mut self, wrapped: String) {
        self.reads_clock = scope::source_reads_clock(&wrapped);
        self.source = Some(Arc::from(wrapped));
    }
}

/// A named custom effect (`shader "name" { }`), selected per window with
/// `rule { shader = name }` or a workspace default: up to four ordered
/// stages over a window's captured backdrop, damage-driven. Every stage but
/// the last renders offscreen; the last draws in the window's glass slot.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderDefinition {
    /// Window effect or output post-process.
    pub scope: ShaderScope,
    /// Processing divisor for the effect's own capture, `1..=4`. An output
    /// effect always runs at the output's own size and keeps the default.
    pub render_scale: i32,
    /// `source = "shader:<name>"`: another definition whose output stands in
    /// for the backdrop. Its stages are spliced in front of this one's at
    /// load time, so `stages` is then the whole chain.
    pub source: Option<String>,
    pub stages: Vec<ShaderStage>,
}

impl ShaderDefinition {
    /// Whether every stage's file loaded and passed the contract.
    pub fn fully_loaded(&self) -> bool {
        self.stages.iter().all(|stage| stage.source.is_some())
    }

    /// Whether any stage reads the clock.
    pub fn reads_clock(&self) -> bool {
        self.stages.iter().any(|stage| stage.reads_clock)
    }
}

pub(super) fn apply_shaders_block(raw: &mut RawConfig, body: &[waves::Entry]) {
    for (entry, _source) in warnings::located(body) {
        match entry {
            waves::Entry::Assign(key, value) if key == "enabled" => {
                set_bool(&mut raw.shaders_enabled, key, value)
            }
            waves::Entry::Assign(key, _) => {
                warnings::unknown_name(key, &["enabled"], "key", "shaders")
            }
            _ => warnings::unexpected_entry(entry, "shaders", &[]),
        }
    }
}

/// Splices every `source = "shader:<name>"` definition's source chain in
/// front of its own stages, after files have loaded so each file is read
/// once. The source's last output is saved under a host-reserved name (save
/// names starting with `tide_` can't be written by hand), the definition's
/// first stage reads it positionally, and its explicit `backdrop` reads
/// become reads of that output. Unknown names, cycles, clashing save names
/// and chains over the stage cap reject the definition, and everything that
/// sources it, with a warning.
pub(crate) fn expand_shader_sources(
    definitions: &mut HashMap<String, ShaderDefinition>,
) -> Vec<String> {
    use crate::shader_effect::StageTexture;
    type Expanded = Result<Vec<ShaderStage>, String>;
    fn expand(
        name: &str,
        definitions: &HashMap<String, ShaderDefinition>,
        visiting: &mut Vec<String>,
        done: &mut HashMap<String, Expanded>,
    ) -> Expanded {
        if let Some(result) = done.get(name) {
            return result.clone();
        }
        if visiting.iter().any(|visited| visited == name) {
            return Err(format!("its source chain loops back to {name:?}"));
        }
        let definition = definitions
            .get(name)
            .ok_or_else(|| format!("its source {name:?} is not a loaded definition"))?;
        if let Some(source) = definition
            .source
            .as_ref()
            .and_then(|source| definitions.get(source))
        {
            if source.scope.is_output() != definition.scope.is_output() {
                return Err(format!(
                    "it and its source {:?} must both be window or both be output shaders",
                    definition.source.as_deref().unwrap_or_default()
                ));
            }
        }
        let Some(source) = &definition.source else {
            return Ok(definition.stages.clone());
        };
        visiting.push(name.to_string());
        let base = expand(source, definitions, visiting, done);
        visiting.pop();
        let mut stages = base?;
        let saved = format!("tide_source_{}", stages.len());
        if let Some(last) = stages.last_mut() {
            last.save = Some(saved.clone());
        }
        let redirect = |texture: &StageTexture| match texture {
            StageTexture::Backdrop => StageTexture::Saved(saved.clone()),
            other => other.clone(),
        };
        for stage in &definition.stages {
            if let Some(name) = stage.save.as_ref().filter(|name| {
                stages
                    .iter()
                    .any(|earlier| earlier.save.as_ref() == Some(*name))
            }) {
                return Err(format!("it and its source both save \"{name}\""));
            }
            let mut stage = stage.clone();
            stage.input = stage.input.as_ref().map(redirect);
            stage.textures = stage
                .textures
                .iter()
                .map(|(binding, texture)| (binding.clone(), redirect(texture)))
                .collect::<Vec<_>>()
                .into();
            stages.push(stage);
        }
        if stages.len() > crate::shader_effect::MAX_STAGES {
            return Err(format!(
                "with its source it has {} stages, more than {}",
                stages.len(),
                crate::shader_effect::MAX_STAGES
            ));
        }
        Ok(stages)
    }

    let mut names: Vec<String> = definitions
        .iter()
        .filter(|(_, definition)| definition.source.is_some())
        .map(|(name, _)| name.clone())
        .collect();
    names.sort_unstable();
    let mut done = HashMap::new();
    let mut results = Vec::new();
    for name in names {
        let result = expand(&name, definitions, &mut Vec::new(), &mut done);
        done.insert(name.clone(), result.clone());
        results.push((name, result));
    }
    let mut warnings = Vec::new();
    for (name, result) in results {
        match result {
            Ok(stages) => {
                if let Some(definition) = definitions.get_mut(&name) {
                    definition.stages = stages;
                }
            }
            Err(reason) => {
                definitions.remove(&name);
                warnings.push(format!("Shader {name:?} skipped: {reason}"));
            }
        }
    }
    warnings
}
