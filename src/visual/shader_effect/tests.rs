use super::*;

const PASSTHROUGH: &str = "vec4 tide_effect(vec2 uv) {\n    return texture2D(tex, uv);\n}\n";

#[test]
fn trimming_stage_targets_preserves_shader_time_and_forces_rebuild() {
    let mut instance = ShaderInstance::new();
    instance.sample(CommitCounter::from(1usize));
    let epoch = instance.epoch;
    let timing = instance.timing();
    let updates = instance.updates();
    instance.chain_version = Some(7);
    assert_eq!(instance.trim_targets(), 0);
    assert_eq!(instance.epoch, epoch);
    assert_eq!(instance.timing(), timing);
    assert_eq!(instance.updates(), updates);
    assert_eq!(instance.chain_version(), None);
}

#[test]
fn passthrough_satisfies_the_contract() {
    assert_eq!(validate_fragment_contract(PASSTHROUGH), Ok(()));
}

#[test]
fn helpers_structs_and_contract_uniforms_are_allowed() {
    let source = "\
struct Wave { float height; };
const float PI = 3.14159;
float ripple(vec2 p, float t) { return sin(length(p) * 10.0 - t) * 0.01; }
// a comment mentioning main and uniform is fine
/* so is gl_FragColor in a block comment */
vec4 tide_effect(vec2 uv) {
Wave wave;
float shift = ripple(uv * u_size, u_time), other = 1.0;
return texture2D(tex, uv + vec2(shift)) * other;
}
";
    assert_eq!(validate_fragment_contract(source), Ok(()));
}

#[test]
fn host_owned_directives_are_rejected() {
    for directive in [
        "#version 100",
        "#extension GL_OES_standard_derivatives : enable",
        "#include \"x\"",
        "#line 4",
        "#pragma optimize(off)",
    ] {
        let source = format!("{directive}\n{PASSTHROUGH}");
        assert!(validate_fragment_contract(&source).is_err(), "{directive}");
    }
    let source = format!("#define X 1\n#ifdef X\n#endif\n{PASSTHROUGH}");
    assert_eq!(validate_fragment_contract(&source), Ok(()));
    let source = format!("#define CAT(a, b) a ## b\n{PASSTHROUGH}");
    assert!(validate_fragment_contract(&source).is_err());
}

#[test]
fn host_owned_identifiers_and_declarations_are_rejected() {
    for bad in [
        "void main() {}\n",
        "uniform float strength;\n",
        "precision mediump float;\n",
        "varying vec2 v_other;\n",
        "float alpha = 1.0;\n",
        "float u_time = 1.0;\n",
        "float x, u_extra;\n",
        "float f(vec2 p, float u_param) { return 1.0; }\n",
        "vec4 tint_it() { return vec4(tint); }\n",
        "void f() { gl_FragColor = vec4(1.0); }\n",
        "float tide_helper() { return 1.0; }\n",
        "struct u_bad { float a; };\n",
        "sampler2D tex;\n",
    ] {
        let source = format!("{bad}{PASSTHROUGH}");
        assert!(validate_fragment_contract(&source).is_err(), "{bad}");
    }
}

#[test]
fn entry_point_must_be_defined_exactly_once_with_the_fixed_signature() {
    assert!(validate_fragment_contract("float f() { return 1.0; }\n").is_err());
    assert!(
        validate_fragment_contract("vec3 tide_effect(vec2 uv) { return vec3(0.0); }\n").is_err()
    );
    assert!(
        validate_fragment_contract("vec4 tide_effect(vec3 uv) { return vec4(0.0); }\n").is_err()
    );
    assert!(validate_fragment_contract(&format!("{PASSTHROUGH}{PASSTHROUGH}")).is_err());
    let prototype = format!("vec4 tide_effect(vec2 uv);\n{PASSTHROUGH}");
    assert_eq!(validate_fragment_contract(&prototype), Ok(()));
}

