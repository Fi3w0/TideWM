//! Where a backend frame meets the output post-processing pass
//! (`shader { scope = output }`, see `visual::output_shader`).
//!
//! With an effect active, the frame's elements are drawn into the pass's
//! offscreen texture and the backend submits one shader element in their
//! place, with only the hardware cursor kept apart. That replacement is what
//! keeps the output off direct scanout: a client buffer would reach the
//! display without the effect. Async flips are refused for the same reason
//! (`allows_direct_scanout`). With no effect active nothing here runs.

use smithay::{
    backend::renderer::{
        element::{Element, Kind, RenderElementStates},
        gles::GlesRenderer,
    },
    output::Output,
    utils::{Physical, Size},
};

use super::udev::OutputRenderElements;
use crate::{state::Tide, visual::output_shader::OutputShaderPass};

/// Whether an output may hand a client buffer straight to the display (direct
/// scanout, overlay planes) or flip it asynchronously. Never while an output
/// shader is active on it, since those paths skip the shader; the next frame
/// after it goes off takes them again with no state left behind.
pub(super) fn allows_direct_scanout(shader_active: bool) -> bool {
    !shader_active
}

/// Splits hardware-cursor elements, which stay on the cursor plane, from the
/// rest of the frame, keeping each group's order.
pub(super) fn split_cursor<E: Element>(elements: Vec<E>) -> (Vec<E>, Vec<E>) {
    elements
        .into_iter()
        .partition(|element| element.kind() == Kind::Cursor)
}

/// The output's size in pixels as its elements are laid out: the mode with
/// the output transform applied.
pub(crate) fn output_pixels(output: &Output) -> Option<Size<i32, Physical>> {
    let mode = output.current_mode()?;
    Some(output.current_transform().transform_size(mode.size))
}

/// Replaces `elements` with the output's effect element (and the cursor
/// elements, if `keep_cursor`) when an effect is active on `output`, and
/// returns the render states of the scene it consumed. Returns `None` and
/// leaves `elements` as they were when no effect is active or it could not
/// draw; the failure reaches the config warning panel and the output shows
/// its plain frame.
pub(crate) fn apply(
    pass: &mut OutputShaderPass,
    state: &mut Tide,
    renderer: &mut GlesRenderer,
    output: &Output,
    elements: &mut Vec<OutputRenderElements>,
    size: Size<i32, Physical>,
    keep_cursor: bool,
) -> Option<RenderElementStates> {
    let Some(name) = state.output_shader_for(output).map(str::to_owned) else {
        pass.release();
        return None;
    };
    let animated = state.output_shader_animated(output);
    let scale = output.current_scale().fractional_scale();
    let (cursors, scene) = if keep_cursor {
        split_cursor(std::mem::take(elements))
    } else {
        (Vec::new(), std::mem::take(elements))
    };
    let drawn = state
        .config
        .shader_definitions
        .get(&name)
        .map(|definition| {
            pass.render(
                renderer,
                &mut state.render.gpu.custom_shader_programs,
                &name,
                definition,
                &scene,
                size,
                scale,
                animated,
                &mut state.render.gpu.custom_shader_compile_budget,
            )
        });
    let drawn = drawn.unwrap_or_default();
    for message in drawn.failures {
        state.queue_shader_failure(message);
    }
    if drawn.deferred {
        state.request_redraw();
    }
    match (drawn.element, drawn.states) {
        (Some(element), Some(mut states)) => {
            super::presentation::report_surface_identities(&scene, &mut states);
            elements.extend(cursors);
            elements.push(OutputRenderElements::CustomShader(element));
            Some(states)
        }
        _ => {
            elements.extend(cursors);
            elements.extend(scene);
            None
        }
    }
}

/// Runs the output's effect over a screenshot or screencast frame so the
/// capture shows what the monitor shows. The pass is made for this one frame:
/// captures are rare next to live frames, and `u_time` still counts from the
/// compositor's start, so an animated effect lines up with the screen. Left
/// out while a `block_capture` layer is drawn on the output, because an effect
/// that moves pixels could carry blocked content out of the area the capture
/// blacks out afterwards.
pub(crate) fn apply_to_capture(
    state: &mut Tide,
    renderer: &mut GlesRenderer,
    output: &Output,
    elements: &mut Vec<OutputRenderElements>,
    size: Size<i32, Physical>,
    locked: bool,
) {
    if state.output_shader_for(output).is_none()
        || !state.blocked_layer_geometries(output, locked).is_empty()
    {
        return;
    }
    let mut pass = OutputShaderPass::new(state.start_time);
    apply(&mut pass, state, renderer, output, elements, size, false);
}

/// Folds the scene's render states into the states of the frame the display
/// received, so frame callbacks, presentation feedback and dmabuf feedback
/// still see which windows the shaded frame showed.
pub(crate) fn merge_scene_states(
    frame: &mut RenderElementStates,
    scene: Option<RenderElementStates>,
) {
    for (id, scene_state) in scene.into_iter().flat_map(|scene| scene.states) {
        frame.states.entry(id).or_insert(scene_state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::backend::renderer::element::{
        solid::SolidColorRenderElement, Id, RenderElementPresentationState, RenderElementState,
    };
    use smithay::backend::renderer::utils::CommitCounter;
    use smithay::utils::Rectangle;

    fn solid(kind: Kind) -> SolidColorRenderElement {
        SolidColorRenderElement::new(
            Id::new(),
            Rectangle::from_size((10, 10).into()),
            CommitCounter::default(),
            [1.0, 0.0, 0.0, 1.0],
            kind,
        )
    }

    #[test]
    fn an_active_output_shader_takes_every_direct_path_away() {
        assert!(allows_direct_scanout(false));
        assert!(!allows_direct_scanout(true));
    }

    #[test]
    fn the_cursor_stays_out_of_the_shaded_frame() {
        let kinds = [
            Kind::Unspecified,
            Kind::Cursor,
            Kind::Unspecified,
            Kind::Cursor,
        ];
        let elements: Vec<_> = kinds.iter().map(|kind| solid(*kind)).collect();
        let ids: Vec<_> = elements
            .iter()
            .map(|element| element.id().clone())
            .collect();
        let (cursors, scene) = split_cursor(elements);
        let cursor_ids: Vec<_> = cursors.iter().map(|element| element.id().clone()).collect();
        let scene_ids: Vec<_> = scene.iter().map(|element| element.id().clone()).collect();
        assert_eq!(cursor_ids, vec![ids[1].clone(), ids[3].clone()]);
        assert_eq!(scene_ids, vec![ids[0].clone(), ids[2].clone()]);
    }

    #[test]
    fn scene_states_join_the_frame_without_replacing_its_own() {
        let (shaded, window) = (Id::new(), Id::new());
        let state = |visible_area: usize| RenderElementState {
            visible_area,
            presentation_state: RenderElementPresentationState::Rendering { reason: None },
            needs_capture: false,
        };
        let mut frame = RenderElementStates::default();
        frame.states.insert(shaded.clone(), state(100));
        let mut scene = RenderElementStates::default();
        scene.states.insert(window.clone(), state(40));
        scene.states.insert(shaded.clone(), state(1));
        merge_scene_states(&mut frame, Some(scene));
        assert_eq!(frame.states.len(), 2);
        assert_eq!(frame.states[&shaded].visible_area, 100);
        assert_eq!(frame.states[&window].visible_area, 40);
        merge_scene_states(&mut frame, None);
        assert_eq!(frame.states.len(), 2);
    }
}
