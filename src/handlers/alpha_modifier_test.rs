use crate::handlers::pointer_fixture::{run_isolated, Fixture, NEXT_ID, SURFACE};
use smithay::{
    backend::renderer::element::{
        surface::{render_elements_from_surface_tree, KindEvaluation, WaylandSurfaceRenderElement},
        Element, Kind,
    },
    wayland::{alpha_modifier::AlphaModifierSurfaceCachedState, compositor::with_states},
};

#[test]
fn alpha_modifier_is_double_buffered_and_multiplies_element_alpha() {
    if run_isolated(
        "TIDE_TEST_ALPHA_MODIFIER",
        concat!(
            module_path!(),
            "::alpha_modifier_is_double_buffered_and_multiplies_element_alpha"
        ),
        "",
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let manager = fixture.bind_test_global("wp_alpha_modifier_v1");
    let modifier = NEXT_ID + 2;
    fixture.request(manager, 1, &[modifier, SURFACE], &[]);
    fixture.request(modifier, 1, &[u32::MAX / 2], &[]);
    fixture.dispatch();

    let window = fixture.state.space.elements().next().unwrap();
    let surface = window.toplevel().unwrap().wl_surface().clone();
    let multiplier = || {
        with_states(&surface, |states| {
            states
                .cached_state
                .get::<AlphaModifierSurfaceCachedState>()
                .current()
                .multiplier()
        })
    };
    assert_eq!(multiplier(), None);
    fixture.request(SURFACE, 6, &[], &[]);
    fixture.dispatch();
    assert_eq!(multiplier(), Some(u32::MAX / 2));
    assert_eq!(with_states(&surface, super::cursor_kind), Kind::Unspecified);

    let mut renderer = crate::shader_effect::software_renderer();
    let mut rendered_alpha = || {
        renderer.as_mut().map(|renderer| {
            let elements: Vec<WaylandSurfaceRenderElement<_>> = render_elements_from_surface_tree(
                renderer,
                &surface,
                (0, 0),
                1.0,
                0.6,
                KindEvaluation::from_fn(super::cursor_kind),
            );
            assert_eq!(elements.len(), 1);
            (elements[0].alpha(), elements[0].kind())
        })
    };
    if let Some((alpha, kind)) = rendered_alpha() {
        assert!((alpha - 0.3).abs() < f32::EPSILON);
        assert_eq!(kind, Kind::Unspecified);
    }

    fixture.request(modifier, 0, &[], &[]);
    fixture.request(SURFACE, 6, &[], &[]);
    fixture.dispatch();
    assert_eq!(multiplier(), None);
    if let Some((alpha, kind)) = rendered_alpha() {
        assert_eq!(alpha, 0.6);
        assert_eq!(kind, Kind::Cursor);
    }
}
