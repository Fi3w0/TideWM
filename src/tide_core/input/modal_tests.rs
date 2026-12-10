use super::ModalOwner;

#[test]
fn nothing_open_means_no_owner() {
    assert_eq!(ModalOwner::resolve(false, false, false, false, false), None);
}

#[test]
fn overview_beats_minimap_peek() {
    assert_eq!(
        ModalOwner::resolve(false, false, true, false, true),
        Some(ModalOwner::Overview)
    );
    assert_eq!(
        ModalOwner::resolve(false, false, true, false, false),
        Some(ModalOwner::Overview)
    );
    assert_eq!(
        ModalOwner::resolve(false, false, false, false, true),
        Some(ModalOwner::MinimapPeek)
    );
}

#[test]
fn the_ocean_overview_beats_the_minimap_peek_and_loses_to_the_rest() {
    assert_eq!(
        ModalOwner::resolve(false, false, false, true, true),
        Some(ModalOwner::OceanOverview)
    );
    assert_eq!(
        ModalOwner::resolve(true, false, false, true, false),
        Some(ModalOwner::RegionPick)
    );
}

#[test]
fn the_region_drag_beats_everything_else() {
    assert_eq!(
        ModalOwner::resolve(true, true, true, true, true),
        Some(ModalOwner::RegionPick)
    );
    assert_eq!(
        ModalOwner::resolve(true, false, false, false, false),
        Some(ModalOwner::RegionPick)
    );
}

#[cfg(feature = "screencast")]
#[test]
fn picker_beats_everything_else() {
    assert_eq!(
        ModalOwner::resolve(false, true, true, true, true),
        Some(ModalOwner::ScreencastPicker)
    );
    assert_eq!(
        ModalOwner::resolve(false, true, false, false, true),
        Some(ModalOwner::ScreencastPicker)
    );
    assert_eq!(
        ModalOwner::resolve(false, true, true, false, false),
        Some(ModalOwner::ScreencastPicker)
    );
}
