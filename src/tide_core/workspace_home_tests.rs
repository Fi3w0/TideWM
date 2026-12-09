use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::workspace_home::*;

/// Minimal slot simulator matching how the compositor migrates workspaces on
/// output disconnect and brings them back on reconnect.
struct World {
    homes: WorkspaceHomes<&'static str>,
    windows: HashMap<&'static str, (String, u32)>,
    active_views: HashMap<String, u32>,
}

impl World {
    fn new() -> Self {
        Self {
            homes: WorkspaceHomes::default(),
            windows: HashMap::new(),
            active_views: HashMap::new(),
        }
    }

    fn add_output(&mut self, output: &str, active_view: u32) {
        self.active_views.insert(output.to_string(), active_view);
    }

    fn place(&mut self, window: &'static str, output: &str, slot: u32) {
        self.windows.insert(window, (output.to_string(), slot));
    }

    fn remove_window(&mut self, window: &'static str) {
        self.windows.remove(window);
    }

    fn windows_at(&self, output: &str, slot: u32) -> Vec<&'static str> {
        let mut found: Vec<&'static str> = self
            .windows
            .iter()
            .filter(|(_, (out, num))| out == output && *num == slot)
            .map(|(&win, _)| win)
            .collect();
        found.sort_unstable();
        found
    }

    fn next_slot_on(&self, output: &str, preferred: u32) -> u32 {
        let occupied: BTreeSet<u32> = self
            .windows
            .values()
            .filter(|(out, _)| out == output)
            .map(|(_, slot)| *slot)
            .collect();
        if !occupied.contains(&preferred) {
            return preferred;
        }
        (1..)
            .find(|slot| !occupied.contains(slot))
            .expect("unbounded slot search")
    }

    fn unplug(&mut self, output: &str, identity: OutputIdentity, fallback: &str) {
        let view = self.active_views.remove(output).unwrap_or(1);
        self.homes.record_departure(identity.clone(), view);
        if let Some(&fallback_view) = self.active_views.get(fallback) {
            self.homes.note_fallback_view(fallback, fallback_view);
        }

        let mut by_slot: BTreeMap<u32, Vec<&'static str>> = BTreeMap::new();
        for (&win, (out, slot)) in &self.windows {
            if out == output {
                by_slot.entry(*slot).or_default().push(win);
            }
        }
        for (number, mut members) in by_slot {
            members.sort_unstable();
            let dest_slot = self.next_slot_on(fallback, number);
            let home = identity.clone();
            self.homes.displace(home, number, members.clone());
            for win in members {
                let dest = (fallback.to_string(), dest_slot);
                self.windows.insert(win, dest);
            }
        }
    }

    fn plug(&mut self, identity: &OutputIdentity, name: &str) -> Vec<Returning<&'static str>> {
        self.plug_inner(identity, name, false)
    }

    fn plug_whole_slots(
        &mut self,
        identity: &OutputIdentity,
        name: &str,
    ) -> Vec<Returning<&'static str>> {
        self.plug_inner(identity, name, true)
    }

    fn plug_inner(
        &mut self,
        identity: &OutputIdentity,
        name: &str,
        move_whole_slot: bool,
    ) -> Vec<Returning<&'static str>> {
        let before: BTreeSet<&'static str> = self.windows.keys().copied().collect();
        let restored_view = self.homes.take_departed_view(identity).unwrap_or(1);
        self.active_views.insert(name.to_string(), restored_view);

        let windows = &self.windows;
        let locate = |win: &&'static str| windows.get(win).cloned();
        let returning = self.homes.take_returning(identity, name, locate);

        let mut claimed = BTreeSet::new();
        for item in &returning {
            assert!(
                claimed.insert(item.number),
                "duplicate returning number {} on {name}",
                item.number
            );
            if move_whole_slot {
                let slot_windows = self.windows_at(&item.output, item.slot);
                for win in slot_windows {
                    let dest = (name.to_string(), item.number);
                    self.windows.insert(win, dest);
                }
            } else {
                for &win in &item.members {
                    let dest = (name.to_string(), item.number);
                    self.windows.insert(win, dest);
                }
            }
        }

        let after: BTreeSet<&'static str> = self.windows.keys().copied().collect();
        assert_eq!(before, after, "windows must not be lost or duplicated");
        returning
    }
}

