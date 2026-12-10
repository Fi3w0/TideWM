//! Custom `.frag` effects: the fixed fragment contract, the host wrapper and
//! bounded file loading (Phase 7, see `SHADER_DESIGN.md`).
//!
//! A user file defines `vec4 tide_effect(vec2 uv)` plus optional helpers and
//! returns premultiplied RGBA. The host owns everything else: `#version`,
//! precision, Smithay's `//_DEFINES_` variants, every uniform declaration,
//! `main`, opacity and rounded clipping. The contract check below is API
//! hygiene over a small GLSL token stream, not an execution sandbox; custom
//! shaders are trusted native GPU programs.

use std::{
    collections::{HashMap, HashSet},
    fs,
    hash::{Hash, Hasher},
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    sync::Arc,
    time::Instant,
};

use smithay::{
    backend::renderer::{
        element::{Element, Id, Kind, RenderElement},
        gles::{
            ffi, GlesError, GlesFrame, GlesRenderer, GlesTexProgram, GlesTexture, Uniform,
            UniformName, UniformType, UniformValue,
        },
        utils::CommitCounter,
        ContextId, Renderer, Texture,
    },
    utils::{user_data::UserDataMap, Buffer, Physical, Rectangle, Scale, Transform},
};

/// Largest accepted `.frag` source.
pub const MAX_SOURCE_BYTES: usize = 64 * 1024;
/// Largest total of wrapped sources one configuration may load.
pub const MAX_CANDIDATE_BYTES: usize = 1024 * 1024;
pub const MAX_DEFINITIONS: usize = 32;
pub const MAX_STAGES: usize = 4;
pub const MAX_PARAMS_PER_STAGE: usize = 8;
pub const MAX_NAME_BYTES: usize = 64;
/// Extra `textures { }` sampler bindings one stage may declare. With the
/// implicit `tex` that is five texture units, inside GLES2's guaranteed
/// minimum of eight, so no driver query is needed yet.
pub const MAX_TEXTURES_PER_STAGE: usize = 4;
/// Texture unit of a layer's `ignore_alpha` mask, after the extra textures.
const ALPHA_MASK_UNIT: usize = 1 + MAX_TEXTURES_PER_STAGE;
/// Windows that may draw a custom effect at once.
pub const MAX_ACTIVE_INSTANCES: usize = 128;
/// Aggregate RGBA8-equivalent payload of every custom effect capture.
pub const MAX_PAYLOAD_BYTES: u64 = 64 * 1024 * 1024;

/// `ceil(w / divisor) * ceil(h / divisor) * 4`, saturating.
pub fn capture_payload_bytes(width: i32, height: i32, divisor: i32) -> u64 {
    let divisor = i64::from(divisor.max(1));
    let side = |length: i32| {
        u64::try_from((i64::from(length.max(0)) + divisor - 1) / divisor).unwrap_or(0)
    };
    side(width).saturating_mul(side(height)).saturating_mul(4)
}

/// The only function a user file must define.
pub const ENTRY_POINT: &str = "tide_effect";

/// Host-declared uniforms every effect can read, in draw order.
pub const CONTRACT_UNIFORMS: &[(&str, &str)] = &[
    ("u_size", "vec2"),
    ("u_texture_size", "vec2"),
    ("u_content_rect", "vec4"),
    ("u_texel", "vec2"),
    ("u_time", "float"),
    ("u_delta", "float"),
    ("u_corner_radii", "vec4"),
    ("u_rounding_power", "float"),
    ("u_antialias", "float"),
];

/// Names that belong to Smithay's texture program or the host output path.
/// They may not appear in user source at all.
const FORBIDDEN_IDENTIFIERS: &[&str] = &[
    "main",
    "alpha",
    "tint",
    "v_coords",
    "matrix",
    "tex_matrix",
    "vert",
    "vert_position",
    "gl_FragColor",
    "gl_FragData",
];

/// The host emits every declaration and the precision statement.
const FORBIDDEN_KEYWORDS: &[&str] = &["uniform", "attribute", "varying", "precision", "invariant"];

const ALLOWED_DIRECTIVES: &[&str] = &[
    "define", "undef", "if", "ifdef", "ifndef", "else", "elif", "endif", "error",
];

const BUILTIN_TYPES: &[&str] = &[
    "void",
    "bool",
    "int",
    "float",
    "vec2",
    "vec3",
    "vec4",
    "bvec2",
    "bvec3",
    "bvec4",
    "ivec2",
    "ivec3",
    "ivec4",
    "mat2",
    "mat3",
    "mat4",
    "sampler2D",
    "samplerCube",
];

/// GLSL ES 1.00 keywords and reserved words a parameter name may not use.
const GLSL_KEYWORDS: &[&str] = &[
    "attribute",
    "const",
    "uniform",
    "varying",
    "break",
    "continue",
    "do",
    "for",
    "while",
    "if",
    "else",
    "in",
    "out",
    "inout",
    "true",
    "false",
    "lowp",
    "mediump",
    "highp",
    "precision",
    "invariant",
    "discard",
    "return",
    "struct",
    "asm",
    "class",
    "union",
    "enum",
    "typedef",
    "template",
    "this",
    "packed",
    "goto",
    "switch",
    "default",
    "inline",
    "noinline",
    "volatile",
    "public",
    "static",
    "extern",
    "external",
    "interface",
    "flat",
    "long",
    "short",
    "double",
    "half",
    "fixed",
    "unsigned",
    "superp",
    "input",
    "output",
    "hvec2",
    "hvec3",
    "hvec4",
    "dvec2",
    "dvec3",
    "dvec4",
    "fvec2",
    "fvec3",
    "fvec4",
    "sampler1D",
    "sampler3D",
    "sampler1DShadow",
    "sampler2DShadow",
    "sampler2DRect",
    "sampler3DRect",
    "sampler2DRectShadow",
    "sizeof",
    "cast",
    "namespace",
    "using",
];

/// Where a stage reads a texture from: the window's captured backdrop, or
/// the output of an earlier stage that `save`d it (`"get:name"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum StageTexture {
    Backdrop,
    Saved(String),
}

