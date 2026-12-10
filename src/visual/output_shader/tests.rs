//! The output pass on Mesa's software renderer: where it is available these
//! compile and draw for real, so they pin the orientation of the shaded
//! frame, that a static frame costs nothing and that a failure draws nothing.

use std::time::Instant;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            damage::OutputDamageTracker,
            element::{solid::SolidColorRenderElement, Element, Id, Kind},
            gles::GlesTexture,
            utils::CommitCounter,
            Bind, ExportMem, Offscreen,
        },
    },
    utils::{Buffer, Rectangle, Size, Transform},
};

use super::*;
use crate::config::{ShaderDefinition, ShaderStage};
use crate::shader_effect::{software_renderer, wrap_texture_fragment, ShaderParam};

const SIZE: i32 = 8;
const PASSTHROUGH: &str = "vec4 tide_effect(vec2 uv) {\n    return texture2D(tex, uv);\n}\n";
const GRAY: &str = "vec4 tide_effect(vec2 uv) {\n    vec4 c = texture2D(tex, uv);\n    float l = dot(c.rgb, vec3(0.299, 0.587, 0.114));\n    return vec4(vec3(l) * c.a, c.a);\n}\n";
const PULSE: &str =
    "vec4 tide_effect(vec2 uv) {\n    return texture2D(tex, uv) * (0.5 + 0.5 * sin(u_time));\n}\n";

fn definition(source: &str) -> ShaderDefinition {
    definition_with(source, &[])
}

/// A one-stage definition loaded the way the config loader loads a file, so
/// its clock flag is the real one.
fn definition_with(source: &str, params: &[(String, ShaderParam)]) -> ShaderDefinition {
    let mut stage = ShaderStage {
        file: String::new(),
        path: Default::default(),
        params: params.to_vec().into(),
        input: None,
        save: None,
        textures: Vec::new().into(),
        source: None,
        reads_clock: false,
    };
    stage.set_source(wrap_texture_fragment(source, params, &[]));
    ShaderDefinition {
        scope: Default::default(),
        render_scale: 2,
        source: None,
        stages: vec![stage],
    }
}

/// Red on the top half of the output and blue below it, so a flipped or
/// transposed pass shows in the readback.
fn scene(top: [f32; 4]) -> Vec<SolidColorRenderElement> {
    let solid = |y: i32, color: [f32; 4]| {
        SolidColorRenderElement::new(
            Id::new(),
            Rectangle::new((0, y).into(), (SIZE, SIZE / 2).into()),
            CommitCounter::default(),
            color,
            Kind::Unspecified,
        )
    };
    vec![solid(0, top), solid(SIZE / 2, [0.0, 0.0, 1.0, 1.0])]
}

fn run(
    pass: &mut OutputShaderPass,
    renderer: &mut smithay::backend::renderer::gles::GlesRenderer,
    programs: &mut CustomShaderPrograms,
    definition: &ShaderDefinition,
    scene: &[SolidColorRenderElement],
    animated: bool,
) -> PassOutput {
    pass.render(
        renderer,
        programs,
        "test",
        definition,
        scene,
        (SIZE, SIZE).into(),
        1.0,
        animated,
        &mut 4,
    )
}

fn read(
    renderer: &mut smithay::backend::renderer::gles::GlesRenderer,
    element: CustomShaderElement,
) -> Vec<u8> {
    let size = Size::<i32, Buffer>::from((SIZE, SIZE));
    let mut output: GlesTexture = renderer
        .create_buffer(Fourcc::Abgr8888, size)
        .expect("allocate target");
    let mut target = renderer.bind(&mut output).expect("bind target");
    OutputDamageTracker::new((SIZE, SIZE), 1.0, Transform::Normal)
        .render_output(renderer, &mut target, 0, &[element], [0.0; 4])
        .expect("draw");
    let mapping = renderer
        .copy_framebuffer(&target, Rectangle::from_size(size), Fourcc::Abgr8888)
        .expect("read back");
    drop(target);
    renderer.map_texture(&mapping).expect("map").to_vec()
}

fn pixel(image: &[u8], x: i32, y: i32) -> [u8; 4] {
    let index = ((y * SIZE + x) * 4) as usize;
    image[index..index + 4].try_into().unwrap()
}