#[test]
fn unplug_and_replug_three_cycles_restores_slots_and_view() {
    let mut world = World::new();
    let home_id = OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-100"));

    world.add_output("DP-1", 2);
    world.add_output("HDMI-A-1", 1);
    world.place("a1", "DP-1", 1);
    world.place("a2", "DP-1", 1);
    world.place("a3", "DP-1", 2);
    world.place("f1", "HDMI-A-1", 1);

    for _ in 0..3 {
        world.unplug("DP-1", home_id.clone(), "HDMI-A-1");
        assert_eq!(world.homes.fallback_view("HDMI-A-1"), Some(1));
        assert_eq!(world.windows_at("HDMI-A-1", 1), ["f1"]);
        assert_eq!(world.windows_at("HDMI-A-1", 2), ["a1", "a2"]);
        assert_eq!(world.windows_at("HDMI-A-1", 3), ["a3"]);

        let returned = world.plug(&home_id, "DP-1");
        assert_eq!(returned.len(), 2);
        assert_eq!(world.windows.len(), 4);
        assert_eq!(world.windows_at("DP-1", 1), ["a1", "a2"]);
        assert_eq!(world.windows_at("DP-1", 2), ["a3"]);
        assert_eq!(world.windows_at("HDMI-A-1", 1), ["f1"]);
        assert_eq!(world.active_views.get("DP-1"), Some(&2));
        world.homes.clear_fallback_view("HDMI-A-1");
    }
}

#[test]
fn two_outputs_unplugged_replug_in_either_order_returns_only_own_workspaces() {
    let id_a = OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-A"));
    let id_b = OutputIdentity::new("DP-2", "LG", "27GL850", Some("SN-B"));

    for reverse_order in [true, false] {
        let mut world = World::new();
        world.add_output("DP-1", 2);
        world.add_output("DP-2", 3);
        world.add_output("HDMI-A-1", 1);
        world.place("a1", "DP-1", 1);
        world.place("a2", "DP-1", 2);
        world.place("b1", "DP-2", 1);
        world.place("b2", "DP-2", 3);
        world.place("f1", "HDMI-A-1", 1);

        world.unplug("DP-1", id_a.clone(), "HDMI-A-1");
        world.unplug("DP-2", id_b.clone(), "HDMI-A-1");

        if reverse_order {
            world.plug(&id_b, "DP-2");
            assert_eq!(world.windows_at("DP-2", 1), ["b1"]);
            assert_eq!(world.windows_at("DP-2", 3), ["b2"]);
            assert_eq!(world.active_views.get("DP-2"), Some(&3));
            // A's workspaces must remain on the fallback until A returns.
            assert_eq!(
                world.windows.get("a1").map(|(o, _)| o.as_str()),
                Some("HDMI-A-1")
            );
            assert_eq!(
                world.windows.get("a2").map(|(o, _)| o.as_str()),
                Some("HDMI-A-1")
            );

            world.plug(&id_a, "DP-1");
            assert_eq!(world.windows_at("DP-1", 1), ["a1"]);
            assert_eq!(world.windows_at("DP-1", 2), ["a2"]);
            assert_eq!(world.active_views.get("DP-1"), Some(&2));
        } else {
            world.plug(&id_a, "DP-1");
            assert_eq!(world.windows_at("DP-1", 1), ["a1"]);
            assert_eq!(world.windows_at("DP-1", 2), ["a2"]);
            assert_eq!(world.active_views.get("DP-1"), Some(&2));
            // B's workspaces must remain on the fallback until B returns.
            assert_eq!(
                world.windows.get("b1").map(|(o, _)| o.as_str()),
                Some("HDMI-A-1")
            );
            assert_eq!(
                world.windows.get("b2").map(|(o, _)| o.as_str()),
                Some("HDMI-A-1")
            );

            world.plug(&id_b, "DP-2");
            assert_eq!(world.windows_at("DP-2", 1), ["b1"]);
            assert_eq!(world.windows_at("DP-2", 3), ["b2"]);
            assert_eq!(world.active_views.get("DP-2"), Some(&3));
        }

        assert_eq!(world.windows_at("HDMI-A-1", 1), ["f1"]);
        assert_eq!(world.windows.len(), 5);
    }
}