impl StageTexture {
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        if value == "backdrop" {
            return Some(Self::Backdrop);
        }
        value
            .strip_prefix("get:")
            .filter(|name| valid_param_name(name))
            .map(|name| Self::Saved(name.to_string()))
    }
}

/// One user parameter, lowered to a GLSL uniform type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShaderParam {
    Float(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
}

impl ShaderParam {
    pub fn glsl_type(&self) -> &'static str {
        match self {
            Self::Float(_) => "float",
            Self::Vec2(_) => "vec2",
            Self::Vec3(_) => "vec3",
            Self::Vec4(_) => "vec4",
        }
    }
}

impl ShaderParam {
    fn uniform_type(&self) -> UniformType {
        match self {
            Self::Float(_) => UniformType::_1f,
            Self::Vec2(_) => UniformType::_2f,
            Self::Vec3(_) => UniformType::_3f,
            Self::Vec4(_) => UniformType::_4f,
        }
    }

    fn uniform_value(&self) -> UniformValue {
        match *self {
            Self::Float(value) => value.into(),
            Self::Vec2(value) => value.into(),
            Self::Vec3(value) => value.into(),
            Self::Vec4(value) => value.into(),
        }
    }

    fn hash_bits(&self, hash: &mut impl Hasher) {
        let values: &[f32] = match self {
            Self::Float(value) => std::slice::from_ref(value),
            Self::Vec2(value) => value,
            Self::Vec3(value) => value,
            Self::Vec4(value) => value,
        };
        for value in values {
            value.to_bits().hash(hash);
        }
    }
}

/// Whether `name` can become a user parameter uniform: an ASCII GLSL
/// identifier within the length cap that cannot shadow host names.
pub fn valid_param_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    name.len() <= MAX_NAME_BYTES
        && (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.contains("__")
        && !reserved_prefix(name)
        && !FORBIDDEN_IDENTIFIERS.contains(&name)
        && !BUILTIN_TYPES.contains(&name)
        && !GLSL_KEYWORDS.contains(&name)
        && name != "tex"
        && name != "size"
}

fn reserved_prefix(name: &str) -> bool {
    name.starts_with("u_") || name.starts_with("gl_") || name.starts_with("tide_")
}

#[derive(Debug, Clone, PartialEq)]
enum Token<'a> {
    Ident(&'a str),
    Punct(char),
    Other,
}

/// Replaces comments with spaces, keeping every newline so driver line
/// numbers still match the user's file. Comments are dropped rather than
/// passed through because Smithay substitutes every `//_DEFINES_` marker in
/// the whole source, including one inside a user comment.
fn strip_comments(source: &str) -> Result<String, String> {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
        } else if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
            index += 2;
            loop {
                if index >= bytes.len() {
                    return Err("unterminated /* comment".to_string());
                }
                if bytes[index] == b'*' && bytes.get(index + 1) == Some(&b'/') {
                    index += 2;
                    out.push(' ');
                    break;
                }
                if bytes[index] == b'\n' {
                    out.push('\n');
                }
                index += 1;
            }
        } else {
            let ch = source[index..]
                .chars()
                .next()
                .expect("index is a char boundary");
            out.push(ch);
            index += ch.len_utf8();
        }
    }
    Ok(out)
}

fn tokenize(line: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let bytes = line.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte.is_ascii_alphabetic() || byte == b'_' {
            let start = index;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
            {
                index += 1;
            }
            tokens.push(Token::Ident(&line[start..index]));
        } else if byte.is_ascii_digit()
            || (byte == b'.' && bytes.get(index + 1).is_some_and(u8::is_ascii_digit))
        {
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'.')
            {
                index += 1;
            }
            tokens.push(Token::Other);
        } else if byte.is_ascii_whitespace() {
            index += 1;
        } else {
            tokens.push(Token::Punct(byte as char));
            index += 1;
        }
    }
    tokens
}

/// Checks a user `.frag` against the fixed contract: no NUL, ASCII outside
/// comments, only conditional/define directives, no host-owned declarations
/// or identifiers, and exactly one `vec4 tide_effect(vec2 uv)` definition.
pub fn validate_fragment_contract(source: &str) -> Result<(), String> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(format!(
            "source is {} bytes, the limit is {MAX_SOURCE_BYTES}",
            source.len()
        ));
    }
    if source.contains('\0') {
        return Err("source contains a NUL byte".to_string());
    }
    let code = strip_comments(source)?;
    let mut tokens = Vec::new();
    for (line_no, line) in code.lines().enumerate() {
        let line_no = line_no + 1;
        if let Some(bad) = line.chars().find(|c| !c.is_ascii()) {
            return Err(format!(
                "line {line_no}: non-ASCII character {bad:?} outside a comment"
            ));
        }
        let trimmed = line.trim_start();
        if let Some(directive) = trimmed.strip_prefix('#') {
            let name = directive
                .trim_start()
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap_or("");
            if !ALLOWED_DIRECTIVES.contains(&name) {
                return Err(format!(
                    "line {line_no}: #{name} is not allowed, the host owns the GLSL version, extensions and line mapping"
                ));
            }
            if directive.contains("##") {
                return Err(format!("line {line_no}: token pasting (##) is not allowed"));
            }
        }
        for token in tokenize(line) {
            if let Token::Ident(ident) = token {
                if FORBIDDEN_IDENTIFIERS.contains(&ident) {
                    return Err(format!(
                        "line {line_no}: `{ident}` is reserved, the host writes the output and applies opacity"
                    ));
                }
                if FORBIDDEN_KEYWORDS.contains(&ident) {
                    return Err(format!(
                        "line {line_no}: `{ident}` is not allowed, the host emits every declaration and the precision"
                    ));
                }
            }
            tokens.push((line_no, token));
        }
    }

    let mut types: HashSet<&str> = BUILTIN_TYPES.iter().copied().collect();
    let mut entry_definitions = 0usize;
    let mut depth = 0i32;
    let mut index = 0;
    while index < tokens.len() {
        let (line_no, token) = &tokens[index];
        match token {
            Token::Punct('{') => depth += 1,
            Token::Punct('}') => depth -= 1,
            Token::Ident("struct") => {
                if let Some((_, Token::Ident(name))) = tokens.get(index + 1) {
                    check_declared_name(name, *line_no)?;
                    types.insert(name);
                }
            }
            Token::Ident(ty) if types.contains(ty) => {
                if let Some((decl_line, Token::Ident(name))) = tokens.get(index + 1) {
                    if *name == ENTRY_POINT {
                        let signature = tokens.get(index + 2..index + 6).map(|window| {
                            window
                                .iter()
                                .map(|(_, token)| token.clone())
                                .collect::<Vec<_>>()
                        });
                        let is_definition = *ty == "vec4"
                            && depth == 0
                            && matches!(
                                signature.as_deref(),
                                Some([
                                    Token::Punct('('),
                                    Token::Ident("vec2"),
                                    Token::Ident(_),
                                    Token::Punct(')')
                                ])
                            );
                        if !is_definition {
                            return Err(format!(
                                "line {decl_line}: `{ENTRY_POINT}` must be declared as `vec4 {ENTRY_POINT}(vec2 uv)`"
                            ));
                        }
                        if matches!(tokens.get(index + 6), Some((_, Token::Punct('{')))) {
                            entry_definitions += 1;
                        }
                    } else {
                        check_declared_name(name, *decl_line)?;
                        check_declarator_list(&tokens, index + 2)?;
                    }
                }
            }
            _ => {}
        }
        index += 1;
    }
    match entry_definitions {
        0 => Err(format!("no `vec4 {ENTRY_POINT}(vec2 uv)` definition")),
        1 => Ok(()),
        _ => Err(format!("`{ENTRY_POINT}` is defined more than once")),
    }
}