#[test]
fn nul_non_ascii_oversize_and_open_comments_are_rejected() {
    assert!(validate_fragment_contract(&format!("{PASSTHROUGH}\0")).is_err());
    assert!(validate_fragment_contract(&format!("float café = 1.0;\n{PASSTHROUGH}")).is_err());
    assert_eq!(
        validate_fragment_contract(&format!("// café\n{PASSTHROUGH}")),
        Ok(())
    );
    assert!(validate_fragment_contract(&format!("{PASSTHROUGH}/* open")).is_err());
    let huge = format!("{PASSTHROUGH}{}", " ".repeat(MAX_SOURCE_BYTES));
    assert!(validate_fragment_contract(&huge).is_err());
}

#[test]
fn wrapper_keeps_smithay_markers_line_mapping_and_declares_params() {
    let params = vec![
        ("strength".to_string(), ShaderParam::Float(0.25)),
        ("tint_color".to_string(), ShaderParam::Vec4([1.0; 4])),
    ];
    let source = format!("// //_DEFINES_ in a user comment\n{PASSTHROUGH}");
    let textures = vec![("mask".to_string(), StageTexture::Backdrop)];
    let wrapped = wrap_texture_fragment(&source, &params, &textures);
    assert!(wrapped.contains("uniform sampler2D mask;"));
    assert!(wrapped.starts_with("#version 100\n"));
    assert_eq!(wrapped.matches("//_DEFINES_").count(), 1);
    assert!(wrapped.contains("uniform sampler2D tex;"));
    assert!(wrapped.contains("uniform float alpha;"));
    for (name, ty) in CONTRACT_UNIFORMS {
        assert!(wrapped.contains(&format!("uniform {ty} {name};")));
    }
    assert!(wrapped.contains("uniform float strength;"));
    assert!(wrapped.contains("uniform vec4 tint_color;"));
    let user_start = wrapped.find("#line 1 1\n").expect("user line mapping");
    let epilogue = wrapped.find("#line 1 2\n").expect("epilogue line mapping");
    assert!(user_start < epilogue);
    assert!(wrapped[user_start..epilogue].contains("return texture2D(tex, uv);"));
    assert!(wrapped[epilogue..].contains("tide_effect(v_coords)"));
    assert!(wrapped[epilogue..].contains("gl_FragColor = color;"));
    // Comment stripping keeps user line numbers aligned.
    assert_eq!(
        wrapped[user_start..epilogue].lines().count(),
        source.lines().count() + 1
    );
}

#[test]
fn param_names_cannot_shadow_host_or_glsl_names() {
    assert!(valid_param_name("strength"));
    assert!(valid_param_name("_scale2"));
    for bad in [
        "", "2x", "u_time", "gl_x", "tide_x", "tex", "alpha", "size", "main", "float", "vec4",
        "for", "a__b", "has-dash",
    ] {
        assert!(!valid_param_name(bad), "{bad}");
    }
    assert!(!valid_param_name(&"x".repeat(MAX_NAME_BYTES + 1)));
}

