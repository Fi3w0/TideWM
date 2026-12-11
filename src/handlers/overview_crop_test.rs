//! A Scroll card cut by its row's edge: the renderer draws the card whole,
//! with its rounding, border and shadow, and crops all three to the row.
//! These tests build the elements the backends would draw with a software
//! GLES renderer and look at what they are and where they end. They skip
//! where no software EGL device exists.

use super::{action, scene};
use crate::{
    backend::udev::OutputRenderElements,
    handlers::{pointer_fixture::Fixture, workspace_actions_test::add_window_with_app_id},
};
use smithay::{
    backend::renderer::element::Element,
    output::Scale,
    utils::{Logical, Physical, Rectangle, Scale as RenderScale},
};
use std::collections::HashMap;

const EFFECTS: &str = "engine = scroll\nwelcome_hint = false\nwater_effects = false\n\
gaps = 0\nanimations {\n enabled = false\n}\noverview {\n live = true\n}\n\
scroll {\n tile_proportion = 0.7\n}\n\
rounding {\n enabled = true\n radius = 12\n}\nborder {\n enabled = true\n width = 3\n}\n\
shadow {\n enabled = true\n}\n";

const PLAIN: &str = "engine = scroll\nwelcome_hint = false\nwater_effects = false\n\
gaps = 0\nanimations {\n enabled = false\n}\noverview {\n live = true\n selection_ring = false\n}\n\
scroll {\n tile_proportion = 0.7\n}\n\
rounding {\n enabled = false\n}\nborder {\n enabled = false\n}\nshadow {\n enabled = false\n}\n";

fn isolated(child: &str, name: &str, config: &str) -> bool {
    crate::handlers::pointer_fixture::run_isolated(
        child,
        &format!("{}::{name}", module_path!()),
        config,
    )
}

#[derive(Default)]
struct Kinds {
    cropped_surface: usize,
    cropped_rounded: usize,
    cropped_border: usize,
    cropped_shadow: usize,
    plain_border: usize,
    plain_shadow: usize,
    /// Cropped elements' geometry, in output pixels.
    cropped: Vec<Rectangle<i32, Physical>>,
    /// The row at this output scale.
    row: Rectangle<i32, Logical>,
}

/// What the desktop pass draws for the overview at output scale `scale`, or
/// `None` without a software renderer.
fn draw(f: &mut Fixture, scale: f64) -> Option<Kinds> {
    let mut renderer = crate::shader_effect::software_renderer()?;
    let output = f.state.space.outputs().next().unwrap().clone();
    output.change_current_state(None, None, Some(Scale::Fractional(scale)), None);
    f.state.has_active_animation();
    let row = row_of_current(f);
    let placements = f.state.render_placements(&output).unwrap();
    let elements = f
        .state
        .desktop_render_elements(
            &mut renderer,
            &output,
            &placements,
            &[],
            &mut HashMap::new(),
            &mut HashMap::new(),
            Vec::new(),
            false,
        )
        .expect("the desktop elements");
    let render_scale = RenderScale::from(scale);
    let mut kinds = Kinds {
        row,
        ..Kinds::default()
    };
    for element in &elements {
        let geometry = element.geometry(render_scale);
        match element {
            OutputRenderElements::CroppedSurface(_) => kinds.cropped_surface += 1,
            OutputRenderElements::CroppedRoundedSurface(_) => kinds.cropped_rounded += 1,
            OutputRenderElements::CroppedBorder(_) => kinds.cropped_border += 1,
            OutputRenderElements::CroppedShadow(_) => kinds.cropped_shadow += 1,
            OutputRenderElements::Border(_) => kinds.plain_border += 1,
            OutputRenderElements::Shadow(_) => kinds.plain_shadow += 1,
            _ => continue,
        }
        if matches!(
            element,
            OutputRenderElements::CroppedSurface(_)
                | OutputRenderElements::CroppedRoundedSurface(_)
                | OutputRenderElements::CroppedBorder(_)
                | OutputRenderElements::CroppedShadow(_)
        ) {
            kinds.cropped.push(geometry);
        }
    }
    Some(kinds)
}

fn columns(f: &mut Fixture) {
    for index in 0..3 {
        add_window_with_app_id(f, index, None);
    }
}