/// Checks the trailing declarators of `float a = f(x, y), b;`. Function
/// parameters need no special case: each has its own type token.
fn check_declarator_list(tokens: &[(usize, Token<'_>)], start: usize) -> Result<(), String> {
    let mut nesting = 0i32;
    let mut index = start;
    while let Some((line_no, token)) = tokens.get(index) {
        match token {
            Token::Punct('(') | Token::Punct('[') => nesting += 1,
            Token::Punct(')') | Token::Punct(']') if nesting > 0 => nesting -= 1,
            Token::Punct(')') | Token::Punct(';') | Token::Punct('{') if nesting == 0 => {
                return Ok(());
            }
            Token::Punct(',') if nesting == 0 => {
                if let Some((_, Token::Ident(name))) = tokens.get(index + 1) {
                    check_declared_name(name, *line_no)?;
                }
            }
            _ => {}
        }
        index += 1;
    }
    Ok(())
}

fn check_declared_name(name: &str, line_no: usize) -> Result<(), String> {
    if name == "tex" || name == "size" || reserved_prefix(name) {
        return Err(format!(
            "line {line_no}: `{name}` is reserved for host uniforms and may not be declared"
        ));
    }
    Ok(())
}

/// Wraps a validated user source into a Smithay texture-shader program:
/// host prelude (source string 0), the user file from line 1 (string 1),
/// then the host epilogue (string 2) so driver logs name the right file.
pub fn wrap_texture_fragment(
    user_source: &str,
    params: &[(String, ShaderParam)],
    textures: &[(String, StageTexture)],
) -> String {
    let code = strip_comments(user_source).unwrap_or_else(|_| user_source.to_string());
    let mut out = String::with_capacity(code.len() + 2048);
    out.push_str(
        "#version 100\n\
         //_DEFINES_\n\
         #if defined(EXTERNAL)\n\
         #extension GL_OES_EGL_image_external : require\n\
         #endif\n\
         precision highp float;\n\
         #if defined(EXTERNAL)\n\
         uniform samplerExternalOES tex;\n\
         #else\n\
         uniform sampler2D tex;\n\
         #endif\n\
         uniform float alpha;\n\
         #if defined(DEBUG_FLAGS)\n\
         uniform float tint;\n\
         #endif\n\
         varying vec2 v_coords;\n\
         uniform sampler2D u_alpha_mask;\n\
         uniform float u_ignore_alpha;\n",
    );
    for (name, ty) in CONTRACT_UNIFORMS {
        out.push_str(&format!("uniform {ty} {name};\n"));
    }
    for (name, value) in params {
        out.push_str(&format!("uniform {} {name};\n", value.glsl_type()));
    }
    for (name, _) in textures {
        out.push_str(&format!("uniform sampler2D {name};\n"));
    }
    out.push_str("#line 1 1\n");
    out.push_str(&code);
    if !code.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(
        "#line 1 2\n\
         float tide_rounded_mask() {\n\
         vec2 point = v_coords * u_size;\n\
         vec2 center;\n\
         float radius;\n\
         if (point.x < u_corner_radii.x && point.y < u_corner_radii.x) {\n\
         radius = u_corner_radii.x;\n\
         center = vec2(radius);\n\
         } else if (point.x > u_size.x - u_corner_radii.y && point.y < u_corner_radii.y) {\n\
         radius = u_corner_radii.y;\n\
         center = vec2(u_size.x - radius, radius);\n\
         } else if (point.x > u_size.x - u_corner_radii.z && point.y > u_size.y - u_corner_radii.z) {\n\
         radius = u_corner_radii.z;\n\
         center = vec2(u_size.x - radius, u_size.y - radius);\n\
         } else if (point.x < u_corner_radii.w && point.y > u_size.y - u_corner_radii.w) {\n\
         radius = u_corner_radii.w;\n\
         center = vec2(radius, u_size.y - radius);\n\
         } else {\n\
         return 1.0;\n\
         }\n\
         radius = min(radius, min(u_size.x, u_size.y) * 0.5);\n\
         if (radius < 0.01)\n\
         return 1.0;\n\
         vec2 q = abs(point - center) / radius;\n\
         float distance = pow(pow(q.x, u_rounding_power) + pow(q.y, u_rounding_power), 1.0 / u_rounding_power);\n\
         float antialias = u_antialias / radius;\n\
         return 1.0 - smoothstep(1.0 - antialias, 1.0 + antialias, distance);\n\
         }\n\
         void main() {\n\
         vec4 color = tide_effect(v_coords);\n\
         color.a = clamp(color.a, 0.0, 1.0);\n\
         color.rgb = clamp(color.rgb, vec3(0.0), vec3(color.a));\n\
         color *= tide_rounded_mask() * alpha;\n\
         if (u_ignore_alpha >= 0.0)\n\
         color *= step(u_ignore_alpha, texture2D(u_alpha_mask, v_coords).a);\n\
         #if defined(DEBUG_FLAGS)\n\
         if (tint == 1.0)\n\
         color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;\n\
         #endif\n\
         gl_FragColor = color;\n\
         }\n",
    );
    out
}

/// Reads one `.frag` file without following it into a FIFO or device and
/// without trusting metadata length: at most `MAX_SOURCE_BYTES + 1` bytes are
/// read, then the result must be UTF-8.
pub fn read_fragment_file(path: &Path) -> Result<String, String> {
    if path.extension().and_then(|ext| ext.to_str()) != Some("frag") {
        return Err("shader files must use the .frag extension".to_string());
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|err| err.to_string())?;
    let metadata = file.metadata().map_err(|err| err.to_string())?;
    if !metadata.is_file() {
        return Err("not a regular file".to_string());
    }
    let mut bytes = Vec::new();
    file.take(MAX_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| err.to_string())?;
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err(format!("larger than the {MAX_SOURCE_BYTES}-byte limit"));
    }
    String::from_utf8(bytes).map_err(|_| "not valid UTF-8".to_string())
}

fn contract_uniform_type(glsl_type: &str) -> UniformType {
    match glsl_type {
        "vec2" => UniformType::_2f,
        "vec4" => UniformType::_4f,
        _ => UniformType::_1f,
    }
}

fn source_hash(source: &str) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hash);
    hash.finish()
}

