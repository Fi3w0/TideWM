//! Pure home-output memory for displaced workspaces.
//!
//! When a monitor disconnects, its workspaces move onto a fallback output.
//! This module remembers which monitor each displaced workspace belonged to,
//! keyed by the set of windows that lived in it at departure time so renumbering
//! or swapping slots on the fallback does not break recall.

use std::collections::HashMap;

use crate::config::output_selector_matches;

/// Cap on remembered departed outputs so repeated hotplug churn stays bounded.
#[allow(dead_code)] // wired up in the next commit
pub const MAX_DEPARTED: usize = 16;

/// Cap on remembered displaced workspace sets.
#[allow(dead_code)] // wired up in the next commit
pub const MAX_DISPLACED: usize = 64;

/// A monitor as the home memory knows it.
#[allow(dead_code)] // wired up in the next commit
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputIdentity {
    pub connector: String,
    pub make: String,
    pub model: String,
    /// `None` when the display reports no serial, or an empty / "Unknown" one.
    pub serial: Option<String>,
}

#[allow(dead_code)] // wired up in the next commit
impl OutputIdentity {
    /// Builds an identity, normalising an empty or `"Unknown"` serial (ASCII
    /// case-insensitive) to `None` so unreliable EDID defaults never match or
    /// veto another monitor.
    pub fn new(connector: &str, make: &str, model: &str, serial: Option<&str>) -> Self {
        Self {
            connector: connector.to_string(),
            make: make.to_string(),
            model: model.to_string(),
            serial: normalize_serial(serial).map(str::to_string),
        }
    }

    /// For virtual outputs and outputs whose only stable fact is the name.
    pub fn connector_only(connector: &str) -> Self {
        Self {
            connector: connector.to_string(),
            make: String::new(),
            model: String::new(),
            serial: None,
        }
    }

    /// True when `self` (a remembered home) names the same monitor as `other`.
    ///
    /// When both monitors report a known serial, make/model/serial decide
    /// identity regardless of connector so the same monitor plugged into
    /// another port matches and a different monitor on the same port does not.
    /// Otherwise only the connector name can identify the output.
    pub fn matches(&self, other: &OutputIdentity) -> bool {
        let self_serial = normalize_serial(self.serial.as_deref());
        let other_serial = normalize_serial(other.serial.as_deref());
        if let (Some(self_serial), Some(other_serial)) = (self_serial, other_serial) {
            let description = format!("{} {} {self_serial}", self.make, self.model);
            // Pass an empty connector so a connector collision cannot bypass
            // the serial check when a different monitor plugs into the same port.
            return output_selector_matches(
                &description,
                "",
                &other.make,
                &other.model,
                Some(other_serial),
            );
        }
        // Only the connector is stable when either side lacks a serial; require
        // equal connector names before delegating so a connector cannot collide
        // with the `make model Unknown` fallback inside `output_selector_matches`.
        self.connector == other.connector
            && output_selector_matches(
                &self.connector,
                &other.connector,
                &other.make,
                &other.model,
                other_serial,
            )
    }

    fn matches_either(&self, other: &OutputIdentity) -> bool {
        self.matches(other) || other.matches(self)
    }
}

#[allow(dead_code)] // wired up in the next commit
fn normalize_serial(serial: Option<&str>) -> Option<&str> {
    serial
        .map(str::trim)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("unknown"))
}

/// A workspace displaced from its home monitor, identified by its members.
#[allow(dead_code)] // wired up in the next commit
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Displaced<S> {
    pub home: OutputIdentity,
    pub number: u32,
    pub members: Vec<S>,
}

/// An output that went away: its identity and the workspace it was showing.
#[allow(dead_code)] // wired up in the next commit
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Departed {
    pub identity: OutputIdentity,
    pub view: u32,
}

/// A displaced workspace found at its current slot, ready to move home.
#[allow(dead_code)] // wired up in the next commit
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Returning<S> {
    pub number: u32,
    pub output: String,
    pub slot: u32,
    pub members: Vec<S>,
}

