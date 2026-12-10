//! Engine switches with many windows on one workspace stay fast. Native
//! 0.92.65 took 660 ms to switch 100 windows from Scroll to Classic.

use super::super::floating_placement_test::Fixture;
use super::{run_isolated_in, two_output_fixture};
use crate::config::SpatialEngine;
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(super) const SCALE_CONFIG: &str = "engine = scroll\nwelcome_hint = false\nwater_effects = false\ngaps = 8\nanimations {\n enabled = false\n}\n";

/// One mapped test window: its wl_surface id and XDG minimum size.
#[derive(Clone, Copy)]
pub(super) struct Client {
    pub(super) id: u32,
    pub(super) min: (i32, i32),
}

pub(super) fn map_min(f: &mut Fixture, min: (i32, i32)) -> Client {
    let id = f.window_with("w", None, (400, 300), |f, id| {
        if min != (0, 0) {
            f.request(id + 2, 8, &[min.0 as u32, min.1 as u32], &[]);
        }
    });
    Client { id, min }
}

/// Answers every configure the way a terminal does: ack, then commit the
/// configured size grown to the window's own minimum. Repeats until the
/// compositor stops reconfiguring (each refusal of a too-small slot may make
/// Classic grow a split and retile) and returns how many rounds had
/// configures to answer; 16 means it never settled.
pub(super) fn settle(
    f: &mut Fixture,
    clients: &[Client],
    mut events: Vec<(u32, u16, Vec<u8>)>,
) -> usize {
    let by_toplevel: HashMap<u32, &Client> = clients.iter().map(|c| (c.id + 2, c)).collect();
    let by_xdg_surface: HashMap<u32, &Client> = clients.iter().map(|c| (c.id + 1, c)).collect();
    for round in 0..16 {
        // A client answers only the newest configure it has read.
        let mut sizes = HashMap::new();
        let mut latest: HashMap<u32, (&Client, u32)> = HashMap::new();
        for (object, opcode, body) in &events {
            if *opcode != 0 {
                continue;
            }
            if let Some(client) = by_toplevel.get(object) {
                let w = i32::from_ne_bytes(body[..4].try_into().unwrap());
                let h = i32::from_ne_bytes(body[4..8].try_into().unwrap());
                sizes.insert(client.id, (w, h));
            } else if let Some(client) = by_xdg_surface.get(object) {
                let serial = u32::from_ne_bytes(body[..4].try_into().unwrap());
                latest.insert(client.id, (client, serial));
            }
        }
        let mut serials: Vec<_> = latest.into_values().collect();
        serials.sort_by_key(|(client, _)| client.id);
        if serials.is_empty() {
            return round;
        }
        let mut next = Vec::new();
        for (answered, (client, serial)) in serials.into_iter().enumerate() {
            // Drain between batches so the socket buffer never fills.
            if answered % 16 == 15 {
                next.extend(f.dispatch());
            }
            let (w, h) = sizes.get(&client.id).copied().unwrap_or((400, 300));
            let size = (w.max(client.min.0).max(1), h.max(client.min.1).max(1));
            f.request(client.id + 1, 4, &[serial], &[]);
            f.request(client.id + 3, 2, &[size.0 as u32, size.1 as u32], &[]);
            f.request(client.id + 1, 3, &[0, 0, size.0 as u32, size.1 as u32], &[]);
            f.request(client.id, 6, &[], &[]);
        }
        next.extend(f.dispatch());
        events = next;
    }
    16
}

/// Switches engine, then lets every client answer; returns the switch time
/// and the time until the layout stopped changing.
fn timed_switch(f: &mut Fixture, clients: &[Client], to: SpatialEngine) -> (Duration, Duration) {
    let started = Instant::now();
    assert!(f.state.migrate_spatial_engine(to), "switch to {to:?}");
    let switched = started.elapsed();
    let events = f.dispatch();
    settle(f, clients, events);
    (switched, started.elapsed())
}

#[test]
fn many_window_engine_switches_stay_fast() {
    if run_isolated_in(
        module_path!(),
        "many_window_engine_switches_stay_fast",
        SCALE_CONFIG,
        "many-window switches checked",
    ) {
        return;
    }
    // Terminals such as kitty declare no minimum size, so every slot fits
    // and the fit search used to walk the whole tree at every split.
    for count in [100usize, 200] {
        let mut f = two_output_fixture();
        let clients: Vec<Client> = (0..count).map(|_| map_min(&mut f, (0, 0))).collect();
        let events = f.dispatch();
        settle(&mut f, &clients, events);
        let mut report = format!("{count} windows:");
        for to in [
            SpatialEngine::Classic,
            SpatialEngine::Scroll,
            SpatialEngine::Classic,
            SpatialEngine::Ocean,
            SpatialEngine::Classic,
        ] {
            let (switched, settled) = timed_switch(&mut f, &clients, to);
            report.push_str(&format!(" ->{to:?} {switched:.1?} (settled {settled:.1?})"));
            // A hang guard for slow debug CI; the work bound is pinned by
            // `one_pass_reads_each_client_minimum_once`.
            assert!(switched < Duration::from_secs(2), "{report}");
        }
        assert_eq!(
            f.state.spatial.workspaces.layout.window_count("A", 1),
            count
        );
        eprintln!("{report}");
    }
    println!("many-window switches checked");
}