/// A compiled program together with the schema it was built for: its
/// parameters and texture bindings. Drawing with any other schema would bind
/// uniforms the program lacks.
#[derive(Clone)]
pub struct ShaderProgram {
    /// Hash of the wrapped source, for damage identity.
    pub generation: u64,
    pub program: GlesTexProgram,
    pub params: Arc<[(String, ShaderParam)]>,
    pub textures: Arc<[(String, StageTexture)]>,
}

#[derive(Default)]
struct CachedProgram {
    good: Option<ShaderProgram>,
    good_source: Option<Arc<str>>,
    /// Source that failed to compile, never retried until it changes.
    failed: Option<Arc<str>>,
    /// The driver's reason for `failed`, re-reported after a reload.
    failure_reason: Option<String>,
}

impl CachedProgram {
    /// A last-good program, or a source that hasn't failed yet.
    fn can_draw(&self, source: Option<&Arc<str>>) -> bool {
        self.good.is_some()
            || source.is_some_and(|source| {
                self.failed
                    .as_ref()
                    .is_none_or(|failed| !Arc::ptr_eq(failed, source) && **failed != **source)
            })
    }
}

/// Pointer equality first so a steady frame never rereads the source; a
/// reload hands in a fresh `Arc`, which is adopted once it compares equal.
fn same_source(cached: &mut Option<Arc<str>>, source: &Arc<str>) -> bool {
    match cached {
        Some(cached) if Arc::ptr_eq(cached, source) => true,
        Some(cached) if **cached == **source => {
            *cached = source.clone();
            true
        }
        _ => false,
    }
}

pub struct ProgramLookup {
    pub program: Option<ShaderProgram>,
    /// Set once, the first time a new source fails to compile.
    pub failure: Option<String>,
    /// A compile was needed but this frame's budget was spent.
    pub deferred: bool,
}

fn stage_label(name: &str, index: usize, stage_count: usize) -> String {
    if stage_count > 1 {
        format!("Shader {name:?} stage {}", index + 1)
    } else {
        format!("Shader {name:?}")
    }
}

/// Last-good compiled program per definition stage. A changed source
/// compiles once; a failure is remembered so a broken file never recompiles
/// every frame, and the previous program stays in use until the file is
/// fixed. Removing a definition drops its entries.
#[derive(Default)]
pub struct CustomShaderPrograms {
    entries: HashMap<String, Vec<CachedProgram>>,
    /// Programs belong to one GL context; a replacement renderer drops them.
    context: Option<ContextId<GlesTexture>>,
    compiles: u64,
    compile_failures: u64,
}

impl CustomShaderPrograms {
    /// `(programs, compiles, compile_failures)` for `tidectl perf`.
    pub fn stats(&self) -> (usize, u64, u64) {
        let programs = self
            .entries
            .values()
            .flatten()
            .filter(|entry| entry.good.is_some())
            .count();
        (programs, self.compiles, self.compile_failures)
    }

    /// Whether every stage could draw without compiling anything known to
    /// fail: each has a last-good program or a source not yet tried.
    pub fn can_draw(&self, name: &str, stages: &[crate::config::ShaderStage]) -> bool {
        let cached = self.entries.get(name);
        stages.iter().enumerate().all(|(index, stage)| {
            match cached.and_then(|entries| entries.get(index)) {
                Some(entry) => entry.can_draw(stage.source.as_ref()),
                None => stage.source.is_some(),
            }
        })
    }

