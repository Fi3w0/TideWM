//! Classic tiles ignore client minimum sizes, like sway, i3 and Hyprland:
//! every tile gets its layout share, and a client that draws larger than its
//! tile is cut to it, on screen and for pointer input.

use super::super::floating_placement_test::Fixture;
use super::engine_switch_scale_test::{map_min, settle, Client, SCALE_CONFIG};
use super::{run_isolated_in, two_output_fixture};
use crate::config::{Direction, SpatialEngine};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::Resource;
use smithay::utils::{Logical, Point, Rectangle, Size, SERIAL_COUNTER};

const CLASSIC_CONFIG: &str =
    "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 8\nanimations {\n enabled = false\n}\n";

/// A 900 px minimum on the left, a window with none on the right, each
/// client drawing its tile grown to its own minimum. Returns the fixture,
/// both clients and how many rounds of configures that drawing caused.
fn wide_minimum_beside_a_plain_window() -> (Fixture, Client, Client, usize) {
    let mut f = two_output_fixture();
    let left = map_min(&mut f, (900, 100));
    let right = map_min(&mut f, (0, 0));
    let mut events = Vec::new();
    for client in [left, right] {
        let slot = f.state.expected_tiled_size[&f.surface(client.id)];
        let size = (slot.w.max(client.min.0), slot.h.max(client.min.1));
        events.extend(draw(&mut f, client, size));
    }
    let rounds = settle(&mut f, &[left, right], events);
    (f, left, right, rounds)
}

fn tile(f: &Fixture, surface: &WlSurface) -> Rectangle<i32, Logical> {
    let window = f.state.mapped_toplevel_window(surface).unwrap();
    let location = f.state.space.element_location(&window).unwrap();
    Rectangle::new(location, f.state.expected_tiled_size[surface])
}

/// One more frame from `client` at `size`, committed twice because a
/// refusal is judged against the geometry the previous commit settled.
fn draw(f: &mut Fixture, client: Client, size: (i32, i32)) -> Vec<(u32, u16, Vec<u8>)> {
    let (w, h) = (size.0 as u32, size.1 as u32);
    f.request(client.id + 3, 2, &[w, h], &[]);
    f.request(client.id + 1, 3, &[0, 0, w, h], &[]);
    f.request(client.id, 6, &[], &[]);
    let mut events = f.dispatch();
    f.request(client.id, 6, &[], &[]);
    events.extend(f.dispatch());
    events
}

