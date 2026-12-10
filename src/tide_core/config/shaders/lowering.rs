use super::*;

struct ShaderError {
    message: String,
    source: Option<waves::SourcePosition>,
}

impl ShaderError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            source: warnings::position(),
        }
    }

    fn unknown(name: &str, candidates: &[&str], kind: &str) -> Self {
        let hint = warnings::suggestion(name, candidates);
        Self::new(format!("unknown {kind} `{name}`{hint}"))
    }
}

/// Lowers one named custom effect. A later definition with the same name
/// replaces the earlier one whole, so `stage` order is always the written
/// order of a single block. Anything this slice can't render as written
/// rejects the definition with a panel warning.
pub(in crate::tide_core::config) fn lower_shader_block(
    raw: &mut RawConfig,
    header: &str,
    body: &[waves::Entry],
) {
    let name = header.trim().to_lowercase();
    match parse_shader_definition(&name, body) {
        Ok(definition) => {
            if !raw.shader_definitions.contains_key(&name)
                && raw.shader_definitions.len() >= crate::shader_effect::MAX_DEFINITIONS
            {
                warnings::report(
                    &mut raw.shader_warnings,
                    format!(
                        "Shader {name:?} skipped: at most {} definitions are allowed",
                        crate::shader_effect::MAX_DEFINITIONS
                    ),
                );
                return;
            }
            raw.shader_definitions.insert(name, definition);
        }
        Err(error) => {
            raw.shader_definitions.remove(&name);
            let _source = warnings::at(error.source.as_ref());
            warnings::report(
                &mut raw.shader_warnings,
                format!("Shader {name:?} skipped: {}", error.message),
            );
        }
    }
}

fn parse_shader_definition(
    name: &str,
    body: &[waves::Entry],
) -> Result<ShaderDefinition, ShaderError> {
    if !valid_ripple_preset_name(name) || name == "none" {
        return Err(ShaderError::new(
            "needs an alphanumeric, dash, or underscore name other than `none`",
        ));
    }
    let mut definition = ShaderDefinition {
        scope: ShaderScope::Window,
        render_scale: 2,
        source: None,
        stages: Vec::new(),
    };
    let mut output_scope = false;
    let mut output_matcher = None;
    let mut output_enabled = None;
    let mut render_scale_written = false;
    for (entry, _source) in warnings::located(body) {
        match entry {
            waves::Entry::Assign(key, value) => match (key.as_str(), value.trim()) {
                ("source", "backdrop") | ("invalidate", "damage-box") => {}
                ("scope", "window") => output_scope = false,
                ("scope", "output") => output_scope = true,
                ("scope", other) => {
                    return Err(ShaderError::new(format!(
                        "scope = {other} is not supported, use window or output"
                    )));
                }
                ("output", _) => {
                    output_matcher = Some(valid_output_matcher(value).ok_or_else(|| {
                        ShaderError::new(format!(
                            "output must name a connector or monitor in at most {MAX_OUTPUT_MATCHER_BYTES} bytes"
                        ))
                    })?);
                }
                ("enabled", value) => {
                    output_enabled = Some(parse_bool(value).ok_or_else(|| {
                        ShaderError::new(format!("enabled must be true or false, got {value}"))
                    })?);
                }
                ("source", value) if value.starts_with("shader:") => {
                    let source = value["shader:".len()..].trim().to_lowercase();
                    if !valid_ripple_preset_name(&source) {
                        return Err(ShaderError::new(format!(
                            "source = {value} does not name a definition"
                        )));
                    }
                    definition.source = Some(source);
                }
                ("source" | "invalidate", other) => {
                    return Err(ShaderError::new(format!(
                        "{key} = {other} is not supported yet"
                    )));
                }
                ("render_scale", value) => match value.parse::<i32>() {
                    Ok(scale @ 1..=4) => {
                        definition.render_scale = scale;
                        render_scale_written = true;
                    }
                    _ => {
                        return Err(ShaderError::new(format!(
                            "render_scale must be an integer from 1 to 4, got {value}"
                        )))
                    }
                },
                (other, _) => {
                    return Err(ShaderError::unknown(
                        other,
                        &[
                            "scope",
                            "output",
                            "enabled",
                            "source",
                            "invalidate",
                            "render_scale",
                        ],
                        "key",
                    ))
                }
            },
            waves::Entry::Block(keyword, _, stage_body) if keyword == "stage" => {
                if definition.stages.len() == crate::shader_effect::MAX_STAGES {
                    return Err(ShaderError::new(format!(
                        "at most {} stages are allowed",
                        crate::shader_effect::MAX_STAGES
                    )));
                }
                definition.stages.push(parse_shader_stage(stage_body)?);
            }
            waves::Entry::Block(keyword, ..) => {
                return Err(ShaderError::unknown(keyword, &["stage"], "block"))
            }
            _ => {
                return Err(ShaderError::new(
                    "only settings and `stage` blocks are allowed",
                ))
            }
        }
    }
    if output_scope {
        if render_scale_written {
            return Err(ShaderError::new(
                "render_scale does not apply to scope = output, which runs at the output's size",
            ));
        }
        definition.scope = ShaderScope::Output(OutputShaderScope {
            output: output_matcher,
            enabled: output_enabled.unwrap_or(true),
        });
    } else if output_matcher.is_some() || output_enabled.is_some() {
        return Err(ShaderError::new(
            "`output` and `enabled` need scope = output",
        ));
    }
    let Some(last) = definition.stages.len().checked_sub(1) else {
        return Err(ShaderError::new("needs a `stage { file = \"...\" }` block"));
    };
    // The written order is the dependency order: a stage may only read
    // names saved by stages above it, so there is never a cycle to detect.
    let mut saved: Vec<&str> = Vec::new();
    for (index, stage) in definition.stages.iter().enumerate() {
        let reads = stage
            .input
            .iter()
            .chain(stage.textures.iter().map(|(_, texture)| texture));
        for texture in reads {
            if let crate::shader_effect::StageTexture::Saved(name) = texture {
                if !saved.contains(&name.as_str()) {
                    return Err(ShaderError::new(format!(
                        "stage {} reads \"get:{name}\", which no earlier stage saves",
                        index + 1
                    )));
                }
            }
        }
        if let Some(name) = &stage.save {
            if index == last {
                return Err(ShaderError::new(
                    "the last stage draws on screen and cannot `save`",
                ));
            }
            if saved.contains(&name.as_str()) {
                return Err(ShaderError::new(format!(
                    "\"{name}\" is saved by more than one stage"
                )));
            }
            saved.push(name);
        }
    }
    Ok(definition)
}