#[test]
fn cascading_unplug_preserves_older_home_when_fallback_also_vanishes() {
    let mut world = World::new();
    let id_a = OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-A"));
    let id_b = OutputIdentity::new("DP-2", "LG", "27GL850", Some("SN-B"));

    world.add_output("DP-1", 1);
    world.add_output("DP-2", 2);
    world.add_output("HDMI-A-1", 1);
    world.place("a1", "DP-1", 1);
    world.place("a2", "DP-1", 2);
    world.place("b1", "DP-2", 1);
    world.place("c1", "HDMI-A-1", 1);

    // A unplugs onto B, then B unplugs onto C.
    world.unplug("DP-1", id_a.clone(), "DP-2");
    assert_eq!(world.homes.home_of(&"a1"), Some(&id_a));

    world.unplug("DP-2", id_b.clone(), "HDMI-A-1");
    assert_eq!(world.homes.home_of(&"a1"), Some(&id_a));
    assert_eq!(world.homes.home_of(&"a2"), Some(&id_a));
    assert_eq!(world.homes.home_of(&"b1"), Some(&id_b));

    // Replug A: only A's workspaces return; B's stay on C.
    world.plug(&id_a, "DP-1");
    assert_eq!(world.windows_at("DP-1", 1), ["a1"]);
    assert_eq!(world.windows_at("DP-1", 2), ["a2"]);
    assert_eq!(
        world.windows.get("b1").map(|(o, _)| o.as_str()),
        Some("HDMI-A-1")
    );
    assert_eq!(world.windows_at("HDMI-A-1", 1), ["c1"]);

    // Replug B: B's workspace returns; C keeps its own.
    world.plug(&id_b, "DP-2");
    assert_eq!(world.windows_at("DP-2", 1), ["b1"]);
    assert_eq!(world.windows_at("HDMI-A-1", 1), ["c1"]);
}

#[test]
fn replug_same_monitor_on_different_connector_returns_to_new_connector() {
    let mut world = World::new();
    let old_id = OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-42"));
    let moved_id = OutputIdentity::new("DP-3", "dell", "u2720q", Some("sn-42"));

    world.add_output("DP-1", 4);
    world.add_output("HDMI-A-1", 1);
    world.place("a1", "DP-1", 1);
    world.place("a2", "DP-1", 4);
    world.place("f1", "HDMI-A-1", 1);

    world.unplug("DP-1", old_id, "HDMI-A-1");
    let returned = world.plug(&moved_id, "DP-3");

    assert_eq!(returned.len(), 2);
    assert_eq!(world.windows_at("DP-3", 1), ["a1"]);
    assert_eq!(world.windows_at("DP-3", 4), ["a2"]);
    assert_eq!(world.active_views.get("DP-3"), Some(&4));
    assert_eq!(world.windows_at("HDMI-A-1", 1), ["f1"]);
}

