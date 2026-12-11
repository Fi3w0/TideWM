//! `retile` feeds the scroll layout its config and fullscreen extents first,
//! then hands Ocean to its own retile and Classic and Scroll to the workspace
//! layout. These tests pin that split for the three engines, so the scroll
//! preface can move without changing what each engine ends up with.

use crate::handlers::pointer_fixture::{run_isolated, Fixture};

/// Classic hit-tests through `Space`, so it publishes no render placements.
fn check(engine: &str, child: &str, scroll: bool, placements: usize) {
    let name = format!("{}::{engine}_retile_keeps_its_engine_split", module_path!());
    let config = format!(
        "engine = {engine}\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {{\n enabled = false\n}}\n"
    );
    if run_isolated(child, &name, &config) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    fixture.state.retile();
    fixture.dispatch();
    let layout = &fixture.state.spatial.workspaces.layout;
    assert_eq!(
        layout.scroll.config.is_some(),
        scroll,
        "scroll config presence under {engine}"
    );
    assert_eq!(
        layout.scroll.fullscreen_extents.len(),
        0,
        "no fullscreen extents without a fullscreen window"
    );
    let output = fixture.state.space.outputs().next().unwrap().clone();
    assert_eq!(
        fixture.state.render_placements(&output).map(|p| p.len()),
        Some(placements),
        "placements under {engine}"
    );
}

#[test]
fn classic_retile_keeps_its_engine_split() {
    check("classic", "TIDEWM_RETILE_CLASSIC_CHILD", false, 0);
}

#[test]
fn scroll_retile_keeps_its_engine_split() {
    check("scroll", "TIDEWM_RETILE_SCROLL_CHILD", true, 1);
}

#[test]
fn ocean_retile_keeps_its_engine_split() {
    check("ocean", "TIDEWM_RETILE_OCEAN_CHILD", false, 1);
}
