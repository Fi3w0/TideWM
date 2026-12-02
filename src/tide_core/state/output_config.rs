//! Output configuration transactions, shared by wlr-output-management and
//! config reload.
//!
//! The structure follows sway's `apply_resolved_output_configs`
//! (`sway/config/output.c`): resolve the complete desired state of every
//! head first, test it without touching anything, then commit the backend
//! side (modes, enabling, disabling) and only after that finalize the
//! logical layout. sway gets all-or-nothing from one atomic
//! `wlr_backend_commit`; Smithay drives each CRTC through its own
//! `DrmCompositor`, so TideWM records an undo entry for every backend step
//! and replays them in reverse when a later step fails. Enabling and
//! disabling reuse the hotplug paths, as niri's `Tty::on_output_config_changed`
//! does with `connector_connected` and `connector_disconnected`.

use smithay::{
    desktop::layer_map_for_output,
    output::{Mode, Output, Scale},
    utils::{Logical, Point, Rectangle, Size, Transform},
};

use super::{
    output_heads::{
        default_head_mode, match_mode, output_modes, output_serial, HeadMode, OutputSetup,
    },
    Tide,
};
use crate::output_defaults::auto_scale;
use crate::output_layout::{
    checked_output_delta, logical_output_size, resolve_output_position, validate_desktop_layout,
};

/// Which mode an enabled head should use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ModeRequest {
    /// The current mode, or the automatic one for a head being enabled.
    Keep,
    /// One of the head's advertised modes.
    Exact(Mode),
    /// A size and refresh rate (millihertz, `0` for any). Physical heads
    /// match it against their advertised modes; virtual outputs take any
    /// size within their limits.
    Custom {
        width: i32,
        height: i32,
        refresh_mhz: i32,
    },
}

/// The requested state of an enabled head; `None` keeps the current value.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EnableRequest {
    pub mode: ModeRequest,
    pub position: Option<Point<i32, Logical>>,
    pub transform: Option<Transform>,
    pub scale: Option<f64>,
}

impl Default for EnableRequest {
    fn default() -> Self {
        Self {
            mode: ModeRequest::Keep,
            position: None,
            transform: None,
            scale: None,
        }
    }
}

/// One head in a transaction. `enable: None` disables it. Heads left out
/// keep their state.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HeadRequest {
    pub name: String,
    pub enable: Option<EnableRequest>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Driver {
    /// A TideWM virtual output: no scanout, any mode within its limits.
    Virtual,
    /// A physical output behind the installed `OutputBackend`.
    Backend,
    /// A physical output without a backend hook (the nested window): only
    /// its current mode, never disabled.
    Fixed,
}

/// A resolved head: what it is now and what it becomes.
struct Step {
    name: String,
    /// The mapped output, `None` while the head is disabled.
    output: Option<Output>,
    driver: Driver,
    /// `None` disables the head.
    target: Option<OutputSetup>,
}

enum Undo {
    Mode {
        output: Output,
        driver: Driver,
        mode: Mode,
        preferred: Option<Mode>,
    },
    Enabled(String),
    Disabled {
        name: String,
        setup: OutputSetup,
    },
}

/// A live logical change to one output: `None` keeps the current value.
/// Used for the final layout step of a transaction.
#[derive(Debug, Clone, Default)]
pub(crate) struct OutputChange {
    pub position: Option<Point<i32, Logical>>,
    pub transform: Option<Transform>,
    pub scale: Option<f64>,
}

/// Proposed logical rectangle of every changed output, or `None` when a
/// change leaves the logical desktop invalid.
fn proposed_output_layout(
    state: &Tide,
    changes: &[(Output, OutputChange)],
) -> Option<Vec<Rectangle<i32, Logical>>> {
    changes
        .iter()
        .map(|(output, change)| {
            let mode = output.current_mode()?;
            let transform = change
                .transform
                .unwrap_or_else(|| output.current_transform());
            let scale = change
                .scale
                .unwrap_or_else(|| output.current_scale().fractional_scale());
            let size = logical_output_size(mode.size, transform, scale)?;
            let old_position = state.space.output_geometry(output)?.loc;
            let position = change.position.unwrap_or(old_position);
            checked_output_delta(old_position, position)?;
            Some(Rectangle::new(position, size))
        })
        .collect()
}

