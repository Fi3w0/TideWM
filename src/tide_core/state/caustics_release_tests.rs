use smithay::reexports::{calloop::EventLoop, wayland_server::Display};

use super::Tide;
use crate::handlers::pointer_fixture::run_isolated;

/// Caustics keeps per-output pattern textures. Once the effect is off in the
/// config (reload or toggle) the next render pass drops them; turning it on
/// again leaves nothing to restore because they are rebuilt lazily.
#[test]
fn disabling_caustics_releases_the_per_output_state() {
    if run_isolated(
        "TIDEWM_CAUSTICS_RELEASE_CHILD",
        concat!(
            module_path!(),
            "::disabling_caustics_releases_the_per_output_state"
        ),
        "welcome_hint = false\nwater_effects = true\ncaustics {\n enabled = true\n}\n",
    ) {
        return;
    }
    let mut event_loop = EventLoop::try_new().unwrap();
    let mut state = Tide::new(&mut event_loop, Display::new().unwrap(), "winit");
    assert!(state.caustics_configured());

    state
        .render
        .motion
        .caustics
        .insert("test-output".into(), Default::default());
    state.config.caustics.enabled = false;
    assert!(!state.caustics_configured());
    state.release_caustics_textures();
    assert!(state.render.motion.caustics.is_empty());

    // Each way to switch the effect off counts as disabled.
    state.config.caustics.enabled = true;
    state.config.water_effects = false;
    assert!(!state.caustics_configured());
    state.config.water_effects = true;
    state.config.caustics.intensity = 0.0;
    assert!(!state.caustics_configured());
}
