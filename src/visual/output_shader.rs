//! Full-screen post-processing (`shader "<name>" { scope = output }`): one
//! output's composited frame is drawn into an offscreen texture and a custom
//! shader chain turns it into the picture the monitor shows.
//!
//! The pass costs one extra full-screen draw per frame that changes. The
//! scene texture lives as long as the effect does and keeps its previous
//! frame, so only damaged regions are drawn again, and a frame whose scene
//! and uniforms are unchanged reuses the last result without drawing at all.
//! Only an effect that reads `u_time` or `u_delta` changes by itself; the
//! backends keep such an output redrawing.

use std::time::Instant;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            damage::OutputDamageTracker,
            element::{Id, RenderElement, RenderElementStates},
            gles::{GlesRenderer, GlesTexture},
            utils::CommitCounter,
            Bind, Offscreen,
        },
    },
    utils::{Physical, Rectangle, Size, Transform},
};

use crate::config::ShaderDefinition;
use crate::shader_effect::{
    custom_shader_commit, run_chain, stage_content_version, stage_input, stage_textures,
    CustomShaderElement, CustomShaderPrograms, ShaderInstance,
};

/// The colour the scene starts from, the same the compositor clears to.
const CLEAR: [f32; 4] = [0.05, 0.05, 0.05, 1.0];

/// What one pass produced.
#[derive(Default)]
pub struct PassOutput {
    /// The element that draws the effect over the whole output. `None` when
    /// nothing could be drawn; the caller then shows the plain scene.
    pub element: Option<CustomShaderElement>,
    /// Render states of the scene the effect consumed, so frame callbacks and
    /// presentation feedback still see the windows it showed.
    pub states: Option<RenderElementStates>,
    /// Messages for the config warning panel.
    pub failures: Vec<String>,
    /// A program still needs compiling; ask for another frame.
    pub deferred: bool,
}

/// One output's post-processing state.
pub struct OutputShaderPass {
    id: Id,
    instance: ShaderInstance,
    scene: Option<GlesTexture>,
    tracker: Option<OutputDamageTracker>,
    /// Pixel size and scale the tracker and texture were made for.
    geometry: Option<(Size<i32, Physical>, u64)>,
    /// The texture holds the previous frame of the tracker's history.
    scene_valid: bool,
    /// Changes whenever the scene texture's pixels do.
    content_version: u64,
    /// Counts frames of a clock-driven effect so each one is new content.
    frame: u64,
}

impl OutputShaderPass {
    /// `epoch` is when `u_time` reads zero. Live frames and captures of one
    /// compositor share it, so they show the same time.
    pub fn new(epoch: Instant) -> Self {
        Self {
            id: Id::new(),
            instance: ShaderInstance::with_epoch(epoch),
            scene: None,
            tracker: None,
            geometry: None,
            scene_valid: false,
            content_version: 0,
            frame: 0,
        }
    }

    /// Frees the scene and stage textures, for an output whose effect is off.
    pub fn release(&mut self) {
        if self.scene.is_some() {
            self.scene = None;
            self.tracker = None;
            self.geometry = None;
            self.scene_valid = false;
            self.instance.trim_targets();
        }
    }

