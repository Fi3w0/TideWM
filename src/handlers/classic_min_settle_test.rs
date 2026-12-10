//! Classic settles when tiles are smaller than their clients' minimum sizes.
//! Growing one refusing tile used to push another below its minimum, so a
//! crowded workspace was reconfigured every round, forever.

use super::super::floating_placement_test::Fixture;
use super::engine_switch_scale_test::{map_min, settle, Client, SCALE_CONFIG};
use super::{run_isolated_in, two_output_fixture};
use crate::config::SpatialEngine;

/// One frame from every client: it renders at its tile grown to its own
/// minimum and commits twice, because a refusal is judged against the
/// geometry the previous commit settled.
fn render_at_minimum(f: &mut Fixture, clients: &[Client]) -> Vec<(u32, u16, Vec<u8>)> {
    let mut events = Vec::new();
    for (index, client) in clients.iter().enumerate() {
        let tile = f.state.expected_tiled_size[&f.surface(client.id)];
        let w = tile.w.max(client.min.0) as u32;
        let h = tile.h.max(client.min.1) as u32;
        f.request(client.id + 3, 2, &[w, h], &[]);
        f.request(client.id + 1, 3, &[0, 0, w, h], &[]);
        f.request(client.id, 6, &[], &[]);
        f.request(client.id, 6, &[], &[]);
        if index % 16 == 15 {
            events.extend(f.dispatch());
        }
    }
    events.extend(f.dispatch());
    events
}

#[test]
fn classic_settles_when_minimums_cannot_all_fit() {
    if run_isolated_in(
        module_path!(),
        "classic_settles_when_minimums_cannot_all_fit",
        SCALE_CONFIG,
        "crowded minimums settled",
    ) {
        return;
    }
    for min in [(40, 30), (200, 100)] {
        let mut f = two_output_fixture();
        let clients: Vec<Client> = (0..100).map(|_| map_min(&mut f, min)).collect();
        let events = f.dispatch();
        settle(&mut f, &clients, events);
        assert!(f.state.migrate_spatial_engine(SpatialEngine::Classic));
        let events = f.dispatch();
        let mut rounds = settle(&mut f, &clients, events);
        // Then a few more frames, each client rendering at its minimum.
        for _ in 0..3 {
            let events = render_at_minimum(&mut f, &clients);
            rounds += settle(&mut f, &clients, events);
        }
        eprintln!("100 windows at minimum {min:?} settled after {rounds} rounds");
        assert!(rounds <= 4, "minimum {min:?}: {rounds} rounds");
    }
    println!("crowded minimums settled");
}

#[test]
fn a_raised_minimum_still_gets_its_room() {
    if run_isolated_in(
        module_path!(),
        "a_raised_minimum_still_gets_its_room",
        SCALE_CONFIG,
        "raised minimum got its room",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let first = map_min(&mut f, (0, 0));
    let second = map_min(&mut f, (0, 0));
    assert!(f.state.migrate_spatial_engine(SpatialEngine::Classic));
    let events = f.dispatch();
    settle(&mut f, &[first, second], events);
    let surface = f.surface(second.id);
    let slot = f.state.expected_tiled_size[&surface];
    assert!(
        slot.w < 800,
        "the side-by-side slot starts narrower: {slot:?}"
    );

    // The client raises its minimum past its slot and renders at it.
    f.request(second.id + 2, 8, &[800, 100], &[]);
    f.request(second.id + 3, 2, &[800, slot.h as u32], &[]);
    f.request(second.id + 1, 3, &[0, 0, 800, slot.h as u32], &[]);
    f.request(second.id, 6, &[], &[]);
    // Refusal is judged against the window's last settled geometry, so it
    // shows on the client's next frame.
    let mut events = f.dispatch();
    f.request(second.id, 6, &[], &[]);
    events.extend(f.dispatch());
    let raised = Client {
        id: second.id,
        min: (800, 100),
    };
    settle(&mut f, &[first, raised], events);
    let slot = f.state.expected_tiled_size[&surface];
    assert!(slot.w >= 800, "the tile grew to the new minimum: {slot:?}");
    println!("raised minimum got its room");
}

#[test]
fn a_grow_never_crushes_a_neighbour() {
    if run_isolated_in(
        module_path!(),
        "a_grow_never_crushes_a_neighbour",
        SCALE_CONFIG,
        "no neighbour crushed",
    ) {
        return;
    }
    // Six 300x200 minimums in a 1200x900 tree that lays the last two out
    // 134 px wide. Giving one of them 300 px would leave the other 1 px.
    let mut f = two_output_fixture();
    assert!(f.state.migrate_spatial_engine(SpatialEngine::Classic));
    let mut clients = Vec::new();
    for _ in 0..6 {
        clients.push(map_min(&mut f, (300, 200)));
        let events = f.dispatch();
        settle(&mut f, &clients, events);
    }
    let mut rounds = 0;
    for _ in 0..3 {
        let events = render_at_minimum(&mut f, &clients);
        rounds += settle(&mut f, &clients, events);
    }
    assert!(rounds <= 2, "{rounds} rounds");
    for client in &clients {
        let tile = f.state.expected_tiled_size[&f.surface(client.id)];
        assert!(tile.w >= 100 && tile.h >= 100, "a crushed tile: {tile:?}");
    }
    println!("no neighbour crushed");
}