fn parse_shader_stage(body: &[waves::Entry]) -> Result<ShaderStage, ShaderError> {
    use crate::shader_effect::StageTexture;
    let mut file = None;
    let mut params = Vec::new();
    let mut input = None;
    let mut save = None;
    let mut textures: Vec<(String, StageTexture)> = Vec::new();
    for (entry, _source) in warnings::located(body) {
        match entry {
            waves::Entry::Assign(key, value) if key == "file" => file = Some(value.clone()),
            waves::Entry::Assign(key, value) if key == "source" => {
                input = Some(StageTexture::parse(value).ok_or_else(|| {
                    ShaderError::new(format!(
                        "stage source must be backdrop or \"get:name\", got {value}"
                    ))
                })?);
            }
            waves::Entry::Assign(key, value) if key == "save" => {
                let name = value.trim();
                if !crate::shader_effect::valid_param_name(name) {
                    return Err(ShaderError::new(format!(
                        "`{name}` cannot be a saved texture name"
                    )));
                }
                save = Some(name.to_string());
            }
            waves::Entry::Block(keyword, _, texture_body) if keyword == "textures" => {
                for (binding, _source) in warnings::located(texture_body) {
                    let waves::Entry::Assign(name, value) = binding else {
                        return Err(ShaderError::new(
                            "`textures` may only contain `name = source` entries",
                        ));
                    };
                    if !crate::shader_effect::valid_param_name(name) {
                        return Err(ShaderError::new(format!(
                            "`{name}` cannot be a texture binding name"
                        )));
                    }
                    let texture = StageTexture::parse(value).ok_or_else(|| {
                        ShaderError::new(format!(
                            "texture `{name}` must be backdrop or \"get:name\", got {value}"
                        ))
                    })?;
                    if let Some(existing) =
                        textures.iter_mut().find(|(existing, _)| existing == name)
                    {
                        existing.1 = texture;
                    } else {
                        textures.push((name.clone(), texture));
                    }
                }
                if textures.len() > crate::shader_effect::MAX_TEXTURES_PER_STAGE {
                    return Err(ShaderError::new(format!(
                        "at most {} extra textures per stage are allowed",
                        crate::shader_effect::MAX_TEXTURES_PER_STAGE
                    )));
                }
            }
            waves::Entry::Block(keyword, _, param_body) if keyword == "params" => {
                for (param, _source) in warnings::located(param_body) {
                    let waves::Entry::Assign(name, value) = param else {
                        return Err(ShaderError::new(
                            "`params` may only contain `name = value` entries",
                        ));
                    };
                    if !crate::shader_effect::valid_param_name(name) {
                        return Err(ShaderError::new(format!(
                            "`{name}` cannot be a parameter name"
                        )));
                    }
                    let value = parse_shader_param(value).ok_or_else(|| {
                        ShaderError::new(format!("parameter `{name}` needs a finite number, a list of 2 to 4 numbers, or a color"))
                    })?;
                    if let Some(existing) = params.iter_mut().find(|(existing, _)| existing == name)
                    {
                        existing.1 = value;
                    } else {
                        params.push((name.clone(), value));
                    }
                }
                if params.len() > crate::shader_effect::MAX_PARAMS_PER_STAGE {
                    return Err(ShaderError::new(format!(
                        "at most {} parameters per stage are allowed",
                        crate::shader_effect::MAX_PARAMS_PER_STAGE
                    )));
                }
            }
            waves::Entry::Assign(key, _) => {
                return Err(ShaderError::unknown(
                    key,
                    &["file", "source", "save"],
                    "stage key",
                ))
            }
            waves::Entry::Block(keyword, ..) => {
                return Err(ShaderError::unknown(
                    keyword,
                    &["textures", "params"],
                    "stage block",
                ))
            }
            _ => return Err(ShaderError::new("unexpected entry in a stage")),
        }
    }
    let file = file
        .filter(|file| !file.trim().is_empty())
        .ok_or_else(|| ShaderError::new("a stage needs `file = \"path.frag\"`"))?;
    if let Some((name, _)) = textures
        .iter()
        .find(|(name, _)| params.iter().any(|(param, _)| param == name))
    {
        return Err(ShaderError::new(format!(
            "`{name}` is both a parameter and a texture"
        )));
    }
    Ok(ShaderStage {
        file,
        path: PathBuf::new(),
        params: params.into(),
        input,
        save,
        textures: textures.into(),
        source: None,
        reads_clock: false,
    })
}