/// Validates `changes` (one entry per mapped output) as one layout and
/// applies them: transform, scale and position, floating windows follow
/// their output, layer shells re-arrange, and the desktop retiles. Returns
/// `false` and changes nothing when the result is not a valid desktop.
pub(crate) fn apply_output_changes(state: &mut Tide, changes: &[(Output, OutputChange)]) -> bool {
    if !proposed_output_layout(state, changes)
        .is_some_and(|rects| validate_desktop_layout(rects.iter().copied()).is_ok())
    {
        return false;
    }
    for (output, change) in changes {
        if change.transform.is_none() && change.scale.is_none() && change.position.is_none() {
            continue;
        }
        let scale = change.scale.map(Scale::Fractional);
        let old_position = state.space.output_geometry(output).map(|geo| geo.loc);
        output.change_current_state(None, change.transform, scale, change.position);
        if change.scale.is_some() {
            state.refresh_layer_fractional_scales(output);
        }
        if change.scale.is_some() || change.transform.is_some() {
            state.refresh_lock_surface_geometry(output);
        }
        // Transform/scale changes require fresh layer exclusive zones
        // before the retile uses the new logical size.
        layer_map_for_output(output).arrange();
        if let Some(pos) = change.position {
            state.space.map_output(output, pos);
            // Tiling recomputes from the output area; floating geometry
            // must be translated by the same output movement explicitly.
            if let Some(old_position) = old_position {
                // The validator above proved this exact translation fits
                // the coordinate domain before any output state changed.
                let delta =
                    checked_output_delta(old_position, pos).expect("validated output translation");
                if delta != (0, 0).into() {
                    state.translate_floating_windows_on_output(&output.name(), delta);
                }
            }
        }
    }
    // Applying a new live scale switches cursor asset/cache keys. Drop
    // prepared buffers for scales no output advertises anymore so repeated
    // output changes cannot accumulate CPU buffers or per-renderer textures.
    // Connector removal performs the same reconciliation in
    // `disconnect_output`.
    let space = &state.space;
    if let Some(theme) = state.input.cursor_theme.as_mut() {
        theme.retain_scales(|scale| {
            space
                .outputs()
                .any(|output| output.current_scale().integer_scale() == scale)
        });
    }
    state.retile();
    state.refresh_output_heads();
    state.refresh_pointer_focus();
    true
}

impl Tide {
    /// The first `output { }` block that addresses the output called
    /// `output_name`: by connector name, or by the monitor's
    /// `make model serial` description once the output is mapped. A
    /// virtual output matches by name only, as it has no real monitor.
    /// Every per-output setting read at runtime goes through here, so a
    /// description block behaves exactly like a connector block.
    pub(crate) fn output_config_for(
        &self,
        output_name: &str,
    ) -> Option<&crate::config::OutputConfig> {
        let physical_output = self
            .output_by_name(output_name)
            .filter(|output| !self.is_virtual_output(output));
        let Some(output) = physical_output else {
            return self.config.outputs.iter().find(|o| o.name == output_name);
        };
        let physical = output.physical_properties();
        let serial = output_serial(&output);
        crate::config::OutputConfig::find(
            &self.config.outputs,
            output_name,
            &physical.make,
            &physical.model,
            serial.as_deref(),
        )
    }

    /// Checks a transaction without changing anything. A test that passes
    /// can still fail to apply, as the protocol allows.
    pub(crate) fn test_output_configuration(
        &mut self,
        requests: &[HeadRequest],
    ) -> Result<(), String> {
        let steps = self.resolve_output_configuration(requests)?;
        for step in &steps {
            let Some(target) = step.target else {
                continue;
            };
            if step.driver != Driver::Backend {
                continue;
            }
            match &step.output {
                Some(output) if output.current_mode() != Some(target.mode) => {
                    self.backend_step(|backend, _| backend.test_mode(output, target.mode))?
                }
                Some(_) => {}
                None => {
                    self.backend_step(|backend, _| backend.test_enable(&step.name, target.mode))?
                }
            }
        }
        Ok(())
    }