#[test]
fn classic_tiles_ignore_client_minimums() {
    if run_isolated_in(
        module_path!(),
        "classic_tiles_ignore_client_minimums",
        CLASSIC_CONFIG,
        "client minimums ignored",
    ) {
        return;
    }
    let (mut f, left, right, rounds) = wide_minimum_beside_a_plain_window();
    let (a, b) = (f.surface(left.id), f.surface(right.id));
    let (left_tile, right_tile) = (tile(&f, &a), tile(&f, &b));
    assert_eq!(rounds, 0, "drawing past the tile retiles nothing");
    assert_eq!(left_tile.size, right_tile.size, "equal shares");
    assert!(left_tile.size.w < 900, "{left_tile:?}");
    let window = f.state.mapped_toplevel_window(&a).unwrap();
    assert_eq!(
        window.geometry().size.w,
        900,
        "the client draws its minimum"
    );

    // The client keeps drawing at its minimum, longer than the refusal
    // window that floats tile-averse clients. Nothing retiles or floats.
    let size = (900, left_tile.size.h);
    for _ in 0..4 {
        let events = draw(&mut f, left, size);
        assert_eq!(settle(&mut f, &[left, right], events), 0, "no configure");
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(
        f.state.spatial.workspaces.layout.contains(&a),
        "still tiled"
    );
    assert!(!f.state.flutter_floated.contains(&a));
    assert_eq!(tile(&f, &a), left_tile);
    assert_eq!(tile(&f, &b), right_tile);
    println!("client minimums ignored");
}

#[test]
fn an_oversized_client_is_cut_to_its_tile() {
    if run_isolated_in(
        module_path!(),
        "an_oversized_client_is_cut_to_its_tile",
        CLASSIC_CONFIG,
        "oversized client cut to its tile",
    ) {
        return;
    }
    let (mut f, left, right, _) = wide_minimum_beside_a_plain_window();
    let (a, b) = (f.surface(left.id), f.surface(right.id));
    let (left_tile, right_tile) = (tile(&f, &a), tile(&f, &b));
    // The oversized window on top, so its excess lies over its neighbour.
    let window = f.state.mapped_toplevel_window(&a).unwrap();
    f.state.space.raise_element(&window, false);

    let output = f
        .state
        .space
        .outputs()
        .find(|output| output.name() == "A")
        .cloned()
        .unwrap();
    // The backend loop refreshes output membership before each frame.
    f.state.space.refresh();
    let placements = f.state.render_placements(&output).unwrap();
    let placement = |surface: &WlSurface| {
        placements
            .iter()
            .find(|placement| placement.surface() == Some(surface))
            .unwrap()
    };
    let still = None;
    let (oversized, plain) = (placement(&a), placement(&b));
    assert_eq!(oversized.tile, Some(left_tile.size));
    assert_eq!(
        oversized.frame_size(still),
        left_tile.size,
        "frame at the tile"
    );
    let origin = Point::from((10, 20));
    // Cut on the axis where it is larger (width), whole on the other.
    let crop = oversized.tile_crop(still, origin, 1.5).unwrap();
    assert_eq!(crop.loc.x, 15);
    assert_eq!(
        crop.size.w,
        (f64::from(left_tile.size.w) * 1.5).round() as i32
    );
    assert!(
        crop.loc.y < -1_000_000 && crop.loc.y + crop.size.h > 1_000_000,
        "no cut on a fitting axis: {crop:?}"
    );
    // An animation cuts the same way: the oversized axis is cropped to the
    // animated size and never rescaled, the other axis scales as usual.
    let drawn = window.geometry().size;
    let resizing = Some(Size::from((700.4, 400.4)));
    let fit = oversized.tile_fit(resizing);
    assert_eq!(fit.frame, Size::from((700, 400)));
    assert_eq!(fit.cut, (true, false));
    assert_eq!(fit.scale.0, 1.0, "the cut axis is not squashed");
    assert!((fit.scale.1 - 400.0 / f64::from(drawn.h)).abs() < 1e-9);
    assert_eq!(fit.source, Size::from((700, drawn.h)));
    let crop = oversized.tile_crop(resizing, origin, 1.0).unwrap();
    assert_eq!((crop.loc.x, crop.size.w), (10, 700));
    // An animated size past the buffer shows the buffer, not more.
    let growing = Some(Size::from((1500.0, 400.0)));
    assert_eq!(oversized.frame_size(growing).w, drawn.w);
    // A window with an empty tile is not cut at all.
    let mut degenerate = oversized.clone();
    degenerate.tile = Some(Size::from((0, 0)));
    assert_eq!(degenerate.frame_size(still), drawn);
    assert_eq!(degenerate.tile_crop(still, origin, 1.0), None);
    assert_eq!(plain.tile, Some(right_tile.size));
    assert_eq!(plain.frame_size(still), right_tile.size);
    assert_eq!(
        plain.tile_crop(still, origin, 1.0),
        None,
        "a fitting client is whole"
    );

    // The pointer over the neighbour's tile reaches the neighbour, though
    // the oversized buffer above extends there.
    let y = f64::from(left_tile.loc.y + left_tile.size.h / 2);
    let over_excess = Point::from((f64::from(right_tile.loc.x + 20), y));
    assert!(f64::from(left_tile.loc.x + 900) > over_excess.x);
    let hit = |f: &Fixture, pos: Point<f64, Logical>| {
        f.state
            .surface_under(pos)
            .map(|(surface, _)| surface.id().protocol_id())
    };
    assert_eq!(hit(&f, over_excess), Some(right.id));
    assert_eq!(
        f.state
            .window_under(over_excess)
            .map(|(window, _)| { window.toplevel().unwrap().wl_surface().id().protocol_id() }),
        Some(right.id)
    );
    let inside = Point::from((f64::from(left_tile.loc.x + 20), y));
    assert_eq!(hit(&f, inside), Some(left.id));
    println!("oversized client cut to its tile");
}

#[test]
fn keyboard_resize_passes_a_client_minimum() {
    if run_isolated_in(
        module_path!(),
        "keyboard_resize_passes_a_client_minimum",
        CLASSIC_CONFIG,
        "keyboard resize passed the minimum",
    ) {
        return;
    }
    let (mut f, left, right, _) = wide_minimum_beside_a_plain_window();
    let a = f.surface(left.id);
    f.state
        .focus_window(Some(a.clone()), SERIAL_COUNTER.next_serial());
    let mut width = tile(&f, &a).size.w;
    for _ in 0..3 {
        f.state.keyboard_resize(Direction::Left);
        let events = f.dispatch();
        settle(&mut f, &[left, right], events);
        let next = tile(&f, &a).size.w;
        assert!(
            next < width,
            "the tile shrinks past the minimum: {next} < {width}"
        );
        width = next;
    }
    println!("keyboard resize passed the minimum");
}

#[test]
fn a_hundred_windows_with_big_minimums_settle_in_one_round() {
    if run_isolated_in(
        module_path!(),
        "a_hundred_windows_with_big_minimums_settle_in_one_round",
        SCALE_CONFIG,
        "crowded minimums settled in one round",
    ) {
        return;
    }
    let mut plain: Option<Vec<Size<i32, Logical>>> = None;
    for min in [(200, 100), (900, 700)] {
        let mut f = two_output_fixture();
        let clients: Vec<Client> = (0..100).map(|_| map_min(&mut f, min)).collect();
        let events = f.dispatch();
        settle(&mut f, &clients, events);
        assert!(f.state.migrate_spatial_engine(SpatialEngine::Classic));
        let events = f.dispatch();
        let rounds = settle(&mut f, &clients, events);
        assert_eq!(rounds, 1, "minimum {min:?}: the switch is one round");

        let tiles: Vec<_> = clients
            .iter()
            .map(|client| f.state.expected_tiled_size[&f.surface(client.id)])
            .collect();
        let crowded = tiles.iter().filter(|t| t.w < min.0 || t.h < min.1).count();
        assert!(crowded > 50, "minimum {min:?}: {crowded} tiles under it");
        // The shares are the same whatever the clients declare.
        match &plain {
            Some(plain) => assert_eq!(&tiles, plain, "minimum {min:?} grew a tile"),
            None => plain = Some(tiles.clone()),
        }
        // Frames drawn at the minimum, as a terminal does, change nothing.
        for _ in 0..3 {
            let mut events = Vec::new();
            for (index, client) in clients.iter().enumerate() {
                events.extend(draw(&mut f, *client, min));
                if index % 16 == 15 {
                    events.extend(f.dispatch());
                }
            }
            assert_eq!(settle(&mut f, &clients, events), 0, "minimum {min:?}");
        }
        let after: Vec<_> = clients
            .iter()
            .map(|client| f.state.expected_tiled_size[&f.surface(client.id)])
            .collect();
        assert_eq!(tiles, after, "minimum {min:?}: tiles are stable");
    }
    println!("crowded minimums settled in one round");
}

#[test]
fn floating_windows_still_honour_client_minimums() {
    if run_isolated_in(
        module_path!(),
        "floating_windows_still_honour_client_minimums",
        CLASSIC_CONFIG,
        "floating minimums honoured",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let wide = map_min(&mut f, (1500, 100));
    let surface = f.surface(wide.id);
    let tiled = f.state.expected_tiled_size[&surface];
    assert!(tiled.w < 1500, "the tile ignores the minimum: {tiled:?}");
    f.state.toggle_floating(&surface);
    let clamped = f
        .state
        .floating_size_constraints_for(&surface)
        .clamp((300, 200).into());
    assert!(
        clamped.w >= 1500 && clamped.h >= 100,
        "floating keeps the minimum: {clamped:?}"
    );
    println!("floating minimums honoured");
}

#[test]
fn a_fitting_window_keeps_input_over_its_margins() {
    if run_isolated_in(
        module_path!(),
        "a_fitting_window_keeps_input_over_its_margins",
        CLASSIC_CONFIG,
        "margins keep input",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let client = map_min(&mut f, (0, 0));
    let surface = f.surface(client.id);
    let tile = f.state.expected_tiled_size[&surface];
    // A surface the size of the tile whose window geometry leaves a 10 px
    // margin all round (client-side shadow): the window fits its tile.
    let (w, h) = (tile.w as u32, tile.h as u32);
    f.request(client.id + 3, 2, &[w, h], &[]);
    f.request(client.id + 1, 3, &[10, 10, w - 20, h - 20], &[]);
    f.request(client.id, 6, &[], &[]);
    f.request(client.id, 6, &[], &[]);
    f.dispatch();
    let window = f.state.mapped_toplevel_window(&surface).unwrap();
    assert_eq!(
        window.geometry().size,
        Size::from((tile.w - 20, tile.h - 20))
    );
    let origin = f.state.space.element_location(&window).unwrap();
    let hit = |f: &Fixture, pos: Point<f64, Logical>| {
        f.state
            .surface_under(pos)
            .map(|(surface, _)| surface.id().protocol_id())
    };
    let y = f64::from(origin.y + 40);
    for margin_x in [-5, tile.w - 20 + 5] {
        let pos = Point::from((f64::from(origin.x + margin_x), y));
        assert_eq!(hit(&f, pos), Some(client.id), "margin at {pos:?}");
    }
    let output = f.state.space.outputs().next().cloned().unwrap();
    f.state.space.refresh();
    let placements = f.state.render_placements(&output).unwrap();
    let placement = placements
        .iter()
        .find(|placement| placement.surface() == Some(&surface))
        .unwrap();
    assert!(!placement.is_clipped());
    assert_eq!(placement.tile_crop(None, Point::from((0, 0)), 1.0), None);
    println!("margins keep input");
}

#[test]
fn crowded_tiles_never_configure_zero() {
    if run_isolated_in(
        module_path!(),
        "crowded_tiles_never_configure_zero",
        SCALE_CONFIG,
        "crowded configures stay positive",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let clients: Vec<Client> = (0..300).map(|_| map_min(&mut f, (0, 0))).collect();
    let events = f.dispatch();
    settle(&mut f, &clients, events);
    assert!(f.state.migrate_spatial_engine(SpatialEngine::Classic));
    let events = f.dispatch();
    settle(&mut f, &clients, events);
    let mut smallest = i32::MAX;
    for client in &clients {
        let surface = f.surface(client.id);
        let window = f.state.mapped_toplevel_window(&surface).unwrap();
        let configured = window
            .toplevel()
            .unwrap()
            .with_pending_state(|state| state.size)
            .expect("a tile configures a size");
        assert!(configured.w >= 1 && configured.h >= 1, "{configured:?}");
        assert_eq!(configured, f.state.expected_tiled_size[&surface]);
        smallest = smallest.min(configured.w.min(configured.h));
    }
    eprintln!("300 windows: smallest tile side {smallest}");

    // A tile promising no area is not a tile to cut to: the client keeps
    // what it drew instead of showing a one pixel sliver.
    let surface = f.surface(clients[0].id);
    f.state
        .expected_tiled_size
        .insert(surface.clone(), Size::from((0, 0)));
    assert_eq!(f.state.classic_tile_size(&surface), None);
    println!("crowded configures stay positive");
}