#[test]
fn file_reads_require_a_bounded_regular_frag_file() {
    let dir = std::env::temp_dir().join(format!("tidewm-shader-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let good = dir.join("pass.frag");
    fs::write(&good, PASSTHROUGH).unwrap();
    assert_eq!(read_fragment_file(&good).as_deref(), Ok(PASSTHROUGH));

    let wrong_extension = dir.join("pass.glsl");
    fs::write(&wrong_extension, PASSTHROUGH).unwrap();
    assert!(read_fragment_file(&wrong_extension).is_err());

    let directory = dir.join("dir.frag");
    fs::create_dir_all(&directory).unwrap();
    assert!(read_fragment_file(&directory).is_err());

    let fifo = dir.join("pipe.frag");
    let fifo_path = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: a valid NUL-terminated path and plain permission bits.
    assert_eq!(unsafe { libc::mkfifo(fifo_path.as_ptr(), 0o600) }, 0);
    assert!(read_fragment_file(&fifo).is_err());

    let oversized = dir.join("big.frag");
    fs::write(&oversized, vec![b' '; MAX_SOURCE_BYTES + 1]).unwrap();
    assert!(read_fragment_file(&oversized).is_err());

    let not_utf8 = dir.join("bytes.frag");
    fs::write(&not_utf8, [0xff, 0xfe]).unwrap();
    assert!(read_fragment_file(&not_utf8).is_err());

    assert!(read_fragment_file(&dir.join("missing.frag")).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn capture_payload_rounds_each_axis_up_and_saturates() {
    assert_eq!(capture_payload_bytes(1920, 1080, 1), 1920 * 1080 * 4);
    assert_eq!(capture_payload_bytes(1921, 1081, 2), 961 * 541 * 4);
    assert_eq!(capture_payload_bytes(3, 3, 4), 4);
    assert_eq!(capture_payload_bytes(-5, 10, 1), 0);
    assert_eq!(
        capture_payload_bytes(i32::MAX, i32::MAX, 1),
        (i32::MAX as u64).pow(2) * 4
    );
    // Two native 4K captures already use most of the aggregate budget.
    assert!(2 * capture_payload_bytes(3840, 2160, 1) < MAX_PAYLOAD_BYTES);
    assert!(3 * capture_payload_bytes(3840, 2160, 1) > MAX_PAYLOAD_BYTES);
}

#[test]
fn driver_logs_are_summarized_onto_the_users_file() {
    assert_eq!(
        summarize_driver_log("1:2(12): error: `return' with wrong type float\n1:3: warning: x")
            .as_deref(),
        Some("line 2(12): error: `return' with wrong type float")
    );
    assert_eq!(
        summarize_driver_log("0:40(1): error: something in the prelude").as_deref(),
        Some("host wrapper: error: something in the prelude")
    );
    assert_eq!(
        summarize_driver_log("some vendor text\nERROR: 1(2) : bad").as_deref(),
        Some("ERROR: 1(2) : bad")
    );
    assert_eq!(summarize_driver_log("  \n"), None);
    let long = format!("1:1(1): error: {}", "é".repeat(400));
    let summary = summarize_driver_log(&long).unwrap();
    assert!(summary.len() <= MAX_DRIVER_LOG_BYTES + 3 && summary.ends_with("..."));
}

#[test]
fn commit_tracks_content_but_not_time() {
    let params = [("strength".to_string(), ShaderParam::Float(0.5))];
    let commit = |version, generation, params: &[(String, ShaderParam)], opacity| {
        custom_shader_commit(
            version,
            generation,
            (100, 80),
            params,
            [4.0; 4],
            2.0,
            1.0,
            opacity,
        )
    };
    let baseline = commit(3, 7, &params, 1.0);
    assert_eq!(baseline, commit(3, 7, &params, 1.0));
    assert_ne!(baseline, commit(4, 7, &params, 1.0));
    assert_ne!(baseline, commit(3, 8, &params, 1.0));
    assert_ne!(baseline, commit(3, 7, &params, 0.5));
    let changed = [("strength".to_string(), ShaderParam::Float(0.75))];
    assert_ne!(baseline, commit(3, 7, &changed, 1.0));
}

#[test]
fn instance_clock_advances_only_on_a_new_commit() {
    let mut instance = ShaderInstance::new();
    let first = CommitCounter::from(1usize);
    let (time, delta) = instance.sample(first);
    assert_eq!(delta, 0.0);
    std::thread::sleep(std::time::Duration::from_millis(5));
    assert_eq!(instance.sample(first), (time, delta));
    let (later, delta) = instance.sample(CommitCounter::from(2usize));
    assert!(later > time);
    assert!(delta > 0.0 && delta <= 0.1);
}

#[test]
fn source_identity_adopts_an_equal_reloaded_source() {
    let original: Arc<str> = Arc::from("vec4 a;");
    let reloaded: Arc<str> = Arc::from("vec4 a;");
    let mut cached = Some(original.clone());
    assert!(same_source(&mut cached, &original));
    assert!(same_source(&mut cached, &reloaded));
    assert!(Arc::ptr_eq(cached.as_ref().unwrap(), &reloaded));
    assert!(!same_source(&mut cached, &Arc::from("vec4 b;")));
    assert!(!same_source(&mut None, &original));
}

fn stage(
    user_source: &str,
    params: &[(String, ShaderParam)],
    textures: &[(String, StageTexture)],
    input: Option<StageTexture>,
    save: Option<&str>,
) -> crate::config::ShaderStage {
    validate_fragment_contract(user_source).expect("fixture passes the contract");
    crate::config::ShaderStage {
        reads_clock: false,
        file: String::new(),
        path: Default::default(),
        params: params.to_vec().into(),
        input,
        save: save.map(str::to_string),
        textures: textures.to_vec().into(),
        source: Some(Arc::from(wrap_texture_fragment(
            user_source,
            params,
            textures,
        ))),
    }
}

fn compile(
    renderer: &mut GlesRenderer,
    programs: &mut CustomShaderPrograms,
    name: &str,
    user_source: &str,
    params: &[(String, ShaderParam)],
) -> ProgramLookup {
    let stage = stage(user_source, params, &[], None, None);
    programs.lookup(renderer, name, 0, 1, &stage, &mut 1)
}

const SIZE: i32 = 8;

/// RGBA with red rising left to right and green top to bottom, so any
/// flip or transpose shows up in the readback.
fn gradient() -> Vec<u8> {
    (0..SIZE)
        .flat_map(|y| (0..SIZE).flat_map(move |x| [x as u8 * 32, y as u8 * 32, 128, 255]))
        .collect()
}

fn render(
    renderer: &mut GlesRenderer,
    program: ShaderProgram,
    opacity: f32,
    corner_radii: [f32; 4],
) -> Vec<u8> {
    let input = import_gradient(renderer);
    render_texture(renderer, input, Vec::new(), program, opacity, corner_radii)
}

fn render_texture(
    renderer: &mut GlesRenderer,
    input: GlesTexture,
    textures: Vec<GlesTexture>,
    program: ShaderProgram,
    opacity: f32,
    corner_radii: [f32; 4],
) -> Vec<u8> {
    let element = CustomShaderElement::new(
        Id::new(),
        CommitCounter::default(),
        input,
        Rectangle::from_size((SIZE, SIZE).into()),
        program,
        corner_radii,
        2.0,
        0.5,
        opacity,
        (0.0, 0.0),
    )
    .with_textures(textures);
    draw_element(renderer, element)
}

/// Draws one element into a fresh `SIZE`-square target and reads it back.
fn draw_element(renderer: &mut GlesRenderer, element: CustomShaderElement) -> Vec<u8> {
    use smithay::backend::{
        allocator::Fourcc,
        renderer::{damage::OutputDamageTracker, Bind, ExportMem, Offscreen},
    };
    let size = smithay::utils::Size::<i32, Buffer>::from((SIZE, SIZE));
    let mut output: GlesTexture = renderer
        .create_buffer(Fourcc::Abgr8888, size)
        .expect("allocate target");
    let mut target = renderer.bind(&mut output).expect("bind target");
    OutputDamageTracker::new((SIZE, SIZE), 1.0, Transform::Normal)
        .render_output(renderer, &mut target, 0, &[element], [0.0, 0.0, 0.0, 0.0])
        .expect("draw");
    let mapping = renderer
        .copy_framebuffer(&target, Rectangle::from_size(size), Fourcc::Abgr8888)
        .expect("read back");
    drop(target);
    renderer
        .map_texture(&mapping)
        .expect("map readback")
        .to_vec()
}

fn pixel(image: &[u8], x: i32, y: i32) -> [u8; 4] {
    let index = ((y * SIZE + x) * 4) as usize;
    image[index..index + 4].try_into().unwrap()
}

#[test]
fn passthrough_draws_the_input_unchanged_and_upright() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let mut programs = CustomShaderPrograms::default();
    let lookup = compile(&mut renderer, &mut programs, "pass", PASSTHROUGH, &[]);
    assert!(lookup.failure.is_none());
    let image = render(
        &mut renderer,
        lookup.program.expect("compiled"),
        1.0,
        [0.0; 4],
    );
    assert_eq!(image, gradient());

    let uv = "vec4 tide_effect(vec2 uv) {\n    return vec4(uv, 0.0, 1.0);\n}\n";
    let lookup = compile(&mut renderer, &mut programs, "uv", uv, &[]);
    let image = render(
        &mut renderer,
        lookup.program.expect("compiled"),
        1.0,
        [0.0; 4],
    );
    // uv (0, 0) is the top-left of the captured input.
    assert!(pixel(&image, 0, 0)[0] < 32 && pixel(&image, 0, 0)[1] < 32);
    assert!(pixel(&image, SIZE - 1, 0)[0] > 220 && pixel(&image, SIZE - 1, 0)[1] < 32);
    assert!(pixel(&image, 0, SIZE - 1)[1] > 220);
}

#[test]
fn host_applies_params_opacity_premultiplication_and_rounding() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let mut programs = CustomShaderPrograms::default();
    let source =
        "vec4 tide_effect(vec2 uv) {\n    return vec4(tint_color.rgb * 4.0, tint_color.a);\n}\n";
    let params = [(
        "tint_color".to_string(),
        ShaderParam::Vec4([0.5, 0.25, 0.0, 0.5]),
    )];
    let program = compile(&mut renderer, &mut programs, "tint", source, &params)
        .program
        .expect("compiled");

    // RGB is bounded by alpha, then opacity scales the whole premultiplied color.
    let image = render(&mut renderer, program.clone(), 1.0, [0.0; 4]);
    assert_eq!(pixel(&image, 4, 4), [128, 128, 0, 128]);
    let image = render(&mut renderer, program.clone(), 0.5, [0.0; 4]);
    let faded = pixel(&image, 4, 4);
    assert!(faded
        .iter()
        .zip([64, 64, 0, 64])
        .all(|(got, want)| got.abs_diff(want) <= 1));

    // Rounding clips even though the shader never reads the radii.
    let image = render(&mut renderer, program, 1.0, [4.0; 4]);
    assert_eq!(pixel(&image, 0, 0)[3], 0);
    assert_eq!(pixel(&image, 4, 4)[3], 128);
}

#[test]
fn compile_failures_are_reported_once_and_keep_the_last_good_program() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let mut programs = CustomShaderPrograms::default();
    // Passes the token contract, fails GLSL type checking.
    let broken = "vec4 tide_effect(vec2 uv) {\n    return 1.0;\n}\n";
    let first = compile(&mut renderer, &mut programs, "fx", broken, &[]);
    assert!(first.program.is_none());
    let message = first.failure.expect("first failure is reported");
    assert!(message.contains("without it"), "{message}");
    // Mesa names the user's own line and column, not wrapper-relative ones.
    assert!(message.contains(": line 2("), "{message}");
    assert!(message.contains("error"), "{message}");
    let again = compile(&mut renderer, &mut programs, "fx", broken, &[]);
    assert!(again.program.is_none() && again.failure.is_none());

    let good = compile(&mut renderer, &mut programs, "fx", PASSTHROUGH, &[]);
    let good_generation = good.program.expect("compiled").generation;
    let regressed = compile(&mut renderer, &mut programs, "fx", broken, &[]);
    assert_eq!(
        regressed.program.map(|program| program.generation),
        Some(good_generation)
    );
    assert!(regressed
        .failure
        .as_deref()
        .is_some_and(|message| message.contains("keeping the previous program")));

    // The budget defers a compile instead of stalling one frame on several.
    let pass = stage(PASSTHROUGH, &[], &[], None, None);
    let deferred = programs.lookup(&mut renderer, "other", 0, 1, &pass, &mut 0);
    assert!(deferred.deferred && deferred.program.is_none());
}

fn import_gradient(renderer: &mut GlesRenderer) -> GlesTexture {
    use smithay::backend::{allocator::Fourcc, renderer::ImportMem};
    renderer
        .import_memory(&gradient(), Fourcc::Abgr8888, (SIZE, SIZE).into(), false)
        .expect("import fixture")
}

const INVERT: &str =
    "vec4 tide_effect(vec2 uv) {\n    vec4 c = texture2D(tex, uv);\n    return vec4(c.a - c.rgb, c.a);\n}\n";

/// Runs a chained definition's offscreen stages, then draws its last
/// stage the way `glass_layer_elements` does.
fn render_chain(renderer: &mut GlesRenderer, stages: Vec<crate::config::ShaderStage>) -> Vec<u8> {
    let definition = crate::config::ShaderDefinition {
        scope: Default::default(),
        render_scale: 1,
        source: None,
        stages,
    };
    let backdrop = import_gradient(renderer);
    let mut programs = CustomShaderPrograms::default();
    let mut instance = ShaderInstance::new();
    let outcome = run_chain(
        renderer,
        &mut programs,
        &mut instance,
        "chain",
        &definition,
        &backdrop,
        (&Id::new(), 1),
        &mut 8,
    );
    assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
    assert!(instance.chain_version().is_some());
    let last = definition.stages.len() - 1;
    let program = programs
        .lookup(
            renderer,
            "chain",
            last,
            definition.stages.len(),
            &definition.stages[last],
            &mut 1,
        )
        .program
        .expect("last stage compiles");
    let input = stage_input(last, &definition.stages, instance.targets(), &backdrop)
        .expect("last stage input resolves");
    let textures = stage_textures(&program, &definition.stages, instance.targets(), &backdrop)
        .expect("last stage textures resolve");
    render_texture(renderer, input, textures, program, 1.0, [0.0; 4])
}

fn inverted(image: &[u8]) -> Vec<u8> {
    image
        .chunks(4)
        .flat_map(|px| [255 - px[0], 255 - px[1], 255 - px[2], px[3]])
        .collect()
}

#[test]
fn chains_pass_stage_outputs_forward_in_written_order_and_upright() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    // Two inversions through an offscreen target give the input back,
    // pixel for pixel, so the intermediate kept its orientation.
    let image = render_chain(
        &mut renderer,
        vec![
            stage(INVERT, &[], &[], None, None),
            stage(INVERT, &[], &[], None, None),
        ],
    );
    assert_eq!(image, gradient());
    let image = render_chain(
        &mut renderer,
        vec![
            stage(INVERT, &[], &[], None, None),
            stage(PASSTHROUGH, &[], &[], None, None),
        ],
    );
    assert_eq!(image, inverted(&gradient()));
}

