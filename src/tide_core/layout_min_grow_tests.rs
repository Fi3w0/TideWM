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

fn width_of(layouts: &Layouts, surface: &WlSurface) -> i32 {
    layouts
        .layout("out", 1, area(), 8)
        .into_iter()
        .find(|(window, _)| is_window(window, surface))
        .map(|(_, rect)| rect.size.w)
        .unwrap()
}

#[test]
fn a_grow_that_closes_the_gap_inset_is_kept() {
    // The layout makes room for the 700 px minimum before gaps are inset,
    // so the tile comes out 16 px short; the neighbour has slack to give.
    let (mut layouts, surfaces) = pair([(0, 0), (700, 1)]);
    let tile = width_of(&layouts, &surfaces[1]);
    assert_eq!(tile, 684);
    let grew = layouts.grow_for_client_minimum(
        "out",
        1,
        area(),
        8,
        &surfaces[1],
        Axis::Horizontal,
        f64::from(700 - tile),
    );
    assert!(grew);
    assert!(width_of(&layouts, &surfaces[1]) >= 700);
}

#[test]
fn a_grow_that_only_moves_the_shortfall_is_undone() {
    // Neither axis can hold both 700x500 minimums in 1200x900.
    let (mut layouts, surfaces) = pair([(700, 500), (700, 500)]);
    let before = layouts.ratio_at("out", 1, &[]);
    for surface in &surfaces {
        let tile = width_of(&layouts, surface);
        let grew = layouts.grow_for_client_minimum(
            "out",
            1,
            area(),
            8,
            surface,
            Axis::Horizontal,
            f64::from(700 - tile),
        );
        assert!(!grew);
        assert_eq!(layouts.ratio_at("out", 1, &[]), before);
    }
}

#[test]
fn a_raised_minimum_is_nearer_after_a_plain_retile() {
    let (layouts, surfaces) = pair([(0, 0), (700, 1)]);
    let promised = (592, 884).into();
    assert!(layouts.tile_nearer_minimum("out", 1, area(), 8, &surfaces[1], promised));
    let current = (width_of(&layouts, &surfaces[1]), 884).into();
    assert!(!layouts.tile_nearer_minimum("out", 1, area(), 8, &surfaces[1], current));
}
