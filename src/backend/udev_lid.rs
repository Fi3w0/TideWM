use smithay::reexports::drm::control::connector::{self, Interface};

use super::{
    connector_type_name, disabled_in_config,
    output_control::{enable_connector, UdevOutputBackend},
    ConnectorIdentity,
};
use crate::state::{output_heads::OutputBackend, Tide};

fn is_internal_panel(interface: Interface) -> bool {
    matches!(
        interface,
        Interface::EmbeddedDisplayPort | Interface::LVDS | Interface::DSI
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LidPanelAction {
    Keep,
    Disable,
    Enable,
}

fn lid_panel_action(
    lid_closed: bool,
    config_enabled: bool,
    external_enabled: bool,
    panel_enabled: bool,
    disabled_by_lid: bool,
) -> LidPanelAction {
    if lid_closed && config_enabled && external_enabled {
        if panel_enabled {
            LidPanelAction::Disable
        } else {
            LidPanelAction::Keep
        }
    } else if disabled_by_lid {
        LidPanelAction::Enable
    } else {
        LidPanelAction::Keep
    }
}

impl UdevOutputBackend {
    pub(super) fn apply_lid_policy(&mut self, state: &mut Tide) -> bool {
        let lid_closed = state.input.is_lid_closed;
        let config_enabled = state.config.lid_close_disables_panel;
        if !(lid_closed && config_enabled) && self.lid_disabled.is_empty() {
            return false;
        }

        let dev = self.device.borrow();
        if !dev.drm.is_active() {
            return false;
        }
        let mut external_enabled = false;
        let mut panels = Vec::new();
        for (connector, crtc) in dev.scanner.crtcs() {
            if connector.state() != connector::State::Connected {
                continue;
            }
            let surface = dev.surfaces.get(&crtc);
            if is_internal_panel(connector.interface()) {
                panels.push((connector.clone(), crtc, surface.map(|s| s.output.clone())));
            } else {
                external_enabled |= surface.is_some();
            }
        }
        drop(dev);

        self.lid_disabled
            .retain(|handle| panels.iter().any(|(panel, _, _)| panel.handle() == *handle));
        let mut changed = false;
        for (panel, crtc, output) in panels {
            let handle = panel.handle();
            match lid_panel_action(
                lid_closed,
                config_enabled,
                external_enabled,
                output.is_some(),
                self.lid_disabled.contains(&handle),
            ) {
                LidPanelAction::Disable => {
                    if let Some(output) = output {
                        match self.disable(state, &output) {
                            Ok(()) => {
                                self.lid_disabled.insert(handle);
                                changed = true;
                            }
                            Err(error) => tracing::warn!(%error, "Could not disable lid panel"),
                        }
                    }
                }
                LidPanelAction::Enable => {
                    let mut dev = self.device.borrow_mut();
                    let name = connector_type_name(&panel);
                    let identity = ConnectorIdentity::read(&dev.drm, &panel, &name);
                    if output.is_some() || disabled_in_config(state, &identity, &name) {
                        self.lid_disabled.remove(&handle);
                        continue;
                    }
                    // Use the current output block and the ordinary mode fallback.
                    match enable_connector(&mut dev, state, &panel, crtc, None) {
                        Ok(()) => {
                            self.lid_disabled.remove(&handle);
                            changed = true;
                            tracing::info!(name, "Lid panel enabled");
                        }
                        Err(error) => tracing::warn!(%error, "Could not enable lid panel"),
                    }
                }
                LidPanelAction::Keep => {}
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_internal_panels_by_drm_interface() {
        for interface in [
            Interface::EmbeddedDisplayPort,
            Interface::LVDS,
            Interface::DSI,
        ] {
            assert!(is_internal_panel(interface), "{interface:?}");
        }
        for interface in [
            Interface::DisplayPort,
            Interface::HDMIA,
            Interface::VGA,
            Interface::Virtual,
            Interface::Unknown,
        ] {
            assert!(!is_internal_panel(interface), "{interface:?}");
        }
    }

    #[test]
    fn lid_policy_disables_only_with_external_display_and_restores_only_lid_disabled() {
        // Closing lid with an external monitor disables the active panel.
        assert_eq!(
            lid_panel_action(true, true, true, true, false),
            LidPanelAction::Disable
        );
        // Closing lid with no external monitor leaves the panel alone for logind.
        assert_eq!(
            lid_panel_action(true, true, false, true, false),
            LidPanelAction::Keep
        );
        // Unplugging the last external display while closed restores a lid-disabled panel.
        assert_eq!(
            lid_panel_action(true, true, false, false, true),
            LidPanelAction::Enable
        );
        // Opening the lid restores only a panel that the lid policy disabled.
        assert_eq!(
            lid_panel_action(false, true, true, false, true),
            LidPanelAction::Enable
        );
        assert_eq!(
            lid_panel_action(false, true, true, false, false),
            LidPanelAction::Keep
        );
        // Turning the config option off while closed restores a lid-disabled panel.
        assert_eq!(
            lid_panel_action(true, false, true, false, true),
            LidPanelAction::Enable
        );
        assert_eq!(
            lid_panel_action(true, false, true, true, false),
            LidPanelAction::Keep
        );
    }
}