#[test]
fn a_sourced_definition_reads_its_sources_output_as_the_backdrop() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let pick = "vec4 tide_effect(vec2 uv) {\n    return texture2D(other, uv);\n}\n";
    let mut definitions = std::collections::HashMap::from([
        (
            "inverse".to_string(),
            crate::config::ShaderDefinition {
                scope: Default::default(),
                render_scale: 1,
                source: None,
                stages: vec![stage(INVERT, &[], &[], None, None)],
            },
        ),
        (
            "picked".to_string(),
            crate::config::ShaderDefinition {
                scope: Default::default(),
                render_scale: 1,
                source: Some("inverse".to_string()),
                stages: vec![stage(
                    pick,
                    &[],
                    &[("other".to_string(), StageTexture::Backdrop)],
                    None,
                    None,
                )],
            },
        ),
    ]);
    let warnings = crate::config::expand_shader_sources(&mut definitions);
    assert!(warnings.is_empty(), "{warnings:?}");
    // Without the source, `backdrop` would be the gradient itself.
    let stages = definitions.remove("picked").expect("expanded").stages;
    assert_eq!(render_chain(&mut renderer, stages), inverted(&gradient()));
}

#[test]
fn shipped_example_shaders_pass_the_contract_and_compile() {
    let radius = [("radius".to_string(), ShaderParam::Float(2.0))];
    type Example = (
        &'static str,
        &'static str,
        Vec<(String, ShaderParam)>,
        Vec<(String, StageTexture)>,
    );
    let examples: [Example; 4] = [
        (
            "tint",
            include_str!("../../../share/shaders/tint.frag"),
            vec![
                ("strength".to_string(), ShaderParam::Float(0.3)),
                (
                    "tint_color".to_string(),
                    ShaderParam::Vec4([0.5, 0.8, 1.0, 1.0]),
                ),
            ],
            Vec::new(),
        ),
        (
            "blur-h",
            include_str!("../../../share/shaders/blur-h.frag"),
            radius.to_vec(),
            Vec::new(),
        ),
        (
            "blur-v",
            include_str!("../../../share/shaders/blur-v.frag"),
            radius.to_vec(),
            Vec::new(),
        ),
        (
            "edge-mix",
            include_str!("../../../share/shaders/edge-mix.frag"),
            vec![("margin".to_string(), ShaderParam::Float(0.1))],
            vec![("original".to_string(), StageTexture::Backdrop)],
        ),
    ];
    for (name, source, _, _) in &examples {
        assert_eq!(validate_fragment_contract(source), Ok(()), "{name}");
    }
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let mut programs = CustomShaderPrograms::default();
    for (name, source, params, textures) in &examples {
        let stage = stage(source, params, textures, None, None);
        let lookup = programs.lookup(&mut renderer, name, 0, 1, &stage, &mut 1);
        assert!(lookup.program.is_some(), "{name}: {:?}", lookup.failure);
    }
    // The documented two-pass blur keeps a flat input flat.
    let flat = "vec4 tide_effect(vec2 uv) {\n    return vec4(0.25, 0.5, 0.75, 1.0);\n}\n";
    let image = render_chain(
        &mut renderer,
        vec![
            stage(flat, &[], &[], None, None),
            stage(examples[1].1, &radius, &[], None, None),
            stage(examples[2].1, &radius, &[], None, None),
        ],
    );
    assert!(image
        .chunks(4)
        .all(|px| px[0].abs_diff(64) <= 1 && px[1].abs_diff(128) <= 1 && px[2].abs_diff(191) <= 1));
}