    /// Draws `scene` (front to back, in the output's pixel space) into the
    /// pass's texture and returns the element that applies the effect.
    /// `size` is the output's size in pixels as its elements are laid out.
    #[allow(clippy::too_many_arguments)]
    pub fn render<E: RenderElement<GlesRenderer>>(
        &mut self,
        renderer: &mut GlesRenderer,
        programs: &mut CustomShaderPrograms,
        name: &str,
        definition: &ShaderDefinition,
        scene: &[E],
        size: Size<i32, Physical>,
        scale: f64,
        animated: bool,
        compile_budget: &mut usize,
    ) -> PassOutput {
        let mut out = PassOutput::default();
        let stages = &definition.stages;
        let count = stages.len();
        if count == 0 || size.w <= 0 || size.h <= 0 {
            return out;
        }
        // Every program first, so a broken file costs no scene render.
        let mut last = None;
        for (index, stage) in stages.iter().enumerate() {
            let lookup = programs.lookup(renderer, name, index, count, stage, compile_budget);
            out.deferred |= lookup.deferred;
            out.failures.extend(lookup.failure);
            if lookup.program.is_none() {
                return out;
            }
            last = lookup.program;
        }
        let Some(program) = last else {
            return out;
        };

        let key = (size, scale.to_bits());
        if self.geometry != Some(key) || self.scene.is_none() || self.tracker.is_none() {
            let buffer_size = (size.w, size.h).into();
            match renderer.create_buffer(Fourcc::Argb8888, buffer_size) {
                Ok(texture) => self.scene = Some(texture),
                Err(err) => {
                    tracing::warn!(%err, "Failed to allocate the output shader frame");
                    out.failures.push(format!(
                        "Shader {name:?} could not allocate its output frame ({err}); showing the output without it"
                    ));
                    self.release();
                    return out;
                }
            }
            self.tracker = Some(OutputDamageTracker::new(
                (size.w, size.h),
                scale,
                Transform::Normal,
            ));
            self.geometry = Some(key);
            self.scene_valid = false;
        }
        let (Some(texture), Some(tracker)) = (self.scene.as_mut(), self.tracker.as_mut()) else {
            return out;
        };

        let age = usize::from(self.scene_valid);
        let rendered = renderer
            .bind(texture)
            .map_err(|err| err.to_string())
            .and_then(|mut target| {
                tracker
                    .render_output(renderer, &mut target, age, scene, CLEAR)
                    .map(|result| (result.damage.is_some(), result.states))
                    .map_err(|err| format!("{err:?}"))
            });
        let (damaged, states) = match rendered {
            Ok(rendered) => rendered,
            Err(err) => {
                tracing::warn!(%err, "Failed to render the output shader frame");
                self.scene_valid = false;
                out.failures.push(format!(
                    "Shader {name:?} could not render the frame ({err}); showing the output without it"
                ));
                return out;
            }
        };
        if damaged || !self.scene_valid {
            self.content_version = self.content_version.wrapping_add(1);
        }
        self.scene_valid = true;
        out.states = Some(states);
        if animated {
            self.frame = self.frame.wrapping_add(1);
        }
        let version = self.content_version ^ self.frame.rotate_left(32);

        let Some(texture) = self.scene.as_ref() else {
            return out;
        };
        let chain = run_chain(
            renderer,
            programs,
            &mut self.instance,
            name,
            definition,
            texture,
            (&self.id, version as usize),
            compile_budget,
        );
        out.deferred |= chain.deferred;
        out.failures.extend(chain.failures);
        let timing = if count > 1 {
            if self.instance.chain_version().is_none() {
                return out;
            }
            self.instance.timing()
        } else {
            self.instance.sample(CommitCounter::from(version as usize))
        };

        let last_stage = &stages[count - 1];
        let Some(((input, extra), base)) =
            stage_input(count - 1, stages, self.instance.targets(), texture)
                .zip(stage_textures(
                    &program,
                    stages,
                    self.instance.targets(),
                    texture,
                ))
                .map(|inputs| (inputs, self.instance.chain_version().unwrap_or(version)))
        else {
            return out;
        };
        let commit = custom_shader_commit(
            stage_content_version(base, last_stage, &program),
            program.generation,
            (size.w, size.h),
            &program.params,
            [0.0; 4],
            2.0,
            0.0,
            1.0,
        );
        out.element = Some(
            CustomShaderElement::new(
                self.id.clone(),
                commit,
                input,
                Rectangle::from_size(size),
                program,
                [0.0; 4],
                2.0,
                0.0,
                1.0,
                timing,
            )
            .with_textures(extra),
        );
        out
    }
}

#[cfg(test)]
mod tests;