#[test]
fn the_shaded_frame_keeps_the_scene_upright() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let mut programs = CustomShaderPrograms::default();
    let mut pass = OutputShaderPass::new(Instant::now());
    let definition = definition(PASSTHROUGH);
    let drawn = run(
        &mut pass,
        &mut renderer,
        &mut programs,
        &definition,
        &scene([1.0, 0.0, 0.0, 1.0]),
        false,
    );
    assert!(drawn.failures.is_empty(), "{:?}", drawn.failures);
    assert!(drawn.states.is_some());
    let image = read(&mut renderer, drawn.element.expect("an effect element"));
    assert_eq!(pixel(&image, 3, 1), [255, 0, 0, 255]);
    assert_eq!(pixel(&image, 3, 6), [0, 0, 255, 255]);
}

#[test]
fn grayscale_turns_the_scene_to_equal_channels() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let mut programs = CustomShaderPrograms::default();
    let mut pass = OutputShaderPass::new(Instant::now());
    let definition = definition(GRAY);
    let drawn = run(
        &mut pass,
        &mut renderer,
        &mut programs,
        &definition,
        &scene([1.0, 0.0, 0.0, 1.0]),
        false,
    );
    let image = read(&mut renderer, drawn.element.expect("an effect element"));
    for (x, y, luma) in [(2, 1, 76), (5, 6, 29)] {
        let [r, g, b, a] = pixel(&image, x, y);
        assert_eq!((r, g, b, a), (r, r, r, 255), "pixel {x},{y}");
        assert!(r.abs_diff(luma) <= 2, "pixel {x},{y} luma {r}, want {luma}");
    }
}

#[test]
fn a_static_frame_repeats_its_commit_and_a_changed_one_does_not() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let mut programs = CustomShaderPrograms::default();
    let mut pass = OutputShaderPass::new(Instant::now());
    let definition = definition(GRAY);
    let still = scene([1.0, 0.0, 0.0, 1.0]);
    let mut commit = |scene: &[SolidColorRenderElement]| {
        run(
            &mut pass,
            &mut renderer,
            &mut programs,
            &definition,
            scene,
            false,
        )
        .element
        .expect("an effect element")
        .current_commit()
    };
    let first = commit(&still);
    assert_eq!(commit(&still), first, "an unchanged frame must not redraw");
    assert_ne!(commit(&scene([0.0, 1.0, 0.0, 1.0])), first);
}

#[test]
fn a_clock_driven_effect_is_new_content_every_frame() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let mut programs = CustomShaderPrograms::default();
    let mut pass = OutputShaderPass::new(Instant::now());
    let definition = definition(PULSE);
    assert!(definition.reads_clock());
    let still = scene([1.0, 0.0, 0.0, 1.0]);
    let mut commit = || {
        run(
            &mut pass,
            &mut renderer,
            &mut programs,
            &definition,
            &still,
            true,
        )
        .element
        .expect("an effect element")
        .current_commit()
    };
    let (first, second) = (commit(), commit());
    assert_ne!(first, second);
}

#[test]
fn an_effect_that_cannot_draw_leaves_the_frame_alone() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let mut programs = CustomShaderPrograms::default();
    let mut pass = OutputShaderPass::new(Instant::now());
    let broken = definition("vec4 tide_effect(vec2 uv) { return missing(uv); }");
    let drawn = run(
        &mut pass,
        &mut renderer,
        &mut programs,
        &broken,
        &scene([1.0, 0.0, 0.0, 1.0]),
        false,
    );
    assert!(drawn.element.is_none());
    assert!(
        drawn
            .failures
            .iter()
            .any(|failure| failure.contains("did not compile")),
        "{:?}",
        drawn.failures
    );
    // A definition whose file never loaded draws nothing and says nothing.
    let mut unloaded = definition(PASSTHROUGH);
    unloaded.stages[0].source = None;
    let drawn = run(
        &mut pass,
        &mut renderer,
        &mut programs,
        &unloaded,
        &scene([1.0, 0.0, 0.0, 1.0]),
        false,
    );
    assert!(drawn.element.is_none() && drawn.failures.is_empty());
}

fn param(name: &str, value: f32) -> (String, ShaderParam) {
    (name.to_string(), ShaderParam::Float(value))
}

