use super::*;

/// Lowers one duration assignment through `apply` and reads the resulting
/// field, starting from the config type's default.
fn lowered<T: Default>(
    key: &str,
    value: &str,
    apply: impl Fn(&mut T, &[waves::Entry]),
    read: impl Fn(&T) -> u32,
) -> u32 {
    let mut cfg = T::default();
    apply(&mut cfg, &[waves::Entry::Assign(key.into(), value.into())]);
    read(&cfg)
}

#[test]
fn buoyancy_settle_accepts_zero_and_keeps_its_bound() {
    let read = |cfg: &BuoyancyConfig| cfg.settle_ms;
    assert_eq!(lowered("settle", "0", apply_buoyancy_block, read), 0);
    assert_eq!(lowered("settle", "0ms", apply_buoyancy_block, read), 0);
    assert_eq!(lowered("settle", "abc", apply_buoyancy_block, read), 240);
    assert_eq!(lowered("settle", "6s", apply_buoyancy_block, read), 240);
}

#[test]
fn swim_snap_duration_accepts_zero_and_still_clamps_its_maximum() {
    let read = |cfg: &SwimConfig| cfg.snap_duration_ms;
    assert_eq!(lowered("snap_duration_ms", "0", apply_swim_block, read), 0);
    assert_eq!(
        lowered("snap_duration_ms", "0ms", apply_swim_block, read),
        0
    );
    assert_eq!(
        lowered("snap_duration_ms", "abc", apply_swim_block, read),
        220
    );
    assert_eq!(
        lowered("snap_duration_ms", "3s", apply_swim_block, read),
        2000
    );
}

#[test]
fn depth_deck_animation_duration_accepts_zero_and_keeps_its_bound() {
    let read = |cfg: &ClassicDepthConfig| cfg.animation_duration_ms;
    assert_eq!(
        lowered(
            "animation_duration_ms",
            "0",
            apply_classic_depth_block,
            read
        ),
        0
    );
    assert_eq!(
        lowered(
            "animation_duration_ms",
            "0ms",
            apply_classic_depth_block,
            read
        ),
        0
    );
    assert_eq!(
        lowered(
            "animation_duration_ms",
            "abc",
            apply_classic_depth_block,
            read
        ),
        420
    );
    assert_eq!(
        lowered(
            "animation_duration_ms",
            "4s",
            apply_classic_depth_block,
            read
        ),
        420
    );
}

#[test]
fn interactive_half_life_accepts_zero_and_keeps_its_bound() {
    let lower = |value: &str| {
        let mut cfg = WindowAnimationsConfig::default();
        apply_animations_block(
            &mut cfg,
            &[waves::Entry::Block(
                "interactive".into(),
                String::new(),
                vec![waves::Entry::Assign("half_life".into(), value.into())],
            )],
        );
        cfg.interactive.half_life_ms
    };
    assert_eq!(lower("0"), 0);
    assert_eq!(lower("0ms"), 0);
    assert_eq!(lower("abc"), 28);
    assert_eq!(lower("11s"), 28);
}
