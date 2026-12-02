//! `output { }` blocks that address a monitor by its `make model serial`
//! description reach every per-output setting, not only the modeset
//! path: gaps, adaptive sync, tearing and the live reload of a block.

use super::pointer_fixture::Fixture;
use crate::config::{AdaptiveSync, OutputConfig};

/// The fixture's output is "pointer-output", made by "test", model "test",
/// serial "test".
const DESCRIPTION: &str = "test test test";

fn block(name: &str) -> OutputConfig {
    OutputConfig {
        name: name.into(),
        gaps: Some(31),
        adaptive_sync: Some(AdaptiveSync::On),
        allow_tearing: Some(true),
        ..Default::default()
    }
}

#[test]
fn description_block_reaches_gaps_and_adaptive_sync() {
    let (mut fixture, _) = Fixture::with_window();
    let state = &mut fixture.state;
    let default_gaps = state.config.gaps;
    let default_sync = state.config.adaptive_sync;
    assert_ne!(default_gaps, 31);
    assert_ne!(default_sync, AdaptiveSync::On);

    state.config.outputs = vec![block("not a monitor")];
    assert_eq!(state.gaps_for("pointer-output", 1), default_gaps);

    state.config.outputs = vec![block(DESCRIPTION)];
    assert_eq!(state.gaps_for("pointer-output", 1), 31);
    assert_eq!(state.adaptive_sync_for("pointer-output"), AdaptiveSync::On);
    assert_eq!(
        state
            .output_config_for("pointer-output")
            .and_then(|config| config.allow_tearing),
        Some(true)
    );

    // The connector block listed first still wins over the description.
    let mut connector = block("pointer-output");
    connector.gaps = Some(7);
    state.config.outputs = vec![connector, block(DESCRIPTION)];
    assert_eq!(state.gaps_for("pointer-output", 1), 7);
}

#[test]
fn live_reload_applies_a_description_block() {
    let (mut fixture, _) = Fixture::with_window();
    let state = &mut fixture.state;
    let mut disabled = block(DESCRIPTION);
    disabled.enabled = false;

    // No backend can disable an output here, so the block's notice shows
    // it was found for this head.
    state.config.outputs = vec![disabled.clone()];
    let notices = state.apply_output_blocks_live();
    assert!(
        notices
            .iter()
            .any(|notice| notice.contains("pointer-output") && notice.contains("enabled = false")),
        "{notices:?}"
    );

    disabled.name = "someone else".into();
    state.config.outputs = vec![disabled];
    assert!(state.apply_output_blocks_live().is_empty());
}