    /// Applies a transaction completely, or rolls every output back to
    /// where it was and returns why it failed.
    pub(crate) fn apply_output_configuration(
        &mut self,
        requests: &[HeadRequest],
    ) -> Result<(), String> {
        let steps = self.resolve_output_configuration(requests)?;
        self.begin_output_batch();
        let mut undo = Vec::new();
        let result = self
            .commit_backend_steps(&steps, &mut undo)
            .and_then(|()| self.commit_layout(&steps));
        if let Err(error) = &result {
            tracing::warn!(%error, "Output configuration failed; restoring the previous state");
            self.roll_back_outputs(undo);
        } else {
            self.output_layout_changed();
        }
        self.end_output_batch();
        result
    }

    fn backend_step(
        &mut self,
        f: impl FnOnce(&mut dyn super::output_heads::OutputBackend, &mut Tide) -> Result<(), String>,
    ) -> Result<(), String> {
        self.with_output_backend(f)
            .unwrap_or_else(|| Err("no output backend".to_string()))
    }

    /// Resolves every request into a concrete target and validates the
    /// whole result: modes, logical sizes, the desktop layout, and that a
    /// visible monitor stays enabled.
    fn resolve_output_configuration(&self, requests: &[HeadRequest]) -> Result<Vec<Step>, String> {
        let mut steps: Vec<Step> = Vec::with_capacity(requests.len());
        let mut sizes: Vec<Option<Size<i32, Logical>>> = Vec::with_capacity(requests.len());
        let mut auto_place: Vec<usize> = Vec::new();
        for request in requests {
            let name = &request.name;
            if steps.iter().any(|step| &step.name == name) {
                return Err(format!("{name} is configured twice"));
            }
            let output = self.output_by_name(name);
            let disabled = match &output {
                Some(_) => None,
                None => Some(
                    self.disabled_head(name)
                        .ok_or_else(|| format!("no head named {name}"))?,
                ),
            };
            let driver = match &output {
                Some(output) if self.is_virtual_output(output) => Driver::Virtual,
                _ if self.has_output_backend() => Driver::Backend,
                _ => Driver::Fixed,
            };
            let Some(enable) = &request.enable else {
                match (&output, driver) {
                    (Some(_), Driver::Virtual) => {
                        return Err(format!(
                            "{name} is a virtual output; remove it with remove-virtual-output"
                        ))
                    }
                    (Some(_), Driver::Fixed) => {
                        return Err(format!("{name} cannot be disabled on this backend"))
                    }
                    _ => {}
                }
                steps.push(Step {
                    name: name.clone(),
                    output,
                    driver,
                    target: None,
                });
                sizes.push(None);
                continue;
            };

            let current = output.as_ref().and_then(Output::current_mode);
            let mut modes: Vec<HeadMode> = match (&output, disabled) {
                (Some(output), _) => output_modes(output),
                (None, Some(head)) => head.modes.clone(),
                (None, None) => Vec::new(),
            };
            if let Some(mode) = current {
                if !modes.iter().any(|entry| entry.mode == mode) {
                    modes.push(HeadMode {
                        mode,
                        preferred: false,
                    });
                }
            }
            let mode = match enable.mode {
                ModeRequest::Keep => current.or_else(|| default_head_mode(name, &modes)),
                ModeRequest::Exact(mode) => {
                    modes.iter().any(|entry| entry.mode == mode).then_some(mode)
                }
                ModeRequest::Custom {
                    width,
                    height,
                    refresh_mhz,
                } if driver == Driver::Virtual => {
                    let refresh = if refresh_mhz > 0 {
                        u32::try_from(refresh_mhz).ok()
                    } else {
                        current.and_then(|mode| u32::try_from(mode.refresh).ok())
                    };
                    Some(
                        super::output_lifecycle::virtual_mode(width, height, refresh)
                            .map_err(|error| format!("{name}: {error}"))?,
                    )
                }
                ModeRequest::Custom {
                    width,
                    height,
                    refresh_mhz,
                } => match_mode(&modes, width, height, refresh_mhz),
            }
            .ok_or_else(|| format!("{name}: the requested mode is not available"))?;
            if driver == Driver::Fixed && Some(mode) != current {
                return Err(format!("{name}: this backend cannot change modes"));
            }

            // The block that addresses this head: by connector name, or by
            // the monitor's `make model serial` description (niri's second
            // addressing form). Facts come from the live output when it has
            // one, else the disabled head the backend published.
            let (make, model, serial) = match output.as_ref() {
                Some(output) => {
                    let physical = output.physical_properties();
                    (physical.make, physical.model, output_serial(output))
                }
                None => match disabled {
                    Some(head) => (
                        head.make.clone(),
                        head.model.clone(),
                        head.serial_number.clone(),
                    ),
                    None => (String::new(), String::new(), None),
                },
            };
            let configured = crate::config::OutputConfig::find(
                &self.config.outputs,
                name,
                &make,
                &model,
                serial.as_deref(),
            );
            let transform = enable
                .transform
                .or_else(|| output.as_ref().map(Output::current_transform))
                .unwrap_or_else(|| {
                    configured
                        .map(|config| config.transform.to_transform())
                        .unwrap_or_default()
                });
            let scale = enable
                .scale
                .or_else(|| {
                    output
                        .as_ref()
                        .map(|output| output.current_scale().fractional_scale())
                })
                .unwrap_or_else(|| {
                    // A head coming up without a scale takes its block's
                    // scale, else the automatic one for the chosen mode.
                    configured
                        .and_then(|config| config.scale)
                        .unwrap_or_else(|| {
                            let physical = disabled.map_or((0, 0), |head| head.physical_size);
                            auto_scale(physical, (mode.size.w, mode.size.h))
                        })
                });
            let size = logical_output_size(mode.size, transform, scale).ok_or_else(|| {
                format!("{name}: mode, transform and scale do not fit the logical desktop")
            })?;
            let position = enable.position.or_else(|| {
                output
                    .as_ref()
                    .and_then(|output| self.space.output_geometry(output))
                    .map(|geo| geo.loc)
            });
            if position.is_none() {
                auto_place.push(steps.len());
            }
            steps.push(Step {
                name: name.clone(),
                output,
                driver,
                target: Some(OutputSetup {
                    mode,
                    transform,
                    scale,
                    position: position.unwrap_or_default(),
                }),
            });
            sizes.push(Some(size));
        }

        // Outputs the request leaves out keep their geometry.
        let mut rects: Vec<Rectangle<i32, Logical>> = self
            .space
            .outputs()
            .filter(|output| !steps.iter().any(|step| step.name == output.name()))
            .filter_map(|output| self.space.output_geometry(output))
            .collect();
        for (index, (step, size)) in steps.iter().zip(&sizes).enumerate() {
            if let (Some(target), Some(size)) = (step.target, size) {
                if !auto_place.contains(&index) {
                    rects.push(Rectangle::new(target.position, *size));
                }
            }
        }
        for index in auto_place {
            let Some(size) = sizes[index] else {
                continue;
            };
            let (position, _) = resolve_output_position(rects.iter().copied(), None, size)
                .ok_or_else(|| {
                    format!("no room for {} in the logical desktop", steps[index].name)
                })?;
            if let Some(target) = steps[index].target.as_mut() {
                target.position = position;
            }
            rects.push(Rectangle::new(position, size));
        }
        validate_desktop_layout(rects.iter().copied()).map_err(|error| {
            format!("the new layout does not fit the logical desktop: {error:?}")
        })?;
        for step in &steps {
            if let (Some(output), Some(target)) = (&step.output, step.target) {
                let old = self
                    .space
                    .output_geometry(output)
                    .map(|geo| geo.loc)
                    .unwrap_or_default();
                checked_output_delta(old, target.position)
                    .ok_or_else(|| format!("{}: the move is too far", step.name))?;
            }
        }

        // Keep a monitor a person can see, as niri refuses a configuration
        // that turns every output off.
        let had_visible = self.physical_outputs().next().is_some();
        let keeps_visible = self
            .physical_outputs()
            .any(|output| !steps.iter().any(|step| step.name == output.name()))
            || steps
                .iter()
                .any(|step| step.target.is_some() && step.driver != Driver::Virtual);
        if had_visible && !keeps_visible {
            return Err("at least one monitor must stay enabled".to_string());
        }
        Ok(steps)
    }