    /// The program to draw stage `index` of `name` with this frame. A stage
    /// whose source failed to load or compile keeps drawing its last-good
    /// program. At most `compile_budget` new programs compile per call site
    /// and frame.
    pub fn lookup(
        &mut self,
        renderer: &mut GlesRenderer,
        name: &str,
        index: usize,
        stage_count: usize,
        stage: &crate::config::ShaderStage,
        compile_budget: &mut usize,
    ) -> ProgramLookup {
        let context = renderer.context_id();
        if self.context.as_ref() != Some(&context) {
            self.entries.clear();
            self.context = Some(context);
        }
        if !self.entries.contains_key(name) {
            self.entries.insert(name.to_string(), Vec::new());
        }
        let Self {
            entries,
            compiles,
            compile_failures,
            ..
        } = self;
        let stages = entries.get_mut(name).expect("entry inserted above");
        stages.resize_with(stage_count, CachedProgram::default);
        let entry = &mut stages[index];
        let mut lookup = ProgramLookup {
            program: None,
            failure: None,
            deferred: false,
        };
        let Some(source) = stage.source.as_ref() else {
            lookup.program = entry.good.clone();
            return lookup;
        };
        if same_source(&mut entry.good_source, source) {
            if let Some(good) = &mut entry.good {
                // Same source means the same declarations, so only parameter
                // values and texture binding sources can have moved.
                good.params = stage.params.clone();
                good.textures = stage.textures.clone();
            }
            lookup.program = entry.good.clone();
            return lookup;
        }
        if same_source(&mut entry.failed, source) {
            lookup.program = entry.good.clone();
            return lookup;
        }
        if *compile_budget == 0 {
            lookup.deferred = true;
            lookup.program = entry.good.clone();
            return lookup;
        }
        *compile_budget -= 1;
        *compiles += 1;
        let uniforms: Vec<UniformName<'_>> = CONTRACT_UNIFORMS
            .iter()
            .map(|(name, ty)| UniformName::new(*name, contract_uniform_type(ty)))
            .chain(
                stage
                    .params
                    .iter()
                    .map(|(name, value)| UniformName::new(name.as_str(), value.uniform_type())),
            )
            .chain(
                stage
                    .textures
                    .iter()
                    .map(|(name, _)| UniformName::new(name.as_str(), UniformType::_1i)),
            )
            .chain([
                UniformName::new("u_alpha_mask", UniformType::_1i),
                UniformName::new("u_ignore_alpha", UniformType::_1f),
            ])
            .collect();
        match renderer.compile_custom_texture_shader(&**source, &uniforms) {
            Ok(program) => {
                entry.failed = None;
                entry.good_source = Some(source.clone());
                entry.good = Some(ShaderProgram {
                    generation: source_hash(source),
                    program,
                    params: stage.params.clone(),
                    textures: stage.textures.clone(),
                });
                lookup.program = entry.good.clone();
            }
            Err(err) => {
                *compile_failures += 1;
                let reason = driver_compile_log(renderer, source)
                    .unwrap_or_else(|| format!("{err}; the driver log is in the journal"));
                lookup.failure = Some(compile_failure_message(
                    &stage_label(name, index, stage_count),
                    &reason,
                    entry.good.is_some(),
                ));
                entry.failed = Some(source.clone());
                entry.failure_reason = Some(reason);
                lookup.program = entry.good.clone();
            }
        }
        lookup
    }

    /// Drops entries for removed definitions and stages and reports every
    /// stage whose current source is still the one that failed, so a reload
    /// doesn't clear a live compile diagnostic from the panel.
    pub fn retain_definitions(
        &mut self,
        definitions: &HashMap<String, crate::config::ShaderDefinition>,
    ) -> Vec<String> {
        self.entries
            .retain(|name, _| definitions.contains_key(name));
        let mut failures = Vec::new();
        for (name, entries) in &mut self.entries {
            let stages = &definitions[name].stages;
            entries.truncate(stages.len());
            for (index, (entry, stage)) in entries.iter_mut().zip(stages.iter()).enumerate() {
                let Some(source) = stage.source.as_ref() else {
                    continue;
                };
                if same_source(&mut entry.failed, source) {
                    failures.push(compile_failure_message(
                        &stage_label(name, index, stages.len()),
                        entry.failure_reason.as_deref().unwrap_or("compile error"),
                        entry.good.is_some(),
                    ));
                }
            }
        }
        failures.sort_unstable();
        failures
    }
}

fn compile_failure_message(label: &str, reason: &str, has_previous: bool) -> String {
    format!(
        "{label} did not compile: {reason}; {}",
        if has_previous {
            "keeping the previous program"
        } else {
            "drawing without it"
        }
    )
}

/// Longest driver diagnostic carried onto the panel.
const MAX_DRIVER_LOG_BYTES: usize = 240;

/// Smithay reports a failed compile only as `ShaderCompileError` and sends
/// the driver's text to the journal, so a failure is compiled once more
/// here, alone, to read that text for the panel. Runs only after a failure,
/// never per frame.
fn driver_compile_log(renderer: &mut GlesRenderer, source: &str) -> Option<String> {
    let source = source.replace("//_DEFINES_", "");
    let log = renderer
        .with_context(|gl| {
            // SAFETY: `with_context` made this renderer's context current;
            // the pointers stay valid for these calls and the shader object
            // is deleted before returning.
            unsafe {
                let shader = gl.CreateShader(ffi::FRAGMENT_SHADER);
                if shader == 0 {
                    return None;
                }
                let pointer = source.as_ptr() as *const ffi::types::GLchar;
                let length = source.len() as ffi::types::GLint;
                gl.ShaderSource(shader, 1, &pointer, &length);
                gl.CompileShader(shader);
                let mut log_length = 0;
                gl.GetShaderiv(shader, ffi::INFO_LOG_LENGTH, &mut log_length);
                let mut log = vec![0u8; log_length.max(0) as usize];
                let mut written = 0;
                gl.GetShaderInfoLog(
                    shader,
                    log_length,
                    &mut written,
                    log.as_mut_ptr() as *mut ffi::types::GLchar,
                );
                gl.DeleteShader(shader);
                log.truncate(written.max(0) as usize);
                Some(String::from_utf8_lossy(&log).into_owned())
            }
        })
        .ok()??;
    summarize_driver_log(&log)
}