/// Remembers displaced workspaces, departed monitor views, and fallback views
/// while home monitors are disconnected.
#[allow(dead_code)] // wired up in the next commit
#[derive(Debug)]
pub struct WorkspaceHomes<S> {
    displaced: Vec<Displaced<S>>,
    departed: Vec<Departed>,
    fallback_views: HashMap<String, u32>,
}

impl<S> Default for WorkspaceHomes<S> {
    fn default() -> Self {
        Self {
            displaced: Vec::new(),
            departed: Vec::new(),
            fallback_views: HashMap::new(),
        }
    }
}

#[allow(dead_code)] // wired up in the next commit
impl<S: Clone + PartialEq> WorkspaceHomes<S> {
    /// Records a monitor departure and the workspace it was viewing.
    ///
    /// Replaces any older entry matching the same monitor in either direction,
    /// keeps the newest entry last, and drops the oldest beyond `MAX_DEPARTED`.
    pub fn record_departure(&mut self, identity: OutputIdentity, view: u32) {
        let matches = |entry: &Departed| entry.identity.matches_either(&identity);
        self.departed.retain(|entry| !matches(entry));
        self.departed.push(Departed { identity, view });
        if self.departed.len() > MAX_DEPARTED {
            let excess = self.departed.len() - MAX_DEPARTED;
            self.departed.drain(..excess);
        }
    }

    /// Returns the newest departed identity recorded for `connector`.
    pub fn departed_identity(&self, connector: &str) -> Option<&OutputIdentity> {
        self.departed
            .iter()
            .rev()
            .find(|entry| entry.identity.connector == connector)
            .map(|entry| &entry.identity)
    }

    /// Removes and returns the remembered view for the newest departed monitor
    /// matching `arrived`.
    pub fn take_departed_view(&mut self, arrived: &OutputIdentity) -> Option<u32> {
        let index = self
            .departed
            .iter()
            .rposition(|entry| entry.identity.matches_either(arrived))?;
        Some(self.departed.remove(index).view)
    }

    /// Records a workspace displaced from `home`.
    ///
    /// Empty sets and sets containing any already-tracked member are ignored so
    /// the original home wins when a fallback output disconnects too. Drops the
    /// oldest set when the count exceeds `MAX_DISPLACED`.
    pub fn displace(&mut self, home: OutputIdentity, number: u32, members: Vec<S>) {
        let mut unique = Vec::with_capacity(members.len());
        for member in members {
            if !unique.contains(&member) {
                unique.push(member);
            }
        }
        if unique.is_empty() {
            return;
        }
        if unique.iter().any(|m| self.home_of(m).is_some()) {
            return;
        }
        self.displaced.push(Displaced {
            home,
            number,
            members: unique,
        });
        if self.displaced.len() > MAX_DISPLACED {
            let excess = self.displaced.len() - MAX_DISPLACED;
            self.displaced.drain(..excess);
        }
    }

    /// Consumes every displaced set whose home matches `arrived` and resolves
    /// each one to its current `(output, slot)` via `locate`.
    ///
    /// Closed members (`locate` returning `None`) and members already on
    /// `arrived_output` are dropped; sets with nothing left to move are dropped
    /// silently. When surviving members split across slots, the largest group
    /// wins (ties go to the lowest slot) and members elsewhere are dropped.
    /// Results are ordered by ascending original `number`, preserving insertion
    /// order on ties.
    pub fn take_returning(
        &mut self,
        arrived: &OutputIdentity,
        arrived_output: &str,
        locate: impl Fn(&S) -> Option<(String, u32)>,
    ) -> Vec<Returning<S>> {
        let mut kept = Vec::with_capacity(self.displaced.len());
        let mut matched = Vec::new();
        for set in self.displaced.drain(..) {
            if set.home.matches(arrived) {
                matched.push(set);
            } else {
                kept.push(set);
            }
        }
        self.displaced = kept;

        let mut returning = Vec::new();
        for set in matched {
            if let Some(best) = pick_returning_group(set.members, arrived_output, &locate) {
                returning.push(Returning {
                    number: set.number,
                    output: best.output,
                    slot: best.slot,
                    members: best.members,
                });
            }
        }
        returning.sort_by_key(|entry| entry.number);
        returning
    }

