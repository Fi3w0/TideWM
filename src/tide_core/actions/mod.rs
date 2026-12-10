//! Compositor actions shared by keybinds and `tidectl`.

mod ocean;
mod window;
mod workspace;

use ocean::OceanZoomStep;

use crate::{
    config::Action,
    state::Tide,
    toast::{Toast, ToastKind},
};

impl Tide {
    pub(crate) fn run_action(&mut self, action: Action) {
        match action {
            Action::SpawnTerminal => {
                let terminal = self.config.terminal.clone();
                self.run_action(Action::Spawn(terminal));
            }
            Action::Spawn(cmd) => {
                if let Err(err) = crate::spawn(&cmd) {
                    // A shipped bind whose whole tool list is missing (no
                    // launcher, no brightnessctl on a desktop) does nothing.
                    if err.kind() == std::io::ErrorKind::NotFound
                        && crate::tools::quiet_missing(&cmd)
                    {
                        return;
                    }
                    tracing::warn!(%err, cmd, "Failed to spawn command");
                    let message = crate::text::bounded_prefixed(
                        "Failed to spawn: ",
                        &cmd,
                        crate::ipc::MAX_REQUEST_BYTES,
                    );
                    self.toast = Toast::new(
                        &message,
                        ToastKind::Error,
                        crate::ui_theme::UiTheme::from_config(&self.config),
                        self.toast_output_width(),
                    );
                    self.request_redraw();
                }
            }
            Action::CloseWindow => {
                if let Some(surface) = self.focused_window_surface() {
                    self.close_window_surface(&surface);
                }
            }
            Action::FocusApp(app_id) => {
                if let Some(surface) = self.app_activation_target(&app_id) {
                    self.activate_toplevel(&surface);
                }
            }
            Action::SetEngine(engine) => {
                if !self.activation_blocked() {
                    self.migrate_spatial_engine(engine);
                }
            }
            Action::ScrollView(direction) => self.scroll_view(direction),
            Action::Column(action) => self.column_action(action),
            Action::FocusWindow(id) => {
                if let Some(surface) = self.window_surface_by_id(id) {
                    self.activate_toplevel(&surface);
                }
            }
            Action::GlobalShortcut(target) => self.activate_global_shortcut(&target),
            Action::ScreencastStop(id) => {
                if let Err(err) = self.stop_screencast(id) {
                    tracing::warn!(id, %err, "Failed to stop screencast");
                }
            }
            #[cfg(feature = "screencast")]
            Action::ScreencastForget => match self.forget_screencast_restore() {
                Ok(epoch) => tracing::info!(epoch, "Forgot screencast restore tokens"),
                Err(err) => {
                    tracing::warn!(%err, "Forgot screencast restore tokens for this session only")
                }
            },
            #[cfg(not(feature = "screencast"))]
            Action::ScreencastForget => tracing::warn!("screencast support not built"),
            Action::ScreencastTarget(target) => {
                if let Err(err) = self.retarget_screencast(target.id, &target.spec) {
                    tracing::warn!(id = target.id, %err, "Failed to retarget screencast");
                }
            }
            Action::ScreencastAnswer(answer) => {
                if let Err(err) = self.answer_screencast_chooser(answer.id, &answer.response) {
                    tracing::warn!(id = answer.id, %err, "Screencast chooser answer rejected");
                }
            }
            Action::CloseApp(app_id) => {
                if app_id.is_empty() {
                    return;
                }
                let windows: Vec<smithay::desktop::Window> = self
                    .space
                    .elements()
                    .filter(|window| {
                        window.toplevel().is_some_and(|toplevel| {
                            let (id, _) = self.toplevel_identity(toplevel.wl_surface());
                            id.as_deref() == Some(app_id.as_str())
                        })
                    })
                    .cloned()
                    .collect();
                for window in windows {
                    if let Some(toplevel) = window.toplevel() {
                        toplevel.send_close();
                    }
                }
            }
            Action::ToggleFloating => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.toggle_floating(&surface);
                }
            }
            Action::ToggleFullscreen => {
                self.toggle_fullscreen();
            }
            Action::ToggleWindowedFullscreen => {
                self.toggle_windowed_fullscreen();
            }
            Action::ToggleBorderFullscreen => {
                self.toggle_maximize();
            }
            Action::ResizeToMonitor => {
                self.resize_to_monitor();
            }
            Action::TogglePin => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.toggle_pin(&surface);
                }
            }
            Action::ToggleOutputPin => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.toggle_output_pin(&surface);
                }
            }
            Action::TogglePseudoTile => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.toggle_pseudo_tile(&surface);
                }
            }
            Action::ToggleFloatAmbient => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.toggle_float_ambient(&surface);
                }
            }
            Action::ToggleFloatAnchor => self.toggle_float_anchor(),
            Action::RaiseWindow => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.raise_window(&surface);
                }
            }
            Action::LowerWindow => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.lower_window(&surface);
                }
            }
            Action::FocusUrgent => {
                self.focus_urgent();
            }
            Action::ReloadConfig => self.reload_config(),
            Action::LoadConfigFile(path) => drop(self.load_config_file(&path)),
            Action::ToggleKeyboardShortcutsInhibit => self.toggle_keyboard_shortcuts_inhibit(),
            Action::ToggleTouchpad => self.toggle_touchpad(),
            Action::ToggleOutputShader(name) => self.toggle_output_shader(name.as_deref()),
            Action::FocusFloating => self.focus_window_kind(true),
            Action::FocusTiling => self.focus_window_kind(false),
            Action::SwitchFocusFloatingTiling => self.switch_focus_floating_tiling(),
            Action::TagWindow(tag) => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.tag_window(&surface, &tag);
                }
            }
            Action::UntagWindow(tag) => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.untag_window(&surface, &tag);
                }
            }
            Action::ToggleTag(tag) => {
                self.toggle_tag(&tag);
            }
            Action::ToggleDpms => {
                self.toggle_dpms();
            }
            Action::PowerOffMonitors => self.set_all_outputs_power(false),
            Action::PowerOnMonitors => self.set_all_outputs_power(true),
            Action::SwitchLayout(target) => self.run_switch_layout(target),
            Action::ToggleScratchpad(name) => {
                if let Some(output) = self.primary_output() {
                    self.toggle_scratchpad(&output, name.as_deref());
                }
            }
            Action::MoveToScratchpad(name) => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.move_to_scratchpad(&surface, name.as_deref());
                }
            }
            Action::CycleFocus => {
                self.cycle_focus();
            }
            Action::FocusWindowPrevious => self.focus_previous_window(),
            Action::FocusDirection(direction) => {
                self.focus_direction(direction);
            }
            Action::FocusMonitor(direction) => {
                if let Some(output) = self.monitor_in_direction(direction) {
                    self.focus_monitor(&output);
                }
            }
            Action::FocusMonitorStep(step) => self.focus_monitor_step(step),
            Action::FocusMonitorNamed(name) => {
                if let Some(output) = self.output_by_name(&name) {
                    self.focus_monitor(&output);
                }
            }
            Action::CreateVirtualOutput {
                name,
                width,
                height,
                refresh_mhz,
            } => self.run_create_virtual_output(name, width, height, refresh_mhz),
            Action::RemoveVirtualOutput(name) => {
                if let Err(error) = self.remove_virtual_output(&name) {
                    tracing::warn!(%error, "Could not remove virtual output");
                }
            }
            Action::MirrorOutput { target, source } => self.run_mirror_action(&target, &source),
            Action::UnmirrorOutput(target) => self.run_unmirror_action(&target),
            Action::FocusDirectionOrMonitor(direction) => {
                self.focus_direction_or_monitor(direction);
            }
            Action::MoveWindowToMonitor(direction) => {
                self.move_focused_window_to_monitor_direction(direction);
            }
            Action::MoveWindowToMonitorNamed(name) => {
                if let Some(output) = self.output_by_name(&name) {
                    self.move_focused_window_to_monitor(&output);
                }
            }
            Action::MoveColumnToMonitor(direction) => {
                self.move_column_to_monitor_direction(direction);
            }
            Action::MoveColumnToMonitorNamed(name) => {
                if let Some(output) = self.output_by_name(&name) {
                    self.move_column_to_monitor(&output);
                }
            }
            Action::MoveWorkspaceToMonitor(direction) => {
                if let Some(output) = self.monitor_in_direction(direction) {
                    self.move_workspace_to_monitor(&output);
                }
            }
            Action::MoveWorkspaceToMonitorNamed(name) => {
                if let Some(output) = self.output_by_name(&name) {
                    self.move_workspace_to_monitor(&output);
                }
            }
            Action::SwapDirection(direction) => {
                self.swap_direction(direction);
            }
            Action::Resize(direction) => {
                self.keyboard_resize(direction);
            }
            Action::MoveFloating(direction) => {
                self.keyboard_move_floating(direction);
            }
            Action::Snap(zone) => {
                self.keyboard_snap(zone);
            }
            Action::CenterWindow => self.center_floating_window(),
            Action::GroupDirection(direction) => {
                self.group_direction(direction);
            }
            Action::Ungroup => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.ungroup(&surface);
                }
            }
            Action::CycleTabForward => {
                self.cycle_tab(true);
            }
            Action::CycleTabBackward => {
                self.cycle_tab(false);
            }
            Action::SwitchWorkspace(workspace) => self.run_switch_workspace(workspace),
            Action::WorkspaceStep(step) => self.workspace_step(step),
            Action::FocusWorkspacePrevious => self.focus_previous_workspace(),
            Action::MoveToWorkspace(workspace) => self.run_move_to_workspace(workspace),
            Action::MoveToWorkspaceFollow(ws) => self.run_move_to_workspace_follow(ws),
            Action::Window(action) => self.run_window_action(action),
            Action::MoveColumnToWorkspace(workspace) => {
                let Some(workspace) = self.resolve_workspace_ref(&workspace) else {
                    return;
                };
                self.move_column_to_workspace(workspace);
            }
            Action::SwitchWorkspaceOn(name, workspace) => {
                self.run_switch_workspace_on(name, workspace)
            }
            Action::SwapWorkspacesWithOutput(name) => self.run_swap_workspaces_with_output(name),
            Action::SetWorkspaceName { workspace, name } => {
                if let Err(err) = self.set_workspace_name(workspace.as_ref(), name) {
                    tracing::warn!(%err, "set-workspace-name failed");
                }
            }
            Action::UnsetWorkspaceName { workspace } => {
                if let Err(err) = self.unset_workspace_name(workspace.as_ref()) {
                    tracing::warn!(%err, "unset-workspace-name failed");
                }
            }
            Action::MoveWorkspaceUp => self.move_workspace_step(-1),
            Action::MoveWorkspaceDown => self.move_workspace_step(1),
            Action::MoveWorkspaceToIndex(target) => self.move_workspace_to_index(target),
            Action::EnterMode(name) => {
                if self.config.modes.contains_key(&name) {
                    self.input.active_mode = Some(name);
                } else {
                    tracing::warn!(name, "mode not found in config, ignoring");
                }
            }
            Action::ExitMode => {
                self.input.active_mode = None;
            }
            Action::SetLayout(algorithm) => {
                self.set_layout_algorithm(algorithm);
            }
            Action::GrowMaster => {
                self.adjust_master_ratio(0.05);
            }
            Action::ShrinkMaster => {
                self.adjust_master_ratio(-0.05);
            }
            Action::ToggleOverview => {
                self.toggle_overview();
            }
            Action::OverviewOpen => {
                if let Err(reason) = self.open_overview() {
                    tracing::debug!(reason, "overview-open refused");
                }
            }
            Action::OverviewAs(request) => {
                if let Err(reason) = self.overview_request(request) {
                    tracing::debug!(reason, "overview action refused");
                }
            }
            Action::LayerVisibility(request) => {
                if let Err(reason) = self.layer_visibility_request(&request) {
                    tracing::warn!(reason, "layer visibility action refused");
                }
            }
            Action::OverviewClose => self.close_overview(),
            Action::SinkWindow => self.run_sink_window(),
            Action::Dive => {
                self.dive();
            }
            Action::DepthNext => {
                self.cycle_depth_deck(1);
            }
            Action::DepthPrevious => {
                self.cycle_depth_deck(-1);
            }
            Action::DepthSelect => {
                self.select_depth_deck();
            }
            Action::DepthCancel => {
                self.close_depth_deck();
            }
            Action::DepthDown => self.run_depth_step(true),
            Action::DepthUp => self.run_depth_step(false),
            Action::OceanPan(direction) => self.run_ocean_pan(direction),
            Action::OceanZoomIn => self.run_ocean_zoom(OceanZoomStep::In),
            Action::OceanZoomOut => self.run_ocean_zoom(OceanZoomStep::Out),
            Action::OceanZoomReset => self.run_ocean_zoom(OceanZoomStep::Reset),
            Action::OceanCenterFocused => self.run_ocean_center_focused(),
            Action::OceanDredgeWindow => self.run_ocean_dredge_window(),
            Action::OceanSurfaceWindow => self.run_ocean_surface_window(),
            Action::OceanBookmark(name) => self.run_ocean_bookmark(&name),
            Action::OceanSaveBookmark(name) => self.run_ocean_save_bookmark(name),
            Action::Quit => {
                self.loop_signal.stop();
            }
        }
    }
}