#[test]
fn different_monitor_on_same_connector_does_not_claim_and_no_serial_matches_connector() {
    let mut world = World::new();
    let old_id = OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-OLD"));
    let other_id = OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-NEW"));

    world.add_output("DP-1", 3);
    world.add_output("HDMI-A-1", 1);
    world.place("a1", "DP-1", 1);
    world.place("f1", "HDMI-A-1", 1);

    world.unplug("DP-1", old_id.clone(), "HDMI-A-1");

    // Different serial on the same port must not recall the displaced set.
    let returned = world.plug(&other_id, "DP-1");
    assert!(returned.is_empty());
    assert_eq!(world.active_views.get("DP-1"), Some(&1));
    assert_eq!(world.homes.home_of(&"a1"), Some(&old_id));
    assert_eq!(world.windows_at("HDMI-A-1", 2), ["a1"]);

    // No-serial monitors match by connector only.
    let no_serial_dp4 = OutputIdentity::new("DP-4", "Generic", "Panel", None);
    let no_serial_dp5 = OutputIdentity::new("DP-5", "Generic", "Panel", None);
    world.add_output("DP-4", 2);
    world.place("n1", "DP-4", 2);
    world.unplug("DP-4", no_serial_dp4.clone(), "HDMI-A-1");

    let wrong_port = world.plug(&no_serial_dp5, "DP-5");
    assert!(wrong_port.is_empty());
    assert_eq!(world.homes.home_of(&"n1"), Some(&no_serial_dp4));

    let same_port = world.plug(&no_serial_dp4, "DP-4");
    assert_eq!(same_port.len(), 1);
    assert_eq!(world.windows_at("DP-4", 2), ["n1"]);
    assert_eq!(world.active_views.get("DP-4"), Some(&2));
}

#[test]
fn fallback_created_workspace_stays_put_and_extra_window_needs_whole_slot_move() {
    // Displaced member lists are only used to locate the workspace's current
    // slot on reconnect. A window opened in that slot while displaced is not in
    // `Returning::members`, so it returns only when the caller moves the whole
    // slot `(item.output, item.slot)`.
    let home_id = OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-1"));

    // Part 1: moving only `Returning::members` leaves the extra window behind.
    let mut member_only = World::new();
    member_only.add_output("DP-1", 1);
    member_only.add_output("HDMI-A-1", 1);
    member_only.place("a1", "DP-1", 1);
    member_only.place("f1", "HDMI-A-1", 1);

    member_only.unplug("DP-1", home_id.clone(), "HDMI-A-1");
    assert_eq!(member_only.windows_at("HDMI-A-1", 2), ["a1"]);
    // Create a new workspace on fallback and open an extra window in the displaced slot.
    member_only.place("f_new", "HDMI-A-1", 5);
    member_only.place("extra", "HDMI-A-1", 2);

    let returned = member_only.plug(&home_id, "DP-1");
    assert_eq!(
        returned,
        [Returning {
            number: 1,
            output: "HDMI-A-1".to_string(),
            slot: 2,
            members: vec!["a1"],
        }]
    );
    assert_eq!(member_only.windows_at("DP-1", 1), ["a1"]);
    assert_eq!(member_only.windows_at("HDMI-A-1", 2), ["extra"]);
    assert_eq!(member_only.windows_at("HDMI-A-1", 5), ["f_new"]);

    // Part 2: a caller that moves the whole located slot brings `extra` home
    // too, while the workspace created on the fallback stays put.
    let mut whole_slot = World::new();
    whole_slot.add_output("DP-1", 1);
    whole_slot.add_output("HDMI-A-1", 1);
    whole_slot.place("a1", "DP-1", 1);
    whole_slot.place("f1", "HDMI-A-1", 1);

    whole_slot.unplug("DP-1", home_id.clone(), "HDMI-A-1");
    whole_slot.place("f_new", "HDMI-A-1", 5);
    whole_slot.place("extra", "HDMI-A-1", 2);

    whole_slot.plug_whole_slots(&home_id, "DP-1");
    assert_eq!(whole_slot.windows_at("DP-1", 1), ["a1", "extra"]);
    assert_eq!(whole_slot.windows_at("HDMI-A-1", 1), ["f1"]);
    assert_eq!(whole_slot.windows_at("HDMI-A-1", 5), ["f_new"]);
}

