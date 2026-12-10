use super::*;
use crate::ocean::test_protocol::ProtocolFixture;

fn area() -> Rectangle<i32, Logical> {
    Rectangle::new((0, 0).into(), (1200, 900).into())
}

/// Two windows tiled side by side on one workspace, with these minimums.
fn pair(minimums: [(i32, i32); 2]) -> (Layouts, Vec<WlSurface>) {
    let mut protocol = ProtocolFixture::new();
    let mut layouts = Layouts::default();
    let mut surfaces = Vec::new();
    for minimum in minimums {
        let window = protocol.window_with_min(minimum);
        surfaces.push(window.toplevel().unwrap().wl_surface().clone());
        layouts.insert("out", 1, window, None);
    }
    (layouts, surfaces)
}

fn untrimmed(_: &WlSurface, rect: Rectangle<i32, Logical>) -> Option<Rectangle<i32, Logical>> {
    Some(rect)
}

fn size_of(layouts: &Layouts, surface: &WlSurface) -> Size<i32, Logical> {
    layouts
        .layout("out", 1, area(), 8)
        .into_iter()
        .find(|(window, _)| is_window(window, surface))
        .map(|(_, rect)| rect.size)
        .unwrap()
}

/// The client behind `surface` renders at `minimum` width after being
/// promised `promised`.
fn refuse(
    layouts: &mut Layouts,
    surface: &WlSurface,
    minimum: (i32, i32),
    promised: Size<i32, Logical>,
    present: Presentation<'_>,
) -> bool {
    let refusal = MinimumRefusal {
        output: "out",
        workspace: 1,
        area: area(),
        gap: 8,
        surface,
        minimum: minimum.into(),
        actual: (minimum.0.max(promised.w), minimum.1.max(promised.h)).into(),
        promised,
        width_at_min: promised.w < minimum.0,
        height_at_min: promised.h < minimum.1,
        present,
    };
    layouts.make_room_for_minimum(&refusal)
}

#[test]
fn a_grow_that_closes_the_gap_inset_is_kept() {
    // The layout makes room for the 700 px minimum before gaps are inset,
    // so the tile comes out 16 px short; the neighbour has slack to give.
    let (mut layouts, surfaces) = pair([(0, 0), (700, 1)]);
    let tile = size_of(&layouts, &surfaces[1]);
    assert_eq!(tile.w, 684);
    assert!(refuse(
        &mut layouts,
        &surfaces[1],
        (700, 1),
        tile,
        &untrimmed
    ));
    assert!(size_of(&layouts, &surfaces[1]).w >= 700);
}

#[test]
fn a_grow_that_only_moves_the_shortfall_is_undone() {
    // Neither axis can hold both 700x500 minimums in 1200x900.
    let (mut layouts, surfaces) = pair([(700, 500), (700, 500)]);
    let before = layouts.ratio_at("out", 1, &[]);
    for surface in &surfaces {
        let tile = size_of(&layouts, surface);
        assert!(!refuse(&mut layouts, surface, (700, 500), tile, &untrimmed));
        assert_eq!(layouts.ratio_at("out", 1, &[]), before);
    }
}

#[test]
fn a_raised_minimum_asks_for_a_retile_once() {
    let (mut layouts, surfaces) = pair([(0, 0), (700, 1)]);
    let stale = (592, 884).into();
    assert!(refuse(
        &mut layouts,
        &surfaces[1],
        (700, 1),
        stale,
        &untrimmed
    ));
    // Once retiled to the new size, the same minimum asks for nothing more.
    let current = size_of(&layouts, &surfaces[1]);
    assert!(current.w >= 700);
    assert!(!refuse(
        &mut layouts,
        &surfaces[1],
        (700, 1),
        current,
        &untrimmed
    ));
}

#[test]
fn an_identical_refusal_does_no_layout_work() {
    let (mut layouts, surfaces) = pair([(700, 500), (700, 500)]);
    let tile = size_of(&layouts, &surfaces[0]);
    assert!(!refuse(
        &mut layouts,
        &surfaces[0],
        (700, 500),
        tile,
        &untrimmed
    ));
    let reads = super::minimum::leaf_reads();
    assert!(!refuse(
        &mut layouts,
        &surfaces[0],
        (700, 500),
        tile,
        &untrimmed
    ));
    assert_eq!(
        super::minimum::leaf_reads(),
        reads,
        "the repeat laid nothing out"
    );
    // A changed input is a new decision.
    let wider = (tile.w + 1, tile.h).into();
    refuse(&mut layouts, &surfaces[0], (700, 500), wider, &untrimmed);
    assert!(super::minimum::leaf_reads() > reads);
}

#[test]
fn shortfall_is_judged_on_the_trimmed_tile() {
    // The raw slot fits the 300 px tall minimum; a 40 px tab band does not.
    let (mut layouts, surfaces) = pair([(0, 0), (0, 300)]);
    let tabbed = surfaces[1].clone();
    let band = move |surface: &WlSurface, rect: Rectangle<i32, Logical>| {
        Some(if *surface == tabbed {
            Rectangle::new(rect.loc, (rect.size.w, rect.size.h - 40).into())
        } else {
            rect
        })
    };
    let raw = size_of(&layouts, &surfaces[1]);
    let promised = (raw.w, raw.h - 40).into();
    // The trimmed tile matches what retile promised: nothing to catch up,
    // and with no room to grow on this axis nothing changes either way.
    let changed = refuse(&mut layouts, &surfaces[1], (0, raw.h + 10), promised, &band);
    assert!(
        !changed,
        "a matching trimmed tile must not retile every commit"
    );
    // Untrimmed, the same promise would look stale and retile.
    assert!(refuse(
        &mut layouts,
        &surfaces[1],
        (0, raw.h - 20),
        promised,
        &untrimmed
    ));
}