#[test]
fn rewiring_bindings_or_a_new_capture_counts_as_a_change() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let saved = |name: &str| StageTexture::Saved(name.to_string());
    let pick = "vec4 tide_effect(vec2 uv) {\n    return texture2D(other, uv);\n}\n";
    let definition =
        |binding: StageTexture, input: Option<StageTexture>| crate::config::ShaderDefinition {
            scope: Default::default(),
            render_scale: 1,
            source: None,
            stages: vec![
                stage(INVERT, &[], &[], None, Some("inverse")),
                stage(pick, &[], &[("other".to_string(), binding)], input, None),
            ],
        };
    let backdrop = import_gradient(&mut renderer);
    let mut programs = CustomShaderPrograms::default();
    let mut instance = ShaderInstance::new();
    let first_capture = Id::new();
    let mut version = |definition: &crate::config::ShaderDefinition, capture: &Id| {
        run_chain(
            &mut renderer,
            &mut programs,
            &mut instance,
            "rewire",
            definition,
            &backdrop,
            (capture, 1),
            &mut 8,
        );
        instance.chain_version().expect("chain rendered")
    };
    let original = definition(StageTexture::Backdrop, None);
    let baseline = version(&original, &first_capture);
    assert_eq!(baseline, version(&original, &first_capture));
    // A new capture restarts its version at the same number.
    assert_ne!(baseline, version(&original, &Id::new()));

    let chain_base = 7;
    let last = &original.stages[1];
    let lookup = programs.lookup(&mut renderer, "rewire", 1, 2, last, &mut 1);
    let program = lookup.program.expect("last stage compiles");
    let before = stage_content_version(chain_base, last, &program);
    // Same file and params, different wiring: the cached program adopts
    // the new binding sources and the content identity moves.
    let rewired = definition(saved("inverse"), Some(StageTexture::Backdrop));
    let last = &rewired.stages[1];
    let program = programs
        .lookup(&mut renderer, "rewire", 1, 2, last, &mut 0)
        .program
        .expect("no recompile needed");
    assert_eq!(program.textures.to_vec(), last.textures.to_vec());
    assert_ne!(before, stage_content_version(chain_base, last, &program));
}