/// First error line of a driver log, with Mesa's `1:LINE(COL)` source
/// prefix rewritten to the user's file (source string 1 in the wrapper).
fn summarize_driver_log(log: &str) -> Option<String> {
    let line = log
        .lines()
        .map(str::trim)
        .find(|line| line.to_ascii_lowercase().contains("error"))
        .or_else(|| log.lines().map(str::trim).find(|line| !line.is_empty()))?;
    let line = match line.split_once(':') {
        Some(("1", rest)) if rest.starts_with(|c: char| c.is_ascii_digit()) => {
            let digits = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            let (number, rest) = rest.split_at(digits);
            format!("line {number}{rest}")
        }
        Some(("0" | "2", rest)) => match rest.split_once(": ") {
            Some((_, message)) => format!("host wrapper: {message}"),
            None => line.to_string(),
        },
        _ => line.to_string(),
    };
    let mut line: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.len() > MAX_DRIVER_LOG_BYTES {
        let mut end = MAX_DRIVER_LOG_BYTES;
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        line.truncate(end);
        line.push_str("...");
    }
    Some(line)
}

/// Per-window effect state: the clock behind `u_time` and `u_delta`, and a
/// chained definition's offscreen stage outputs. Time is sampled only when
/// the content changes, so time alone never schedules a redraw under
/// damage-driven invalidation.
pub struct ShaderInstance {
    epoch: Instant,
    last_update: Option<Instant>,
    commit: Option<CommitCounter>,
    time: f32,
    delta: f32,
    updates: u64,
    /// Outputs of every stage but the last, each sized to the capture.
    targets: Vec<GlesTexture>,
    /// Content identity the targets were last rendered for; `None` until a
    /// chain has rendered completely.
    chain_version: Option<u64>,
}

impl ShaderInstance {
    pub fn new() -> Self {
        Self::with_epoch(Instant::now())
    }

    /// An instance whose `u_time` counts from `epoch`, so effects sharing one
    /// clock (an output's live frame and its captures) agree on the time.
    pub fn with_epoch(epoch: Instant) -> Self {
        Self {
            epoch,
            last_update: None,
            commit: None,
            time: 0.0,
            delta: 0.0,
            updates: 0,
            targets: Vec::new(),
            chain_version: None,
        }
    }

    /// `(u_time, u_delta)` for this update: seconds since the instance
    /// started, modulo 4096, and seconds since the previous update clamped
    /// to `0..=0.1`, zero on the first.
    pub fn sample(&mut self, commit: CommitCounter) -> (f32, f32) {
        if self.commit != Some(commit) {
            let now = Instant::now();
            self.time = now.duration_since(self.epoch).as_secs_f32() % 4096.0;
            self.delta = self
                .last_update
                .map(|last| now.duration_since(last).as_secs_f32().clamp(0.0, 0.1))
                .unwrap_or(0.0);
            self.last_update = Some(now);
            self.commit = Some(commit);
            self.updates += 1;
        }
        (self.time, self.delta)
    }

    /// The last sampled `(u_time, u_delta)`, shared by a chain's final stage.
    pub fn timing(&self) -> (f32, f32) {
        (self.time, self.delta)
    }

    /// Content updates this instance has drawn.
    pub fn updates(&self) -> u64 {
        self.updates
    }

    pub fn chain_version(&self) -> Option<u64> {
        self.chain_version
    }

    pub fn targets(&self) -> &[GlesTexture] {
        &self.targets
    }

    /// Drop only rebuildable stage targets; keep animation epoch and clocks.
    pub(crate) fn trim_targets(&mut self) -> u64 {
        let bytes = self.target_bytes();
        self.targets = Vec::new();
        self.chain_version = None;
        bytes
    }

    /// RGBA payload of the stage targets.
    pub fn target_bytes(&self) -> u64 {
        self.targets.iter().fold(0, |total, target| {
            let size = target.size();
            total.saturating_add(capture_payload_bytes(size.w, size.h, 1))
        })
    }
}

/// A stage's texture source, resolved against the backdrop and the chain's
/// stage outputs. `"get:name"` reads the output of the stage that saved it.
fn stage_texture(
    which: &StageTexture,
    stages: &[crate::config::ShaderStage],
    targets: &[GlesTexture],
    backdrop: &GlesTexture,
) -> Option<GlesTexture> {
    match which {
        StageTexture::Backdrop => Some(backdrop.clone()),
        StageTexture::Saved(name) => stages
            .iter()
            .position(|stage| stage.save.as_deref() == Some(name.as_str()))
            .and_then(|index| targets.get(index))
            .cloned(),
    }
}

/// Stage `index`'s positional input: its `source`, else the previous stage's
/// output, else (for the first stage) the backdrop.
pub fn stage_input(
    index: usize,
    stages: &[crate::config::ShaderStage],
    targets: &[GlesTexture],
    backdrop: &GlesTexture,
) -> Option<GlesTexture> {
    match stages.get(index)?.input.as_ref() {
        Some(which) => stage_texture(which, stages, targets, backdrop),
        None if index == 0 => Some(backdrop.clone()),
        None => targets.get(index - 1).cloned(),
    }
}

/// The extra textures a compiled program binds, in its declared order.
pub fn stage_textures(
    program: &ShaderProgram,
    stages: &[crate::config::ShaderStage],
    targets: &[GlesTexture],
    backdrop: &GlesTexture,
) -> Option<Vec<GlesTexture>> {
    program
        .textures
        .iter()
        .map(|(_, which)| stage_texture(which, stages, targets, backdrop))
        .collect()
}

/// Hashes which textures a stage reads, so rewiring `source` or
/// `textures { }` without touching the file still counts as a change.
pub fn hash_stage_bindings(
    hash: &mut impl Hasher,
    stage: &crate::config::ShaderStage,
    program: &ShaderProgram,
) {
    stage.input.hash(hash);
    program.textures.hash(hash);
}

/// The last stage's content identity: what feeds it (the capture or the
/// chain's version) plus which textures it reads.
pub fn stage_content_version(
    base: u64,
    stage: &crate::config::ShaderStage,
    program: &ShaderProgram,
) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    base.hash(&mut hash);
    hash_stage_bindings(&mut hash, stage, program);
    hash.finish()
}

/// `base` extended with a layer mask's content version and threshold, so a
/// changed mask redraws the effect.
pub fn with_mask_version(base: u64, mask: Option<(usize, f32)>) -> u64 {
    let Some((version, threshold)) = mask else {
        return base;
    };
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    base.hash(&mut hash);
    version.hash(&mut hash);
    threshold.to_bits().hash(&mut hash);
    hash.finish()
}