/// A color, a number, or a list of 2 to 4 numbers. Wave serializes colors
/// without the `#`, so six or eight hex digits with a letter among them read
/// as a color (even `1E0000`, which would also parse as a float), and a
/// color whose digits are all decimal has to be quoted with its `#`.
fn parse_shader_param(value: &str) -> Option<crate::shader_effect::ShaderParam> {
    use crate::shader_effect::ShaderParam;
    let bare = value.trim();
    if matches!(bare.len(), 6 | 8)
        && bare.chars().all(|c| c.is_ascii_hexdigit())
        && bare.chars().any(|c| c.is_ascii_alphabetic())
    {
        return parse_rgba_color(bare).map(ShaderParam::Vec4);
    }
    let finite = |item: &str| item.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    if let Some(number) = finite(value) {
        return Some(ShaderParam::Float(number));
    }
    if let Some(items) = parse_list_value(value) {
        let items: Option<Vec<f32>> = items.iter().map(|item| finite(item)).collect();
        return match items?.as_slice() {
            [x, y] => Some(ShaderParam::Vec2([*x, *y])),
            [x, y, z] => Some(ShaderParam::Vec3([*x, *y, *z])),
            [x, y, z, w] => Some(ShaderParam::Vec4([*x, *y, *z, *w])),
            _ => None,
        };
    }
    parse_rgba_color(value).map(ShaderParam::Vec4)
}
