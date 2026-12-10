//! Window actions on a subject window: the focused window for a plain action,
//! each window a scope picks for `on <criteria>: <action>`. Every action
//! `config::window_scope::scope_kind` accepts is implemented once, here, on a
//! surface, so a bind, `tidectl` and a scope all reach the same code.

use smithay::reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource};

use crate::{
    config::{Action, ScopeKind, ScopedAction, WindowAction},
    state::Tide,
};

impl Tide {
    /// A plain window action from a bind or IPC: the focused window is the
    /// subject, and with nothing focused it does nothing.
    pub(super) fn run_focused_subject_action(&mut self, action: Action) {
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        if let Err(reason) = self.try_subject_action(&surface, &action) {
            tracing::debug!(reason, "window action refused");
        }
    }

    /// Keybind path of a scoped action: no match or a refusal is logged.
    pub(super) fn run_scoped_action(&mut self, scoped: &ScopedAction) {
        if let Err(reason) = self.try_scoped_action(scoped) {
            tracing::debug!(reason, "scoped action refused");
        }
    }

    /// Runs `scoped` on the windows its scope picks: all of them for
    /// `ScopeKind::Every`, the most recently focused one for `ScopeKind::One`.
    /// When some windows refuse, the others still run and the error counts
    /// the refusals. No match is an error.
    pub(crate) fn try_scoped_action(&mut self, scoped: &ScopedAction) -> Result<(), String> {
        let matches = self.scope_matches(&scoped.scope);
        let mut subjects: Vec<WlSurface> = match scoped.kind {
            ScopeKind::Every => matches,
            ScopeKind::One => self.most_recent_of(&matches).into_iter().collect(),
        };
        // A signal goes to a whole client process: send it once per client,
        // so a second window of an already killed process is no refusal.
        if matches!(scoped.action, Action::Window(WindowAction::Signal(_))) {
            let mut clients = Vec::new();
            subjects.retain(|surface| {
                let client = surface.client().map(|client| client.id());
                let first = !clients.contains(&client);
                clients.push(client);
                first
            });
        }
        if subjects.is_empty() {
            return Err(format!("no window matches {}", scoped.scope.text));
        }
        let total = subjects.len();
        let mut refusals = Vec::new();
        for surface in subjects {
            // An earlier window's action may have closed or unmapped this one.
            if self.mapped_toplevel_window(&surface).is_none() {
                continue;
            }
            if let Err(reason) = self.try_subject_action(&surface, &scoped.action) {
                refusals.push(reason);
            }
        }
        match refusals.first() {
            None => Ok(()),
            Some(reason) if total == 1 => Err(reason.clone()),
            Some(reason) => Err(format!(
                "{} of {total} windows refused: {reason}",
                refusals.len()
            )),
        }
    }

    /// Runs one window action on `surface`. Engine rules stay in the code
    /// each arm calls; only Ocean's lack of workspaces is answered here.
    pub(crate) fn try_subject_action(
        &mut self,
        surface: &WlSurface,
        action: &Action,
    ) -> Result<(), String> {
        let ocean = self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean;
        match action {
            Action::CloseWindow => self.close_window_surface(surface),
            Action::ToggleFloating => self.toggle_floating(surface),
            Action::ToggleFullscreen => self.toggle_fullscreen(surface.clone()),
            Action::ToggleWindowedFullscreen => self.toggle_windowed_fullscreen(surface.clone()),
            Action::ToggleBorderFullscreen => self.toggle_maximize(surface.clone()),
            Action::TogglePin => self.toggle_pin(surface),
            Action::ToggleOutputPin => self.toggle_output_pin(surface),
            Action::TogglePseudoTile => self.toggle_pseudo_tile(surface),
            Action::ToggleFloatAmbient => self.toggle_float_ambient(surface),
            Action::RaiseWindow => self.raise_window(surface),
            Action::LowerWindow => self.lower_window(surface),
            Action::TagWindow(tag) => self.tag_window(surface, tag),
            Action::UntagWindow(tag) => self.untag_window(surface, tag),
            Action::MoveToScratchpad(name) => self.move_to_scratchpad(surface, name.as_deref()),
            Action::Ungroup => self.ungroup(surface),
            Action::CenterWindow => self.center_floating_window(surface),
            Action::MoveToWorkspace(_) | Action::MoveToWorkspaceFollow(_) if ocean => {
                return Err("Ocean has no workspaces".to_string())
            }
            Action::MoveToWorkspace(workspace) => {
                self.move_to_workspace_action(surface, workspace.clone())
            }
            Action::MoveToWorkspaceFollow(workspace) => {
                self.move_to_workspace_follow_action(surface, workspace.clone())
            }
            Action::FocusSubject => self.activate_toplevel(surface),
            Action::Window(action) => return self.try_window_action_on(surface, action.clone()),
            other => return Err(format!("{other:?} does not act on a chosen window")),
        };
        Ok(())
    }
}