/// What a chain pass produced for the panel and the frame pump.
#[derive(Default)]
pub struct ChainOutcome {
    pub failures: Vec<String>,
    pub deferred: bool,
}

/// Renders every stage of a chained definition but the last into the
/// instance's offscreen targets, in written order, when anything feeding
/// them changed. Offscreen work must happen before the visible bind, so the
/// callers run this with the backdrop captures.
#[allow(clippy::too_many_arguments)]
pub fn run_chain(
    renderer: &mut GlesRenderer,
    programs: &mut CustomShaderPrograms,
    instance: &mut ShaderInstance,
    name: &str,
    definition: &crate::config::ShaderDefinition,
    backdrop: &GlesTexture,
    (capture_id, capture_version): (&Id, usize),
    compile_budget: &mut usize,
) -> ChainOutcome {
    use smithay::backend::{
        allocator::Fourcc,
        renderer::{damage::OutputDamageTracker, Bind, Offscreen},
    };
    let mut outcome = ChainOutcome::default();
    let stages = &definition.stages;
    let count = stages.len();
    if count < 2 {
        return outcome;
    }
    let mut chain = Vec::with_capacity(count - 1);
    for (index, stage) in stages[..count - 1].iter().enumerate() {
        let lookup = programs.lookup(renderer, name, index, count, stage, compile_budget);
        outcome.deferred |= lookup.deferred;
        outcome.failures.extend(lookup.failure);
        match lookup.program {
            Some(program) => chain.push(program),
            None => {
                instance.chain_version = None;
                return outcome;
            }
        }
    }
    let size = backdrop.size();
    // A capture's version restarts in every new capture, so its identity
    // is part of the key too.
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    capture_id.hash(&mut hash);
    capture_version.hash(&mut hash);
    (size.w, size.h).hash(&mut hash);
    for (stage, program) in stages.iter().zip(&chain) {
        program.generation.hash(&mut hash);
        hash_stage_bindings(&mut hash, stage, program);
        for (param, value) in program.params.iter() {
            param.hash(&mut hash);
            value.hash_bits(&mut hash);
        }
    }
    let version = hash.finish();
    if instance.chain_version == Some(version) {
        return outcome;
    }
    instance.chain_version = None;
    if instance.targets.len() != count - 1
        || instance.targets.iter().any(|target| target.size() != size)
    {
        instance.targets.clear();
        for _ in 1..count {
            match renderer.create_buffer(Fourcc::Argb8888, size) {
                Ok(target) => instance.targets.push(target),
                Err(err) => {
                    tracing::warn!(%err, "Failed to allocate a custom shader stage texture");
                    instance.targets.clear();
                    return outcome;
                }
            }
        }
    }
    let timing = instance.sample(CommitCounter::from(version as usize));
    let geometry = Rectangle::from_size((size.w, size.h).into());
    for (index, program) in chain.into_iter().enumerate() {
        let inputs = stage_input(index, stages, &instance.targets, backdrop).zip(stage_textures(
            &program,
            stages,
            &instance.targets,
            backdrop,
        ));
        let Some((input, textures)) = inputs else {
            return outcome;
        };
        // Intermediate stages are never clipped or faded; the last stage
        // applies the window's rounding and opacity once.
        let element = CustomShaderElement::new(
            Id::new(),
            CommitCounter::default(),
            input,
            geometry,
            program,
            [0.0; 4],
            2.0,
            0.0,
            1.0,
            timing,
        )
        .with_textures(textures);
        let rendered = renderer
            .bind(&mut instance.targets[index])
            .map_err(|err| err.to_string())
            .and_then(|mut target| {
                OutputDamageTracker::new((size.w, size.h), 1.0, Transform::Normal)
                    .render_output(renderer, &mut target, 0, &[element], [0.0; 4])
                    .map(|_| ())
                    .map_err(|err| format!("{err:?}"))
            });
        if let Err(err) = rendered {
            outcome.failures.push(format!(
                "{} could not render ({err}); drawing without it",
                stage_label(name, index, count)
            ));
            return outcome;
        }
    }
    instance.chain_version = Some(version);
    outcome
}

/// Everything that changes a custom effect's pixels, except time.
/// `content_version` is the capture version, or a chain's version.
#[allow(clippy::too_many_arguments)]
pub fn custom_shader_commit(
    content_version: u64,
    generation: u64,
    size: (i32, i32),
    params: &[(String, ShaderParam)],
    corner_radii: [f32; 4],
    rounding_power: f32,
    antialias: f32,
    opacity: f32,
) -> CommitCounter {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    content_version.hash(&mut hash);
    generation.hash(&mut hash);
    size.hash(&mut hash);
    for (name, value) in params {
        name.hash(&mut hash);
        value.hash_bits(&mut hash);
    }
    for radius in corner_radii {
        radius.to_bits().hash(&mut hash);
    }
    rounding_power.to_bits().hash(&mut hash);
    antialias.to_bits().hash(&mut hash);
    opacity.to_bits().hash(&mut hash);
    CommitCounter::from(hash.finish() as usize)
}

/// One stage of a window's custom effect. The last stage draws in the glass
/// layer's z-slot directly behind the window's own surfaces; earlier stages
/// draw the same element into offscreen targets.
pub struct CustomShaderElement {
    id: Id,
    commit: CommitCounter,
    texture: GlesTexture,
    geometry: Rectangle<i32, Physical>,
    program: ShaderProgram,
    corner_radii: [f32; 4],
    rounding_power: f32,
    antialias: f32,
    opacity: f32,
    time: f32,
    delta: f32,
    /// Bound to texture units 1.. in the program's `textures` order.
    textures: Vec<GlesTexture>,
    /// A layer's composed alpha and `ignore_alpha` threshold. Pixels whose
    /// layer alpha is below the threshold draw nothing.
    alpha_mask: Option<(GlesTexture, f32)>,
}

