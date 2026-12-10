//! Which windows a scope (`on <criteria>: <action>`) picks. The grammar lives
//! in `config/window_scope.rs`; this side reads the live facts the criteria
//! test: window ids, focus, floating state, monitors, workspaces and rule
//! facts.

use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

use crate::config::{WindowScope, WorkspaceRef};

use super::Tide;

impl Tide {
    /// Every mapped toplevel the scope picks, hidden workspaces included, in
    /// ascending window id order.
    pub(crate) fn scope_matches(&self, scope: &WindowScope) -> Vec<WlSurface> {
        let focused = self.focused_window_surface();
        let mut found: Vec<(u64, WlSurface)> = self
            .foreign_toplevel_numeric_ids
            .iter()
            .filter(|(_, id)| scope.id.is_none_or(|want| want == **id))
            .filter(|(surface, _)| self.mapped_toplevel_window(surface).is_some())
            .filter(|(surface, _)| self.scope_holds(scope, surface, focused.as_ref()))
            .map(|(surface, id)| (*id, surface.clone()))
            .collect();
        found.sort_by_key(|(id, _)| *id);
        found.into_iter().map(|(_, surface)| surface).collect()
    }

    /// The most recently focused of `surfaces` (focus history, the focused
    /// window first), else the first of them. `None` only when empty.
    pub(crate) fn most_recent_of(&self, surfaces: &[WlSurface]) -> Option<WlSurface> {
        self.input
            .focus_history
            .iter()
            .find(|surface| surfaces.contains(surface))
            .or_else(|| surfaces.first())
            .cloned()
    }

    fn scope_holds(
        &self,
        scope: &WindowScope,
        surface: &WlSurface,
        focused: Option<&WlSurface>,
    ) -> bool {
        if scope
            .focused
            .is_some_and(|want| want != (focused == Some(surface)))
        {
            return false;
        }
        if scope
            .floating
            .is_some_and(|want| want != self.is_floating(surface))
        {
            return false;
        }
        if let Some(selector) = &scope.output {
            let output = self
                .workspace_owner(surface)
                .and_then(|(name, _)| self.output_by_name(&name))
                .or_else(|| {
                    let window = self.mapped_toplevel_window(surface)?;
                    self.output_for_window(&window)
                });
            if !output.is_some_and(|output| self.output_matches_selector(&output, selector)) {
                return false;
            }
        }
        if let Some(want) = &scope.workspace {
            // Ocean has no workspaces, so a workspace criterion never holds there.
            let Some((output, workspace)) = self.workspace_owner(surface) else {
                return false;
            };
            let want = match want {
                WorkspaceRef::Number(number) => Some(*number),
                WorkspaceRef::Name(name) => self.resolve_workspace_name_on(Some(&output), name),
            };
            if want != Some(workspace) {
                return false;
            }
        }
        self.with_rule_facts(surface, None, |facts| scope.matches_identity(&facts))
    }
}