    /// Backend side of a transaction, in sway's order: modes of enabled
    /// heads, then heads coming up, then heads going down (the most
    /// disruptive step runs last so an earlier failure never strands
    /// windows). Every completed step leaves an undo entry.
    fn commit_backend_steps(&mut self, steps: &[Step], undo: &mut Vec<Undo>) -> Result<(), String> {
        for step in steps {
            let (Some(output), Some(target)) = (&step.output, step.target) else {
                continue;
            };
            let Some(old) = output.current_mode() else {
                continue;
            };
            if old == target.mode {
                continue;
            }
            if step.driver == Driver::Backend {
                self.backend_step(|backend, _| backend.set_mode(output, target.mode))?;
            }
            let preferred = output.preferred_mode();
            // A real connector keeps its own preferred mode; a virtual
            // output's one mode is always its preferred one.
            let new_preferred = (step.driver != Driver::Backend).then_some(target.mode);
            self.set_output_mode(output, target.mode, new_preferred);
            undo.push(Undo::Mode {
                output: output.clone(),
                driver: step.driver,
                mode: old,
                preferred,
            });
        }
        for step in steps {
            let (None, Some(target)) = (&step.output, step.target) else {
                continue;
            };
            self.backend_step(|backend, state| backend.enable(state, &step.name, target))?;
            undo.push(Undo::Enabled(step.name.clone()));
        }
        for step in steps {
            let (Some(output), None) = (&step.output, step.target) else {
                continue;
            };
            let Some(mode) = output.current_mode() else {
                continue;
            };
            let setup = OutputSetup {
                mode,
                transform: output.current_transform(),
                scale: output.current_scale().fractional_scale(),
                position: self
                    .space
                    .output_geometry(output)
                    .map(|geo| geo.loc)
                    .unwrap_or_default(),
            };
            self.backend_step(|backend, state| backend.disable(state, output))?;
            undo.push(Undo::Disabled {
                name: step.name.clone(),
                setup,
            });
        }
        Ok(())
    }