#[test]
fn forget_drops_moved_workspaces_and_keeps_unforgotten_members() {
    let mut world = World::new();
    let home_id = OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-7"));

    world.add_output("DP-1", 1);
    world.add_output("HDMI-A-1", 1);
    world.place("a1", "DP-1", 1);
    world.place("a2", "DP-1", 1);
    world.place("b1", "DP-1", 2);
    world.place("b2", "DP-1", 2);
    world.place("f1", "HDMI-A-1", 1);

    world.unplug("DP-1", home_id.clone(), "HDMI-A-1");

    // User explicitly adopts workspace 1 and moves b1 out of workspace 2.
    world.homes.forget(&["a1", "a2"]);
    world.homes.forget(&["b1"]);
    assert_eq!(world.homes.home_of(&"a1"), None);
    assert_eq!(world.homes.home_of(&"a2"), None);
    assert_eq!(world.homes.home_of(&"b1"), None);
    assert_eq!(world.homes.home_of(&"b2"), Some(&home_id));

    let returned = world.plug(&home_id, "DP-1");
    assert_eq!(returned.len(), 1);
    assert_eq!(returned[0].number, 2);
    assert_eq!(returned[0].members, ["b2"]);
    assert_eq!(world.windows_at("DP-1", 2), ["b2"]);
    assert_eq!(world.windows_at("HDMI-A-1", 2), ["a1", "a2"]);
    assert_eq!(world.windows_at("HDMI-A-1", 3), ["b1"]);
}

#[test]
fn closed_and_already_home_members_are_dropped_on_return() {
    let mut world = World::new();
    let home_id = OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-8"));

    world.add_output("DP-1", 1);
    world.add_output("HDMI-A-1", 1);
    world.place("gone1", "DP-1", 1);
    world.place("gone2", "DP-1", 1);
    world.place("closed", "DP-1", 2);
    world.place("alive", "DP-1", 2);
    world.place("already1", "DP-1", 3);
    world.place("already2", "DP-1", 3);
    world.place("already_part", "DP-1", 4);
    world.place("still_away", "DP-1", 4);
    world.place("f1", "HDMI-A-1", 1);

    world.unplug("DP-1", home_id.clone(), "HDMI-A-1");

    // Close all of ws 1 and one member of ws 2.
    world.remove_window("gone1");
    world.remove_window("gone2");
    world.remove_window("closed");

    // Simulate ws 3 and one member of ws 4 already living on the arrived output.
    world.place("already1", "DP-1", 9);
    world.place("already2", "DP-1", 9);
    world.place("already_part", "DP-1", 8);

    let returned = world.plug(&home_id, "DP-1");
    assert_eq!(returned.len(), 2);
    assert_eq!(returned[0].number, 2);
    assert_eq!(returned[0].members, ["alive"]);
    assert_eq!(returned[1].number, 4);
    assert_eq!(returned[1].members, ["still_away"]);

    // Already-home members stayed where they were and were not moved again.
    assert_eq!(world.windows_at("DP-1", 9), ["already1", "already2"]);
    assert_eq!(world.windows_at("DP-1", 8), ["already_part"]);
    assert_eq!(world.windows_at("DP-1", 2), ["alive"]);
    assert_eq!(world.windows_at("DP-1", 4), ["still_away"]);
    assert_eq!(world.homes.home_of(&"gone1"), None);
    assert_eq!(world.homes.home_of(&"already1"), None);
}