#[test]
fn a_layer_alpha_mask_hides_the_effect_where_the_layer_is_transparent() {
    use smithay::backend::{
        allocator::Fourcc,
        renderer::{damage::OutputDamageTracker, Bind, Offscreen},
    };
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let mut programs = CustomShaderPrograms::default();
    let program = compile(&mut renderer, &mut programs, "mask", PASSTHROUGH, &[])
        .program
        .expect("compiled");
    let size = smithay::utils::Size::<i32, Buffer>::from((SIZE, SIZE));
    let mut mask = |alpha: f32| {
        let mut mask: GlesTexture = renderer
            .create_buffer(Fourcc::Argb8888, size)
            .expect("allocate mask");
        let mut target = renderer.bind(&mut mask).expect("bind mask");
        OutputDamageTracker::new((SIZE, SIZE), 1.0, Transform::Normal)
            .render_output(
                &mut renderer,
                &mut target,
                0,
                &Vec::<CustomShaderElement>::new(),
                [0.0, 0.0, 0.0, alpha],
            )
            .expect("clear mask");
        drop(target);
        mask
    };
    let (transparent, opaque) = (mask(0.0), mask(1.0));
    let masked = |renderer: &mut GlesRenderer, mask: GlesTexture| {
        let input = import_gradient(renderer);
        let element = CustomShaderElement::new(
            Id::new(),
            CommitCounter::default(),
            input,
            Rectangle::from_size((SIZE, SIZE).into()),
            program.clone(),
            [0.0; 4],
            2.0,
            0.5,
            1.0,
            (0.0, 0.0),
        )
        .with_alpha_mask(mask, 0.5);
        draw_element(renderer, element)
    };
    assert!(masked(&mut renderer, transparent)
        .chunks(4)
        .all(|px| px[3] == 0));
    assert_eq!(masked(&mut renderer, opaque), gradient());
}

