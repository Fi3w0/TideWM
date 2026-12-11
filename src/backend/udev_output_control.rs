//! DRM side of output configuration transactions.
//!
//! A mode switch goes through `DrmCompositor::use_mode`, which runs an
//! atomic `TEST_ONLY` modeset before accepting the mode and leaves the
//! real modeset to the next queued frame (niri's `on_output_config_changed`
//! switches modes the same way). Enabling and disabling a connector reuse
//! the hotplug paths: `create_surface` plus `connect_output`, and
//! `disconnect_output` plus dropping the surface, which clears the CRTC.

use std::{cell::RefCell, collections::HashSet, rc::Rc};

use smithay::{
    output::{Mode, Output},
    reexports::drm::control::{connector, crtc, Mode as DrmMode},
};

use super::{
    connector_head_modes, connector_type_name, create_surface, ConnectorIdentity, DeviceData,
};
use crate::state::{
    output_heads::{DisabledHead, OutputBackend, OutputSetup},
    Tide,
};

pub(super) struct UdevOutputBackend {
    pub(super) device: Rc<RefCell<DeviceData>>,
    pub(super) lid_disabled: HashSet<connector::Handle>,
}

fn crtc_of(dev: &DeviceData, output: &Output) -> Result<crtc::Handle, String> {
    dev.surfaces
        .iter()
        .find(|(_, surface)| &surface.output == output)
        .map(|(&crtc, _)| crtc)
        .ok_or_else(|| format!("{} has no scanout surface", output.name()))
}

/// The kernel's mode for `mode` on the connector driven by `crtc`.
fn drm_mode(dev: &DeviceData, crtc: crtc::Handle, mode: Mode) -> Result<DrmMode, String> {
    dev.scanner
        .crtcs()
        .find(|(_, mapped)| *mapped == crtc)
        .and_then(|(connector, _)| {
            connector
                .modes()
                .iter()
                .find(|candidate| Mode::from(**candidate) == mode)
                .copied()
        })
        .ok_or_else(|| "the connector does not offer this mode".to_string())
}

/// A connected connector named `name` whose CRTC has no surface yet.
fn disabled_connector(
    dev: &DeviceData,
    name: &str,
) -> Result<(connector::Info, crtc::Handle), String> {
    dev.scanner
        .crtcs()
        .find(|(connector, crtc)| {
            connector.state() == connector::State::Connected
                && !dev.surfaces.contains_key(crtc)
                && connector_type_name(connector) == name
        })
        .map(|(connector, crtc)| (connector.clone(), crtc))
        .ok_or_else(|| format!("{name} is not a connected, disabled connector"))
}

fn require_active(dev: &DeviceData) -> Result<(), String> {
    if dev.drm.is_active() {
        Ok(())
    } else {
        Err("the session is not active".to_string())
    }
}

impl OutputBackend for UdevOutputBackend {
    fn test_mode(&mut self, output: &Output, mode: Mode) -> Result<(), String> {
        let dev = self.device.borrow();
        require_active(&dev)?;
        let crtc = crtc_of(&dev, output)?;
        drm_mode(&dev, crtc, mode).map(|_| ())
    }

    fn set_mode(&mut self, output: &Output, mode: Mode) -> Result<(), String> {
        let mut guard = self.device.borrow_mut();
        let dev = &mut *guard;
        require_active(dev)?;
        let crtc = crtc_of(dev, output)?;
        let drm_mode = drm_mode(dev, crtc, mode)?;
        let surface = dev
            .surfaces
            .get_mut(&crtc)
            .ok_or_else(|| format!("{} has no scanout surface", output.name()))?;
        surface
            .compositor
            .use_mode(drm_mode)
            .map_err(|error| format!("the kernel rejected the mode: {error}"))?;
        // Leave async mode, but keep the frame KMS scans out and any flip in
        // flight alive until the modeset frame replaces them. A rollback to
        // the old mode still sees that KMS diverged from `DrmCompositor`.
        surface.async_state.on_mode_change();
        surface.dirty = true;
        tracing::info!(
            name = %output.name(),
            size = ?drm_mode.size(),
            refresh_mhz = mode.refresh,
            "Output mode switched"
        );
        Ok(())
    }