impl CustomShaderElement {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: Id,
        commit: CommitCounter,
        texture: GlesTexture,
        geometry: Rectangle<i32, Physical>,
        program: ShaderProgram,
        corner_radii: [f32; 4],
        rounding_power: f32,
        antialias: f32,
        opacity: f32,
        (time, delta): (f32, f32),
    ) -> Self {
        Self {
            id,
            commit,
            texture,
            geometry,
            program,
            corner_radii,
            rounding_power,
            antialias,
            opacity,
            time,
            delta,
            textures: Vec::new(),
            alpha_mask: None,
        }
    }

    pub fn with_textures(mut self, textures: Vec<GlesTexture>) -> Self {
        self.textures = textures;
        self
    }

    pub fn with_alpha_mask(mut self, mask: GlesTexture, threshold: f32) -> Self {
        self.alpha_mask = Some((mask, threshold.clamp(0.0, 1.0)));
        self
    }

    fn uniforms(&self) -> Vec<Uniform<'_>> {
        let size = self.texture.size();
        let (texture_w, texture_h) = (size.w.max(1) as f32, size.h.max(1) as f32);
        let mut uniforms = Vec::with_capacity(
            CONTRACT_UNIFORMS.len() + self.program.params.len() + self.program.textures.len(),
        );
        uniforms.extend([
            Uniform::new(
                "u_size",
                [
                    self.geometry.size.w.max(1) as f32,
                    self.geometry.size.h.max(1) as f32,
                ],
            ),
            Uniform::new("u_texture_size", [texture_w, texture_h]),
            Uniform::new("u_content_rect", [0.0, 0.0, texture_w, texture_h]),
            Uniform::new("u_texel", [1.0 / texture_w, 1.0 / texture_h]),
            Uniform::new("u_time", self.time),
            Uniform::new("u_delta", self.delta),
            Uniform::new("u_corner_radii", self.corner_radii),
            Uniform::new("u_rounding_power", self.rounding_power),
            Uniform::new("u_antialias", self.antialias),
        ]);
        uniforms.extend(
            self.program
                .params
                .iter()
                .map(|(name, value)| Uniform::new(name.as_str(), value.uniform_value())),
        );
        uniforms.extend(
            self.program
                .textures
                .iter()
                .enumerate()
                .map(|(unit, (name, _))| Uniform::new(name.as_str(), unit as i32 + 1)),
        );
        uniforms.push(Uniform::new("u_alpha_mask", ALPHA_MASK_UNIT as i32));
        uniforms.push(Uniform::new(
            "u_ignore_alpha",
            self.alpha_mask
                .as_ref()
                .map_or(-1.0, |(_, threshold)| *threshold),
        ));
        uniforms
    }

    fn bind_textures(&self, frame: &mut GlesFrame<'_, '_>, bind: bool) -> Result<(), GlesError> {
        if self.textures.is_empty() && self.alpha_mask.is_none() {
            return Ok(());
        }
        let units = self
            .textures
            .iter()
            .enumerate()
            .map(|(index, texture)| (index + 1, texture))
            .chain(
                self.alpha_mask
                    .as_ref()
                    .map(|(mask, _)| (ALPHA_MASK_UNIT, mask)),
            );
        frame.with_context(|gl| {
            for (unit, texture) in units {
                // SAFETY: plain texture-unit state on the frame's current
                // context, restored to unit 0 for Smithay's own draws.
                unsafe {
                    gl.ActiveTexture(ffi::TEXTURE0 + unit as u32);
                    gl.BindTexture(ffi::TEXTURE_2D, if bind { texture.tex_id() } else { 0 });
                    if bind {
                        // Smithay only sets sampling state on the unit-0
                        // texture it draws; a target read solely through an
                        // extra unit would keep GL's mipmapped default and
                        // sample as an incomplete (black) texture.
                        let linear = ffi::LINEAR as i32;
                        let clamp = ffi::CLAMP_TO_EDGE as i32;
                        gl.TexParameteri(ffi::TEXTURE_2D, ffi::TEXTURE_MIN_FILTER, linear);
                        gl.TexParameteri(ffi::TEXTURE_2D, ffi::TEXTURE_MAG_FILTER, linear);
                        gl.TexParameteri(ffi::TEXTURE_2D, ffi::TEXTURE_WRAP_S, clamp);
                        gl.TexParameteri(ffi::TEXTURE_2D, ffi::TEXTURE_WRAP_T, clamp);
                    }
                }
            }
            // SAFETY: as above.
            unsafe { gl.ActiveTexture(ffi::TEXTURE0) };
        })
    }
}

impl Element for CustomShaderElement {
    fn id(&self) -> &Id {
        &self.id
    }

    fn current_commit(&self) -> CommitCounter {
        self.commit
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size(self.texture.size().to_f64())
    }

    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.geometry
    }

    fn alpha(&self) -> f32 {
        self.opacity
    }

    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

impl RenderElement<GlesRenderer> for CustomShaderElement {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
        _cache: Option<&UserDataMap>,
    ) -> Result<(), GlesError> {
        self.bind_textures(frame, true)?;
        let result = frame.render_texture_from_to(
            &self.texture,
            src,
            dst,
            damage,
            opaque_regions,
            Transform::Normal,
            self.alpha(),
            Some(&self.program.program),
            &self.uniforms(),
        );
        self.bind_textures(frame, false)?;
        result
    }
}

#[cfg(test)]
/// A headless renderer on Mesa's software EGL device. Tests that need
/// one skip where it's missing, so they prove a real GLSL ES compile and
/// draw where they run, without making a bare CI image fail.
pub(crate) fn software_renderer() -> Option<GlesRenderer> {
    use smithay::backend::egl::{EGLContext, EGLDevice, EGLDisplay};
    let device = EGLDevice::enumerate()
        .ok()?
        .find(|device| device.is_software())?;
    // SAFETY: the display owns the device handle for the renderer's life.
    let display = unsafe { EGLDisplay::new(device) }.ok()?;
    let context = EGLContext::new(&display).ok()?;
    // SAFETY: the context is fresh and used only by this renderer.
    unsafe { GlesRenderer::new(context) }.ok()
}

#[cfg(test)]
mod tests;