#[test]
fn output_identity_matches_table() {
    // Verify serial normalisation first.
    for raw in [
        None,
        Some(""),
        Some("   "),
        Some("Unknown"),
        Some("UNKNOWN"),
        Some("unknown"),
    ] {
        let id = OutputIdentity::new("DP-1", "Dell", "U2720Q", raw);
        assert_eq!(
            id.serial, None,
            "raw serial {raw:?} should normalise to None"
        );
    }
    let known = OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-123"));
    assert_eq!(known.serial.as_deref(), Some("SN-123"));

    let cases = [
        (
            "same monitor, same port",
            OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-1")),
            OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-1")),
            true,
        ),
        (
            "same monitor on different port, ASCII case-insensitive",
            OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-1")),
            OutputIdentity::new("DP-3", "dell", "u2720q", Some("sn-1")),
            true,
        ),
        (
            "veto: different serial on same port",
            OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-1")),
            OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-2")),
            false,
        ),
        (
            "veto: different model on same port with known serials",
            OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-1")),
            OutputIdentity::new("DP-1", "Dell", "U3223QE", Some("SN-1")),
            false,
        ),
        (
            "veto: different make on same port with known serials",
            OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-1")),
            OutputIdentity::new("DP-1", "LG", "U2720Q", Some("SN-1")),
            false,
        ),
        (
            "Unknown and empty serials fall back to connector match",
            OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("Unknown")),
            OutputIdentity::new("DP-1", "LG", "27GL850", Some("")),
            true,
        ),
        (
            "no serials on different ports do not match",
            OutputIdentity::new("DP-1", "Dell", "U2720Q", None),
            OutputIdentity::new("DP-2", "Dell", "U2720Q", Some("unknown")),
            false,
        ),
        (
            "one serial known and one missing falls back to connector",
            OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-1")),
            OutputIdentity::new("DP-1", "Dell", "U2720Q", None),
            true,
        ),
        (
            "one serial known and one missing on different ports fails",
            OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-1")),
            OutputIdentity::new("DP-2", "Dell", "U2720Q", None),
            false,
        ),
        (
            "connector-only matches same connector",
            OutputIdentity::connector_only("VIRTUAL-1"),
            OutputIdentity::connector_only("VIRTUAL-1"),
            true,
        ),
        (
            "connector-only rejects different connector",
            OutputIdentity::connector_only("VIRTUAL-1"),
            OutputIdentity::connector_only("VIRTUAL-2"),
            false,
        ),
        (
            "connector-only matches serial-less physical output on same connector",
            OutputIdentity::connector_only("DP-1"),
            OutputIdentity::new("DP-1", "Generic", "Panel", None),
            true,
        ),
    ];

    for (label, left, right, expected) in cases {
        assert_eq!(left.matches(&right), expected, "forward: {label}");
        assert_eq!(right.matches(&left), expected, "reverse: {label}");
    }
}

#[test]
fn caps_bound_departed_and_displaced_memory() {
    let mut homes: WorkspaceHomes<u32> = WorkspaceHomes::default();

    // Departed cap: record MAX_DEPARTED + 5 unique outputs; oldest 5 drop.
    let total_departed = MAX_DEPARTED + 5;
    for i in 0..total_departed {
        let name = format!("OUT-{i}");
        homes.record_departure(OutputIdentity::connector_only(&name), i as u32 + 1);
    }
    for i in 0..5 {
        let name = format!("OUT-{i}");
        let id = OutputIdentity::connector_only(&name);
        assert_eq!(homes.departed_identity(&name), None);
        assert_eq!(homes.take_departed_view(&id), None);
    }
    // Re-recording an existing entry updates its view without evicting others.
    let refreshed = OutputIdentity::connector_only("OUT-5");
    homes.record_departure(refreshed.clone(), 99);
    assert!(homes.departed_identity("OUT-6").is_some());
    assert_eq!(homes.take_departed_view(&refreshed), Some(99));
    for i in 6..total_departed {
        let name = format!("OUT-{i}");
        let id = OutputIdentity::connector_only(&name);
        assert_eq!(homes.departed_identity(&name), Some(&id));
        assert_eq!(homes.take_departed_view(&id), Some(i as u32 + 1));
    }

    // Displaced cap: displace MAX_DISPLACED + 5 sets; oldest 5 drop.
    let home = OutputIdentity::connector_only("DP-1");
    let total_displaced = MAX_DISPLACED + 5;
    for i in 0..total_displaced {
        homes.displace(home.clone(), i as u32 + 1, vec![i as u32]);
    }
    for i in 0..5 {
        let member = i as u32;
        assert_eq!(homes.home_of(&member), None);
    }
    for i in 5..total_displaced {
        let member = i as u32;
        assert_eq!(homes.home_of(&member), Some(&home));
    }
}