    /// Logical side: position, transform and scale of every head that
    /// stays enabled, like sway's `finalize_output_config` pass.
    ///
    /// Steps match outputs by name, not by `step.output`: a head enabled in
    /// this transaction had no output when it was resolved, and the backend
    /// may have placed it elsewhere because another head had not moved yet.
    fn commit_layout(&mut self, steps: &[Step]) -> Result<(), String> {
        let changes: Vec<(Output, OutputChange)> = self
            .space
            .outputs()
            .cloned()
            .map(|output| {
                let name = output.name();
                let target = steps
                    .iter()
                    .find(|step| step.name == name)
                    .and_then(|step| step.target);
                let change = match target {
                    None => OutputChange::default(),
                    Some(target) => OutputChange {
                        position: self
                            .space
                            .output_geometry(&output)
                            .is_none_or(|geo| geo.loc != target.position)
                            .then_some(target.position),
                        transform: (output.current_transform() != target.transform)
                            .then_some(target.transform),
                        scale: (output.current_scale().fractional_scale() != target.scale)
                            .then_some(target.scale),
                    },
                };
                (output, change)
            })
            .collect();
        if apply_output_changes(self, &changes) {
            Ok(())
        } else {
            Err("the new layout does not fit the logical desktop".to_string())
        }
    }

    fn roll_back_outputs(&mut self, undo: Vec<Undo>) {
        for entry in undo.into_iter().rev() {
            match entry {
                Undo::Mode {
                    output,
                    driver,
                    mode,
                    preferred,
                } => {
                    if driver == Driver::Backend {
                        if let Err(error) =
                            self.backend_step(|backend, _| backend.set_mode(&output, mode))
                        {
                            tracing::error!(name = %output.name(), %error, "Could not restore the previous mode");
                        }
                    }
                    self.set_output_mode(&output, mode, preferred);
                }
                Undo::Enabled(name) => {
                    let Some(output) = self.output_by_name(&name) else {
                        continue;
                    };
                    if let Err(error) =
                        self.backend_step(|backend, state| backend.disable(state, &output))
                    {
                        tracing::error!(name, %error, "Could not disable an output again");
                    }
                }
                Undo::Disabled { name, setup } => {
                    if let Err(error) =
                        self.backend_step(|backend, state| backend.enable(state, &name, setup))
                    {
                        tracing::error!(name, %error, "Could not enable an output again");
                    }
                }
            }
        }
        self.output_layout_changed();
    }

    /// Publishes a new mode on `output` and re-lays out what depends on its
    /// size. The backend has already switched scanout.
    fn set_output_mode(&mut self, output: &Output, mode: Mode, preferred: Option<Mode>) {
        output.change_current_state(Some(mode), None, None, None);
        if let Some(preferred) = preferred {
            output.set_preferred(preferred);
        }
        layer_map_for_output(output).arrange();
        self.refresh_lock_surface_geometry(output);
        self.request_redraw();
    }
}