#[test]
fn the_shipped_grayscale_example_grays_the_frame() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let source = include_str!("../../../share/shaders/grayscale.frag");
    crate::shader_effect::validate_fragment_contract(source)
        .expect("the example keeps the contract");
    let mut programs = CustomShaderPrograms::default();
    let mut pass = OutputShaderPass::new(Instant::now());
    let definition = definition_with(source, &[param("amount", 1.0)]);
    assert!(
        !definition.reads_clock(),
        "an example without a clock stays idle"
    );
    let drawn = run(
        &mut pass,
        &mut renderer,
        &mut programs,
        &definition,
        &scene([1.0, 0.0, 0.0, 1.0]),
        false,
    );
    assert!(drawn.failures.is_empty(), "{:?}", drawn.failures);
    let image = read(&mut renderer, drawn.element.expect("an effect element"));
    let [r, g, b, _] = pixel(&image, 3, 1);
    assert_eq!((r, g), (g, b));
    assert!(r.abs_diff(54) <= 2, "red 255 has Rec. 709 luma 54, got {r}");
}

#[test]
fn the_shipped_crt_example_bends_the_screen_and_keeps_its_centre() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let source = include_str!("../../../share/shaders/crt.frag");
    crate::shader_effect::validate_fragment_contract(source)
        .expect("the example keeps the contract");
    let mut programs = CustomShaderPrograms::default();
    let mut pass = OutputShaderPass::new(Instant::now());
    let params = [
        param("curvature", 0.1),
        param("scanlines", 0.0),
        param("vignette", 0.0),
    ];
    let definition = definition_with(source, &params);
    assert!(
        !definition.reads_clock(),
        "an example without a clock stays idle"
    );
    let drawn = run(
        &mut pass,
        &mut renderer,
        &mut programs,
        &definition,
        &scene([1.0, 0.0, 0.0, 1.0]),
        false,
    );
    assert!(drawn.failures.is_empty(), "{:?}", drawn.failures);
    let image = read(&mut renderer, drawn.element.expect("an effect element"));
    // The corner is pushed off the source and left black.
    assert_eq!(pixel(&image, 0, 0), [0, 0, 0, 255]);
    // Inside the curve the scene is still red above and blue below.
    assert_eq!(pixel(&image, 3, 6), [0, 0, 255, 255]);
    assert!(pixel(&image, 3, 2)[0] > 200);
}

#[test]
fn a_chained_effect_runs_every_stage_in_order() {
    let Some(mut renderer) = software_renderer() else {
        eprintln!("no software EGL device; skipping the real compile and draw");
        return;
    };
    let invert = "vec4 tide_effect(vec2 uv) {\n    vec4 c = texture2D(tex, uv);\n    return vec4(c.a - c.rgb, c.a);\n}\n";
    let mut chain = definition(invert);
    chain.stages.push(definition(invert).stages.remove(0));
    let mut programs = CustomShaderPrograms::default();
    let mut pass = OutputShaderPass::new(Instant::now());
    let still = scene([1.0, 0.0, 0.0, 1.0]);
    let drawn = run(
        &mut pass,
        &mut renderer,
        &mut programs,
        &chain,
        &still,
        false,
    );
    assert!(drawn.failures.is_empty(), "{:?}", drawn.failures);
    // Two inversions give the scene back, upright.
    let element = drawn.element.expect("an effect element");
    let first_commit = element.current_commit();
    let image = read(&mut renderer, element);
    assert_eq!(pixel(&image, 3, 1), [255, 0, 0, 255]);
    assert_eq!(pixel(&image, 3, 6), [0, 0, 255, 255]);
    // A static chain is as quiet as a single stage.
    let again = run(
        &mut pass,
        &mut renderer,
        &mut programs,
        &chain,
        &still,
        false,
    );
    assert_eq!(
        again.element.expect("an element").current_commit(),
        first_commit
    );
    // A stage that reads the clock makes every frame new.
    chain.stages[1] = definition(PULSE).stages.remove(0);
    let a = run(
        &mut pass,
        &mut renderer,
        &mut programs,
        &chain,
        &still,
        true,
    );
    let b = run(
        &mut pass,
        &mut renderer,
        &mut programs,
        &chain,
        &still,
        true,
    );
    assert_ne!(
        a.element.expect("an element").current_commit(),
        b.element.expect("an element").current_commit()
    );
}
