use super::*;

fn window(id: u64, width: u32, height: u32) -> Retarget {
    Retarget {
        source: ScreencastSource::Window(id),
        width,
        height,
    }
}

fn output(name: &str, width: u32, height: u32) -> Retarget {
    Retarget {
        source: ScreencastSource::Output(name.into()),
        width,
        height,
    }
}

#[test]
fn an_explicit_retarget_always_applies_and_drops_older_resizes() {
    let mut slot = RetargetSlot::default();
    slot.post_resize(window(1, 800, 600));
    slot.post_retarget(output("A", 1920, 1080));
    let current = ScreencastSource::Window(1);
    assert_eq!(
        slot.take(&current, false),
        Some(Change::Retarget(output("A", 1920, 1080)))
    );
    assert_eq!(slot.take(&current, true), None, "the old resize is gone");
}

#[test]
fn a_resize_applies_only_to_the_source_it_measured() {
    let mut slot = RetargetSlot::default();
    slot.post_resize(window(1, 800, 600));
    assert_eq!(
        slot.take(&ScreencastSource::Window(2), true),
        None,
        "a report about another source is dropped"
    );
    assert_eq!(slot.take(&ScreencastSource::Window(1), true), None);
    slot.post_resize(window(1, 800, 600));
    assert_eq!(
        slot.take(&ScreencastSource::Window(1), true),
        Some(Change::Resize(window(1, 800, 600)))
    );
}

#[test]
fn a_held_resize_waits_for_the_rate_limit_and_the_latest_wins() {
    let mut slot = RetargetSlot::default();
    let current = ScreencastSource::Window(1);
    slot.post_resize(window(1, 800, 600));
    slot.post_resize(window(1, 900, 600));
    assert_eq!(slot.take(&current, false), None);
    assert_eq!(
        slot.take(&current, true),
        Some(Change::Resize(window(1, 900, 600)))
    );
}

#[test]
fn a_newer_retarget_replaces_an_unapplied_one() {
    let mut slot = RetargetSlot::default();
    slot.post_retarget(window(2, 640, 480));
    slot.post_retarget(output("B", 1280, 720));
    let current = ScreencastSource::Window(1);
    assert_eq!(
        slot.take(&current, true),
        Some(Change::Retarget(output("B", 1280, 720)))
    );
    assert_eq!(slot.take(&current, true), None);
}