    /// Forgets `members` from every displaced set, dropping sets left empty.
    ///
    /// Called when the user explicitly moves a workspace or window so its new
    /// output becomes its home.
    pub fn forget(&mut self, members: &[S]) {
        if members.is_empty() {
            return;
        }
        self.displaced.retain_mut(|set| {
            set.members.retain(|member| !members.contains(member));
            !set.members.is_empty()
        });
    }

    /// Drops dead members (where `alive` returns `false`) and any sets left
    /// empty.
    pub fn prune(&mut self, alive: impl Fn(&S) -> bool) {
        self.displaced.retain_mut(|set| {
            set.members.retain(&alive);
            !set.members.is_empty()
        });
    }

    /// Returns the remembered home monitor of `member`, if it is currently
    /// displaced.
    pub fn home_of(&self, member: &S) -> Option<&OutputIdentity> {
        self.displaced
            .iter()
            .find(|set| set.members.contains(member))
            .map(|set| &set.home)
    }

    /// Forgets every displaced workspace and fallback view, for example when
    /// the engine changes to one that has no workspaces to return.
    pub fn clear(&mut self) {
        self.displaced.clear();
        self.fallback_views.clear();
    }

    /// True while any displaced member currently lives on `output`, which is
    /// how a fallback output knows it still hosts workspaces from elsewhere.
    pub fn hosts_displaced(
        &self,
        output: &str,
        locate: impl Fn(&S) -> Option<(String, u32)>,
    ) -> bool {
        self.displaced
            .iter()
            .flat_map(|set| set.members.iter())
            .any(|member| locate(member).is_some_and(|(name, _)| name == output))
    }

    /// Remembers the workspace `output` was showing when the first displaced
    /// workspace landed on it; ignored once already recorded.
    pub fn note_fallback_view(&mut self, output: &str, view: u32) {
        let key = output.to_string();
        self.fallback_views.entry(key).or_insert(view);
    }

    /// Returns the remembered pre-displacement view for fallback `output`.
    pub fn fallback_view(&self, output: &str) -> Option<u32> {
        self.fallback_views.get(output).copied()
    }

    /// Clears any remembered fallback view for `output`.
    pub fn clear_fallback_view(&mut self, output: &str) {
        self.fallback_views.remove(output);
    }
}

#[allow(dead_code)] // wired up in the next commit
struct LocatedGroup<S> {
    output: String,
    slot: u32,
    members: Vec<S>,
}

#[allow(dead_code)] // wired up in the next commit
fn pick_returning_group<S>(
    members: Vec<S>,
    arrived_output: &str,
    locate: &impl Fn(&S) -> Option<(String, u32)>,
) -> Option<LocatedGroup<S>> {
    let mut groups: Vec<LocatedGroup<S>> = Vec::new();
    for member in members {
        let Some((output, slot)) = locate(&member) else {
            continue;
        };
        if output == arrived_output {
            continue;
        }
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.output == output && group.slot == slot)
        {
            group.members.push(member);
        } else {
            groups.push(LocatedGroup {
                output,
                slot,
                members: vec![member],
            });
        }
    }

    let mut best: Option<LocatedGroup<S>> = None;
    for group in groups {
        let is_better = match &best {
            None => true,
            Some(current) => {
                group.members.len() > current.members.len()
                    || (group.members.len() == current.members.len() && group.slot < current.slot)
            }
        };
        if is_better {
            best = Some(group);
        }
    }
    best
}