fn row_of_current(f: &Fixture) -> Rectangle<i32, Logical> {
    scene(f).rows.iter().find(|row| row.active).unwrap().rect
}

#[test]
fn a_cut_card_keeps_its_rounding_border_and_shadow_and_ends_at_the_row() {
    if isolated(
        "TIDEWM_OVERVIEW_CROP_EFFECTS_CHILD",
        "a_cut_card_keeps_its_rounding_border_and_shadow_and_ends_at_the_row",
        EFFECTS,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    columns(&mut f);
    action(&mut f, "overview-open");
    let scene = scene(&f);
    let cut = scene
        .placements
        .iter()
        .filter(|placement| {
            let cut = placement.cut();
            cut.left || cut.right || cut.top || cut.bottom
        })
        .count();
    let row = row_of_current(&f);
    assert!(
        cut >= 1,
        "no card is cut by the row {row:?}: {:?}",
        scene.placements.iter().map(|p| p.rect).collect::<Vec<_>>()
    );
    // Every card of a clipped row carries the row as its clip.
    assert!(scene.placements.iter().all(|p| p.clip == Some(row)));

    for scale in [1.0, 1.25, 1.75] {
        let Some(kinds) = draw(&mut f, scale) else {
            println!("overview crop checked (software GLES unavailable)");
            return;
        };
        // The cut cards draw all three effects, cropped, and nothing draws
        // them uncropped: the old behaviour dropped the border and shadow.
        assert!(kinds.cropped_rounded >= cut, "scale {scale}");
        assert!(kinds.cropped_border >= cut, "scale {scale}");
        assert!(kinds.cropped_shadow >= cut, "scale {scale}");
        assert_eq!(kinds.plain_border, 0, "scale {scale}");
        assert_eq!(kinds.plain_shadow, 0, "scale {scale}");
        assert_eq!(kinds.cropped_surface, 0, "scale {scale}");
        // And all of it ends at the row, to the pixel at this scale.
        let row: Rectangle<i32, Physical> = kinds.row.to_physical_precise_round(scale);
        for geometry in &kinds.cropped {
            assert!(
                row.loc.x - 1 <= geometry.loc.x
                    && row.loc.y - 1 <= geometry.loc.y
                    && geometry.loc.x + geometry.size.w <= row.loc.x + row.size.w + 1
                    && geometry.loc.y + geometry.size.h <= row.loc.y + row.size.h + 1,
                "{geometry:?} leaves the row {row:?} at scale {scale}"
            );
        }
    }
    println!("overview crop checked");
}

#[test]
fn with_every_effect_off_a_cut_card_is_a_plain_crop() {
    if isolated(
        "TIDEWM_OVERVIEW_CROP_PLAIN_CHILD",
        "with_every_effect_off_a_cut_card_is_a_plain_crop",
        PLAIN,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    columns(&mut f);
    action(&mut f, "overview-open");
    let Some(kinds) = draw(&mut f, 1.0) else {
        println!("overview plain crop checked (software GLES unavailable)");
        return;
    };
    assert!(kinds.cropped_surface >= 1);
    assert_eq!(kinds.cropped_rounded, 0);
    assert_eq!(kinds.cropped_border, 0);
    assert_eq!(kinds.cropped_shadow, 0);
    assert_eq!(kinds.plain_border + kinds.plain_shadow, 0);
    println!("overview plain crop checked");
}

#[test]
fn unclipped_rows_draw_their_cards_uncropped() {
    if isolated(
        "TIDEWM_OVERVIEW_CROP_OFF_CHILD",
        "unclipped_rows_draw_their_cards_uncropped",
        EFFECTS,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    columns(&mut f);
    f.state.config.overview.clip = false;
    action(&mut f, "overview-open");
    let Some(kinds) = draw(&mut f, 1.0) else {
        println!("overview unclipped checked (software GLES unavailable)");
        return;
    };
    assert_eq!(
        kinds.cropped_rounded + kinds.cropped_border + kinds.cropped_shadow,
        0
    );
    assert!(kinds.plain_border >= 1 && kinds.plain_shadow >= 1);
    println!("overview unclipped checked");
}
