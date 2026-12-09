//! Debug-build checks of the cross-map invariants every retile must leave intact.

use std::collections::HashSet;

use super::super::Tide;

impl Tide {
    pub(super) fn assert_state_invariants(&self) {
        for surface in &self.spatial.workspaces.pinned {
            debug_assert!(
                self.spatial
                    .workspaces
                    .floating_workspace
                    .contains_key(surface),
                "pinned window must remain floating"
            );
            debug_assert!(
                !self.fullscreen.contains_key(surface),
                "fullscreen must suspend actual pin membership"
            );
        }
        for surface in &self.spatial.workspaces.pseudo_tiled {
            debug_assert!(
                self.spatial.workspaces.layout.contains(surface),
                "pseudo-tiled window must remain in Layouts"
            );
        }
        for (surface, maximized) in &self.maximized {
            debug_assert!(
                self.spatial
                    .workspaces
                    .floating_workspace
                    .contains_key(surface),
                "maximized restore state only applies to floating windows"
            );
            debug_assert_eq!(
                self.spatial
                    .workspaces
                    .floating_workspace
                    .get(surface)
                    .map(|tag| &tag.output),
                Some(&maximized.output),
                "maximized output must match floating ownership"
            );
        }

        for surface in self.foreign_toplevels.keys() {
            debug_assert!(
                !self.unmapped_toplevels.contains_key(surface),
                "foreign-toplevel handle must not outlive the mapped state"
            );
        }

        let mut fullscreen_outputs = HashSet::new();
        for (surface, entry) in &self.fullscreen {
            debug_assert!(
                fullscreen_outputs.insert(&entry.output),
                "at most one fullscreen window may own an output"
            );
            if !self.unmapped_toplevels.contains_key(surface) {
                if let Some(owner) = self.preferred_output_for_toplevel(surface) {
                    debug_assert_eq!(
                        owner, entry.output,
                        "fullscreen output must match mapped ownership"
                    );
                }
            }
        }
    }
}