    fn test_enable(&mut self, name: &str, mode: Mode) -> Result<(), String> {
        let dev = self.device.borrow();
        require_active(&dev)?;
        let (connector, _) = disabled_connector(&dev, name)?;
        connector
            .modes()
            .iter()
            .any(|candidate| Mode::from(*candidate) == mode)
            .then_some(())
            .ok_or_else(|| format!("{name} does not offer this mode"))
    }

    fn enable(&mut self, state: &mut Tide, name: &str, setup: OutputSetup) -> Result<(), String> {
        let mut guard = self.device.borrow_mut();
        let dev = &mut *guard;
        require_active(dev)?;
        let (connector, crtc) = disabled_connector(dev, name)?;
        enable_connector(dev, state, &connector, crtc, Some(setup))?;
        self.lid_disabled.remove(&connector.handle());
        tracing::info!(name, "Output enabled");
        Ok(())
    }

    fn reconcile_lid_outputs(&mut self, state: &mut Tide) -> bool {
        self.apply_lid_policy(state)
    }

    fn disable(&mut self, state: &mut Tide, output: &Output) -> Result<(), String> {
        let mut guard = self.device.borrow_mut();
        let dev = &mut *guard;
        // Without DRM master the CRTC cannot be cleared, and a rollback could
        // not enable the head again (`enable` needs an active session too).
        require_active(dev)?;
        let crtc = crtc_of(dev, output)?;
        let Some(surface) = dev.surfaces.remove(&crtc) else {
            return Err(format!("{} has no scanout surface", output.name()));
        };
        state.disconnect_output(&surface.output);
        if let Some(global) = state.take_output_global(&surface.output) {
            state.retract_output_global(global);
        }
        // Dropping the DRM surface clears the CRTC, as on unplug.
        drop(surface);
        publish_disabled_heads(dev, state);
        tracing::info!(name = %output.name(), "Output disabled");
        Ok(())
    }
}

pub(super) fn enable_connector(
    dev: &mut DeviceData,
    state: &mut Tide,
    connector: &connector::Info,
    crtc: crtc::Handle,
    setup: Option<OutputSetup>,
) -> Result<(), String> {
    let surface = create_surface(
        &mut dev.drm,
        &dev.gbm,
        dev.gpu.primary_render_node,
        &dev.render_formats,
        connector,
        crtc,
        state,
        setup,
    )
    .ok_or_else(|| format!("could not bring up {}", connector_type_name(connector)))?;
    dev.surfaces.insert(crtc, surface);
    publish_disabled_heads(dev, state);
    Ok(())
}

/// Lists connected connectors that have no scanout surface as disabled
/// heads, so output management can show and enable them.
pub(super) fn publish_disabled_heads(dev: &DeviceData, state: &mut Tide) {
    let mut heads: Vec<DisabledHead> = dev
        .scanner
        .crtcs()
        .filter(|(connector, crtc)| {
            connector.state() == connector::State::Connected && !dev.surfaces.contains_key(crtc)
        })
        .map(|(connector, _)| {
            let name = connector_type_name(connector);
            let identity = ConnectorIdentity::read(&dev.drm, connector, &name);
            let (width, height) = connector.size().unwrap_or((0, 0));
            DisabledHead {
                name,
                make: identity.make,
                model: identity.model,
                serial_number: identity.serial_number,
                physical_size: (
                    i32::try_from(width).unwrap_or(0),
                    i32::try_from(height).unwrap_or(0),
                ),
                modes: connector_head_modes(connector, identity.preferred_timing),
            }
        })
        .collect();
    heads.sort_by(|a, b| a.name.cmp(&b.name));
    state.set_disabled_heads(heads);
}
