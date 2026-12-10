//! Experimental ready-made window shaders: the `.frag` files from
//! `share/shaders/` embedded in the binary, plus the stage chains that make
//! them look like acrylic, tinted frost, a gradient wash or a prism edge.
//!
//! Two programs share this file (`#[path]`): the compositor reads embedded
//! files through `file = "preset:<name>.frag"`, and `tidectl shader new`
//! prints and copies them. Neither side uses every item, so dead-code
//! warnings are off here. The file depends on nothing outside `std`.
#![allow(dead_code)]

/// Every embedded file, by the name `preset:<name>` accepts.
pub const FILES: &[(&str, &str)] = &[
    (
        "acrylic.frag",
        include_str!("../../share/shaders/acrylic.frag"),
    ),
    (
        "blur-h.frag",
        include_str!("../../share/shaders/blur-h.frag"),
    ),
    (
        "blur-v.frag",
        include_str!("../../share/shaders/blur-v.frag"),
    ),
    ("crt.frag", include_str!("../../share/shaders/crt.frag")),
    (
        "edge-mix.frag",
        include_str!("../../share/shaders/edge-mix.frag"),
    ),
    (
        "gauss-h.frag",
        include_str!("../../share/shaders/gauss-h.frag"),
    ),
    (
        "gauss-v.frag",
        include_str!("../../share/shaders/gauss-v.frag"),
    ),
    (
        "gradient-tint.frag",
        include_str!("../../share/shaders/gradient-tint.frag"),
    ),
    (
        "grayscale.frag",
        include_str!("../../share/shaders/grayscale.frag"),
    ),
    ("prism.frag", include_str!("../../share/shaders/prism.frag")),
    (
        "template.frag",
        include_str!("../../share/shaders/template.frag"),
    ),
    ("tint.frag", include_str!("../../share/shaders/tint.frag")),
];

/// The prefix of a stage `file` that names an embedded file.
pub const FILE_PREFIX: &str = "preset:";

/// One stage of a preset: an embedded file and the params written for it.
pub struct PresetStage {
    pub file: &'static str,
    pub params: &'static [(&'static str, &'static str)],
}

/// A named stage chain. The last stage is the one `tidectl shader new
/// --from` copies for editing; the earlier ones stay `preset:` references.
pub struct Preset {
    pub name: &'static str,
    pub summary: &'static str,
    /// `render_scale` written in the definition, when it differs from the default.
    pub render_scale: Option<&'static str>,
    pub stages: &'static [PresetStage],
}

const GAUSS_H: &str = "gauss-h.frag";
const GAUSS_V: &str = "gauss-v.frag";

pub const PRESETS: &[Preset] = &[
    Preset {
        name: "acrylic",
        summary: "light blur, a faint neutral tint and fine grain",
        render_scale: None,
        stages: &[
            PresetStage {
                file: GAUSS_H,
                params: &[("sigma", "2.0")],
            },
            PresetStage {
                file: GAUSS_V,
                params: &[("sigma", "2.0")],
            },
            PresetStage {
                file: "acrylic.frag",
                params: &[
                    ("tint_color", "\"#20262E\""),
                    ("tint_strength", "0.10"),
                    ("saturation", "1.15"),
                    ("grain", "0.03"),
                ],
            },
        ],
    },
    Preset {
        name: "tinted-frost",
        summary: "strong frosted blur with a clear color cast",
        render_scale: Some("3"),
        stages: &[
            PresetStage {
                file: GAUSS_H,
                params: &[("sigma", "2.5")],
            },
            PresetStage {
                file: GAUSS_V,
                params: &[("sigma", "2.5")],
            },
            PresetStage {
                file: "tint.frag",
                params: &[("strength", "0.28"), ("tint_color", "\"#6FD6C0\"")],
            },
        ],
    },
    Preset {
        name: "gradient-tint",
        summary: "nearly sharp backdrop under a two-color gradient wash",
        render_scale: None,
        stages: &[
            PresetStage {
                file: GAUSS_H,
                params: &[("sigma", "1.0")],
            },
            PresetStage {
                file: GAUSS_V,
                params: &[("sigma", "1.0")],
            },
            PresetStage {
                file: "gradient-tint.frag",
                params: &[
                    ("top_color", "\"#FF5FA8\""),
                    ("bottom_color", "\"#3F8CFF\""),
                    ("strength", "0.34"),
                    ("angle", "0"),
                ],
            },
        ],
    },
    Preset {
        name: "prism",
        summary: "clear middle, lens-like edge with color fringes",
        render_scale: None,
        stages: &[PresetStage {
            file: "prism.frag",
            params: &[("bend", "0.06"), ("split", "0.6"), ("edge_width", "0.35")],
        }],
    },
];

/// What `tidectl shader new` starts from without `--from`.
pub const TEMPLATE: Preset = Preset {
    name: "template",
    summary: "a one-stage wash to edit",
    render_scale: None,
    stages: &[PresetStage {
        file: "template.frag",
        params: &[("strength", "0.3"), ("wash_color", "\"#88CCFF\"")],
    }],
};

/// Source of an embedded file; `acrylic` and `acrylic.frag` both work.
pub fn file_source(name: &str) -> Option<&'static str> {
    let name = name.trim();
    FILES
        .iter()
        .find(|(file, _)| {
            *file == name || file.strip_suffix(".frag").is_some_and(|stem| stem == name)
        })
        .map(|(_, source)| *source)
}

/// The names `preset:` accepts, for error messages.
pub fn file_names() -> String {
    FILES
        .iter()
        .map(|(file, _)| *file)
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn preset(name: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|preset| preset.name == name.trim())
}

/// The `shader <name> { }` block for a preset. Earlier stages point at
/// embedded files; the last uses `last_file` when given (a copy the user
/// edits) and its embedded file otherwise.
pub fn definition_block(name: &str, preset: &Preset, last_file: Option<&str>) -> String {
    let mut block = format!("shader {name} {{\n");
    if let Some(scale) = preset.render_scale {
        block.push_str(&format!("    render_scale = {scale}\n"));
    }
    for (index, stage) in preset.stages.iter().enumerate() {
        let file = match last_file {
            Some(path) if index + 1 == preset.stages.len() => path.to_string(),
            _ => format!("{FILE_PREFIX}{}", stage.file),
        };
        block.push_str(&format!("    stage {{\n        file = \"{file}\"\n"));
        if !stage.params.is_empty() {
            block.push_str("        params {\n");
            for (key, value) in stage.params {
                block.push_str(&format!("            {key} = {value}\n"));
            }
            block.push_str("        }\n");
        }
        block.push_str("    }\n");
    }
    block.push_str("}\n");
    block
}

/// The `rule { }` block that applies a definition to one app.
pub fn rule_block(name: &str) -> String {
    format!("rule {{\n    app_id = kitty\n    shader = {name}\n}}\n")
}