#[test]
fn renumbering_and_swapping_slots_on_fallback_still_returns_right_members() {
    let mut world = World::new();
    let home_id = OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-11"));

    world.add_output("DP-1", 3);
    world.add_output("HDMI-A-1", 1);
    world.place("a1", "DP-1", 1);
    world.place("a3", "DP-1", 3);
    world.place("f1", "HDMI-A-1", 1);

    world.unplug("DP-1", home_id.clone(), "HDMI-A-1");
    assert_eq!(world.windows_at("HDMI-A-1", 2), ["a1"]);
    assert_eq!(world.windows_at("HDMI-A-1", 3), ["a3"]);

    // Swap and renumber the fallback slots arbitrarily.
    world.place("a1", "HDMI-A-1", 9);
    world.place("a3", "HDMI-A-1", 4);

    let returned = world.plug(&home_id, "DP-1");
    assert_eq!(
        returned,
        [
            Returning {
                number: 1,
                output: "HDMI-A-1".to_string(),
                slot: 9,
                members: vec!["a1"],
            },
            Returning {
                number: 3,
                output: "HDMI-A-1".to_string(),
                slot: 4,
                members: vec!["a3"],
            },
        ]
    );
    assert_eq!(world.windows_at("DP-1", 1), ["a1"]);
    assert_eq!(world.windows_at("DP-1", 3), ["a3"]);
}

#[test]
fn split_members_pick_largest_group_or_lowest_slot_and_prune_drops_dead() {
    let mut homes: WorkspaceHomes<&'static str> = WorkspaceHomes::default();
    let home = OutputIdentity::new("DP-1", "Dell", "U2720Q", Some("SN-12"));

    // Empty displace is a no-op.
    homes.displace(home.clone(), 1, Vec::new());

    // Majority group wins even when its slot number is higher.
    homes.displace(home.clone(), 3, vec!["m1", "m2", "m3"]);
    // Tied group sizes pick the lowest slot.
    homes.displace(home.clone(), 1, vec!["t1", "t2"]);
    // Second set with the same original number preserves insertion order.
    homes.displace(home.clone(), 1, vec!["s1", "dead"]);

    // Prune drops dead members before return.
    homes.prune(|&win| win != "dead");
    assert_eq!(homes.home_of(&"dead"), None);
    assert_eq!(homes.home_of(&"s1"), Some(&home));

    // Fallback view keeps the first recorded value until cleared.
    homes.note_fallback_view("HDMI-A-1", 4);
    homes.note_fallback_view("HDMI-A-1", 7);
    assert_eq!(homes.fallback_view("HDMI-A-1"), Some(4));
    homes.clear_fallback_view("HDMI-A-1");
    assert_eq!(homes.fallback_view("HDMI-A-1"), None);

    let returned = homes.take_returning(&home, "DP-1", |&win| match win {
        "m1" => Some(("HDMI-A-1".to_string(), 2)),
        "m2" | "m3" => Some(("HDMI-A-1".to_string(), 8)),
        "t1" => Some(("HDMI-A-1".to_string(), 6)),
        "t2" => Some(("HDMI-A-1".to_string(), 3)),
        "s1" => Some(("HDMI-A-1".to_string(), 5)),
        _ => None,
    });

    assert_eq!(
        returned,
        [
            Returning {
                number: 1,
                output: "HDMI-A-1".to_string(),
                slot: 3,
                members: vec!["t2"],
            },
            Returning {
                number: 1,
                output: "HDMI-A-1".to_string(),
                slot: 5,
                members: vec!["s1"],
            },
            Returning {
                number: 3,
                output: "HDMI-A-1".to_string(),
                slot: 8,
                members: vec!["m2", "m3"],
            },
        ]
    );
}

#[test]
fn clear_and_hosts_displaced_track_what_a_fallback_still_holds() {
    let mut homes: WorkspaceHomes<&'static str> = WorkspaceHomes::default();
    let home = OutputIdentity::new("DP-1", "Acme", "Panel", Some("S1"));
    homes.displace(home, 2, vec!["a", "b"]);
    homes.note_fallback_view("HDMI-A-1", 1);
    let locate = |member: &&'static str| match *member {
        "a" => Some(("HDMI-A-1".to_string(), 3)),
        _ => None,
    };
    assert!(homes.hosts_displaced("HDMI-A-1", locate));
    assert!(!homes.hosts_displaced("DP-2", locate));
    homes.clear();
    assert!(!homes.hosts_displaced("HDMI-A-1", locate));
    assert_eq!(homes.fallback_view("HDMI-A-1"), None);
}