#[test]
fn saved_outputs_and_extra_textures_bind_where_the_stage_asks() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let pick = |name: &str| {
        format!("vec4 tide_effect(vec2 uv) {{\n    return texture2D({name}, uv);\n}}\n")
    };
    let saved = |name: &str| StageTexture::Saved(name.to_string());
    let chain = |last: crate::config::ShaderStage| {
        vec![
            stage(INVERT, &[], &[], None, Some("inverse")),
            stage(
                PASSTHROUGH,
                &[],
                &[],
                Some(StageTexture::Backdrop),
                Some("copy"),
            ),
            last,
        ]
    };
    // An extra binding reads a saved output other than the previous one.
    let textures = [("inverse".to_string(), saved("inverse"))];
    let image = render_chain(
        &mut renderer,
        chain(stage(&pick("inverse"), &[], &textures, None, None)),
    );
    assert_eq!(image, inverted(&gradient()));
    // `tex` is the previous stage's output unless `source` says otherwise.
    let image = render_chain(
        &mut renderer,
        chain(stage(PASSTHROUGH, &[], &[], None, None)),
    );
    assert_eq!(image, gradient());
    let image = render_chain(
        &mut renderer,
        chain(stage(PASSTHROUGH, &[], &[], Some(saved("inverse")), None)),
    );
    assert_eq!(image, inverted(&gradient()));
    // Two extra units at once, mixed half and half.
    let textures = [
        ("inverse".to_string(), saved("inverse")),
        ("original".to_string(), StageTexture::Backdrop),
    ];
    let mix = "vec4 tide_effect(vec2 uv) {\n    return mix(texture2D(inverse, uv), texture2D(original, uv), 0.5);\n}\n";
    let image = render_chain(&mut renderer, chain(stage(mix, &[], &textures, None, None)));
    assert!(image
        .chunks(4)
        .all(|px| px[..3].iter().all(|channel| channel.abs_diff(128) <= 1) && px[3] == 255));
}
