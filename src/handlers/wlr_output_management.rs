//! Hand-rolled wlr-output-management-unstable-v1 support for runtime output
//! inspection and layout changes. Position, transform, and scale apply to an
//! enabled head through `Output` and `Space` state.
//!
//! Mode changes and disabling heads are rejected because they require DRM
//! modeset negotiation that this protocol layer does not own. Each head
//! therefore advertises only its current mode, marked preferred.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use smithay::output::{Output, Scale, WeakOutput};
use smithay::reexports::wayland_server::{
    backend::{ClientId, GlobalId},
    protocol::wl_output::Transform as WlTransform,
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
};
use smithay::utils::{Logical, Point, Rectangle, Transform};
use wayland_protocols_wlr::output_management::v1::server::{
    zwlr_output_configuration_head_v1::{self, ZwlrOutputConfigurationHeadV1},
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};

use crate::{
    output_layout::{checked_output_delta, logical_output_size, validate_desktop_layout},
    Smallvil,
};

/// Highest version this hand-rolled implementation advertises. v4 only adds
/// adaptive_sync (VRR), which TideWM doesn't support on any backend yet;
/// v3's head `release` request is otherwise the newest thing clients need.
const VERSION: u32 = 3;

fn wl_transform_to_smithay(t: WlTransform) -> Transform {
    match t {
        WlTransform::Normal => Transform::Normal,
        WlTransform::_90 => Transform::_90,
        WlTransform::_180 => Transform::_180,
        WlTransform::_270 => Transform::_270,
        WlTransform::Flipped => Transform::Flipped,
        WlTransform::Flipped90 => Transform::Flipped90,
        WlTransform::Flipped180 => Transform::Flipped180,
        WlTransform::Flipped270 => Transform::Flipped270,
        _ => Transform::Normal,
    }
}

struct HeadResources {
    manager: ZwlrOutputManagerV1,
    head: ZwlrOutputHeadV1,
    mode: ZwlrOutputModeV1,
}

struct TrackedHead {
    output: Output,
    resources: Vec<HeadResources>,
}

/// Global state: every bound `zwlr_output_manager_v1` instance and every
/// live head's per-client resources, so a hotplug or a live property change
/// can be replayed/broadcast to all of them.
pub struct WlrOutputManagementState {
    #[allow(dead_code)]
    global: GlobalId,
    dh: DisplayHandle,
    instances: Vec<ZwlrOutputManagerV1>,
    heads: Vec<TrackedHead>,
    current_serial: u32,
}

impl WlrOutputManagementState {
    pub fn new(dh: &DisplayHandle) -> Self {
        let global = dh.create_global::<Smallvil, ZwlrOutputManagerV1, ()>(VERSION, ());
        Self {
            global,
            dh: dh.clone(),
            instances: Vec::new(),
            heads: Vec::new(),
            current_serial: 0,
        }
    }

    /// Reconciles tracked heads against `space`'s live outputs, creates
    /// resources for any head a bound manager hasn't seen yet, resends
    /// every live head's current dynamic properties (enabled/current_mode/
    /// position/transform/scale -- never the static ones, which don't
    /// change over a head's lifetime and are only sent once, at creation),
    /// sends `finished` for heads that disappeared, and finally broadcasts
    /// a fresh `done` serial. Call after any hotplug (map_output/
    /// unmap_output) or after a live output-management apply.
    pub fn refresh(&mut self, space: &crate::tide_core::window_space::WindowSpace) {
        let outputs: Vec<Output> = space.outputs().cloned().collect();

        for output in &outputs {
            if !self.heads.iter().any(|h| &h.output == output) {
                self.heads.push(TrackedHead {
                    output: output.clone(),
                    resources: Vec::new(),
                });
            }
        }

        self.heads.retain(|h| {
            let live = outputs.contains(&h.output);
            if !live {
                for r in &h.resources {
                    r.head.finished();
                }
            }
            live
        });

        for head in &mut self.heads {
            for manager in &self.instances {
                if !head.resources.iter().any(|r| &r.manager == manager) {
                    if let Some(r) = create_head_resources(&self.dh, manager, &head.output) {
                        send_static_head_properties(&r, &head.output);
                        head.resources.push(r);
                    }
                }
            }
        }

        for head in &self.heads {
            let geo = space.output_geometry(&head.output);
            for r in &head.resources {
                send_dynamic_head_properties(r, &head.output, geo);
            }
        }

        self.current_serial = self.current_serial.wrapping_add(1);
        for manager in &self.instances {
            manager.done(self.current_serial);
        }
    }
}

/// Creates the per-client head+mode resource pair for `output` and sends
/// the `head`/`mode` introduction events. Property events are the caller's
/// job (see `send_static_head_properties`/`send_dynamic_head_properties`).
fn create_head_resources(
    dh: &DisplayHandle,
    manager: &ZwlrOutputManagerV1,
    output: &Output,
) -> Option<HeadResources> {
    let client = dh.get_client(manager.id()).ok()?;
    let head = client
        .create_resource::<ZwlrOutputHeadV1, WeakOutput, Smallvil>(
            dh,
            manager.version(),
            output.downgrade(),
        )
        .ok()?;
    manager.head(&head);
    let mode = client
        .create_resource::<ZwlrOutputModeV1, WeakOutput, Smallvil>(
            dh,
            manager.version(),
            output.downgrade(),
        )
        .ok()?;
    head.mode(&mode);
    Some(HeadResources {
        manager: manager.clone(),
        head,
        mode,
    })
}

/// Name/description/physical_size/make/model/serial_number (and the one
/// mode's size/refresh/preferred) -- sent once, right after creation. Per
/// spec these never change over a head's lifetime.
fn send_static_head_properties(r: &HeadResources, output: &Output) {
    r.head.name(output.name());
    r.head.description(output.description());
    let props = output.physical_properties();
    if props.size.w > 0 && props.size.h > 0 {
        r.head.physical_size(props.size.w, props.size.h);
    }
    if r.head.version() >= 2 {
        r.head.make(props.make.clone());
        r.head.model(props.model.clone());
        r.head.serial_number(props.serial_number.clone());
    }
    if let Some(mode) = output.current_mode() {
        r.mode.size(mode.size.w, mode.size.h);
        r.mode.refresh(mode.refresh);
        r.mode.preferred();
    }
}

/// enabled/current_mode/position/transform/scale -- resent on every
/// `refresh()`, since these are exactly the properties output-management
/// apply can change live.
fn send_dynamic_head_properties(
    r: &HeadResources,
    output: &Output,
    geo: Option<Rectangle<i32, Logical>>,
) {
    // TideWM never tracks a head that isn't currently mapped (see the
    // module doc comment), so this is always enabled.
    r.head.enabled(1);
    if output.current_mode().is_some() {
        r.head.current_mode(&r.mode);
    }
    if let Some(geo) = geo {
        r.head.position(geo.loc.x, geo.loc.y);
    }
    r.head.transform(output.current_transform().into());
    r.head.scale(output.current_scale().fractional_scale());
}

impl GlobalDispatch<ZwlrOutputManagerV1, ()> for Smallvil {
    fn can_view(client: Client, _data: &()) -> bool {
        crate::state::trusted_client(&client)
    }

    fn bind(
        state: &mut Self,
        dh: &DisplayHandle,
        _client: &Client,
        resource: New<ZwlrOutputManagerV1>,
        _data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        let manager = data_init.init(resource, ());
        let mgmt = &mut state.wlr_output_management_state;
        for head in &mut mgmt.heads {
            if let Some(r) = create_head_resources(dh, &manager, &head.output) {
                send_static_head_properties(&r, &head.output);
                head.resources.push(r);
            }
        }
        // Dynamic properties for the freshly-created resources: needs
        // `state.space` for position, which isn't reachable from `mgmt`
        // alone, so this is a second pass over the same heads.
        for head in &state.wlr_output_management_state.heads {
            let geo = state.space.output_geometry(&head.output);
            if let Some(r) = head.resources.last() {
                send_dynamic_head_properties(r, &head.output, geo);
            }
        }
        let mgmt = &mut state.wlr_output_management_state;
        manager.done(mgmt.current_serial);
        mgmt.instances.push(manager);
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for Smallvil {
    fn request(
        state: &mut Self,
        _client: &Client,
        manager: &ZwlrOutputManagerV1,
        request: zwlr_output_manager_v1::Request,
        _data: &(),
        _dh: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwlr_output_manager_v1::Request::CreateConfiguration { id, serial } => {
                data_init.init(
                    id,
                    ConfigurationData(Arc::new(Mutex::new(ConfigurationInner {
                        created_serial: serial,
                        used: false,
                        ops: HashMap::new(),
                    }))),
                );
            }
            zwlr_output_manager_v1::Request::Stop => {
                manager.finished();
                let mgmt = &mut state.wlr_output_management_state;
                mgmt.instances.retain(|m| m != manager);
                for head in &mut mgmt.heads {
                    head.resources
                        .retain(|resource| &resource.manager != manager);
                }
            }
            _ => {}
        }
    }

    fn destroyed(state: &mut Self, _client: ClientId, resource: &ZwlrOutputManagerV1, _data: &()) {
        let mgmt = &mut state.wlr_output_management_state;
        mgmt.instances.retain(|m| m != resource);
        for head in &mut mgmt.heads {
            head.resources
                .retain(|head_resource| &head_resource.manager != resource);
        }
    }
}

impl Dispatch<ZwlrOutputHeadV1, WeakOutput> for Smallvil {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _resource: &ZwlrOutputHeadV1,
        _request: zwlr_output_head_v1::Request,
        _data: &WeakOutput,
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        // Only request is `release` (destructor); nothing to do beyond the
        // `destroyed` cleanup below.
    }

    fn destroyed(
        state: &mut Self,
        _client: ClientId,
        resource: &ZwlrOutputHeadV1,
        _data: &WeakOutput,
    ) {
        for head in &mut state.wlr_output_management_state.heads {
            head.resources.retain(|r| &r.head != resource);
        }
    }
}

impl Dispatch<ZwlrOutputModeV1, WeakOutput> for Smallvil {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _resource: &ZwlrOutputModeV1,
        _request: zwlr_output_mode_v1::Request,
        _data: &WeakOutput,
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
    }
}

/// One requested change to a single head within an in-flight configuration
/// transaction. `Disabled` is always unsupported for v1 (see module doc);
/// kept as its own variant rather than folded into `Enabled` so
/// `finish_configuration` can flag it without needing a sentinel value.
enum HeadOp {
    Disabled,
    Enabled(EnabledHeadConfig),
}

#[derive(Default)]
struct EnabledHeadConfig {
    position: Option<(i32, i32)>,
    transform: Option<Transform>,
    scale: Option<f64>,
    /// Set by `set_custom_mode`; `None` means "keep the current mode".
    /// `set_mode` never populates this: the only mode we ever advertise
    /// *is* the head's current one, so referencing it back is always a
    /// no-op by construction (see module doc).
    custom_mode: Option<(i32, i32, i32)>,
    mode_assigned: bool,
    position_set: bool,
    transform_set: bool,
    scale_set: bool,
}

struct ConfigurationInner {
    /// The serial the client passed to `create_configuration`, compared
    /// against `WlrOutputManagementState::current_serial` at apply/test
    /// time. A mismatch means the output state changed after this
    /// configuration was built -- the race-safety valve the protocol's own
    /// `cancelled` event exists for, no other validation needed.
    created_serial: u32,
    used: bool,
    ops: HashMap<Output, HeadOp>,
}

#[derive(Clone)]
struct ConfigurationData(Arc<Mutex<ConfigurationInner>>);

struct ConfigHeadData {
    config: ConfigurationData,
    /// `None` if the head vanished (disconnected) between the client
    /// learning its id and this `enable_head` request arriving. Every
    /// request on the resulting resource is then a harmless no-op; the
    /// client sees the race play out as `cancelled` at apply/test time via
    /// the stale-serial check, same as any other hotplug race.
    output: Option<WeakOutput>,
}

impl Dispatch<ZwlrOutputConfigurationV1, ConfigurationData> for Smallvil {
    fn request(
        state: &mut Self,
        _client: &Client,
        resource: &ZwlrOutputConfigurationV1,
        request: zwlr_output_configuration_v1::Request,
        data: &ConfigurationData,
        _dh: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        use zwlr_output_configuration_v1::{Error, Request};

        match request {
            Request::EnableHead { id, head } => {
                let output = head.data::<WeakOutput>().and_then(WeakOutput::upgrade);
                data_init.init(
                    id,
                    ConfigHeadData {
                        config: data.clone(),
                        output: output.as_ref().map(Output::downgrade),
                    },
                );
                let Some(output) = output else {
                    return;
                };
                let mut inner = data.0.lock().unwrap();
                if inner.used {
                    resource.post_error(Error::AlreadyUsed, "enable_head after apply/test");
                    return;
                }
                if inner.ops.contains_key(&output) {
                    resource.post_error(Error::AlreadyConfiguredHead, "head already configured");
                    return;
                }
                inner
                    .ops
                    .insert(output, HeadOp::Enabled(EnabledHeadConfig::default()));
            }
            Request::DisableHead { head } => {
                let Some(output) = head.data::<WeakOutput>().and_then(WeakOutput::upgrade) else {
                    return;
                };
                let mut inner = data.0.lock().unwrap();
                if inner.used {
                    resource.post_error(Error::AlreadyUsed, "disable_head after apply/test");
                    return;
                }
                if inner.ops.contains_key(&output) {
                    resource.post_error(Error::AlreadyConfiguredHead, "head already configured");
                    return;
                }
                inner.ops.insert(output, HeadOp::Disabled);
            }
            Request::Apply => finish_configuration(state, resource, data, true),
            Request::Test => finish_configuration(state, resource, data, false),
            Request::Destroy => {}
            _ => {}
        }
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, ConfigHeadData> for Smallvil {
    fn request(
        _state: &mut Self,
        _client: &Client,
        resource: &ZwlrOutputConfigurationHeadV1,
        request: zwlr_output_configuration_head_v1::Request,
        data: &ConfigHeadData,
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        use zwlr_output_configuration_head_v1::{Error, Request};

        let Some(output) = data.output.as_ref().and_then(WeakOutput::upgrade) else {
            return;
        };
        let mut inner = data.config.0.lock().unwrap();
        let Some(HeadOp::Enabled(cfg)) = inner.ops.get_mut(&output) else {
            return;
        };

        match request {
            Request::SetMode { mode } => {
                if cfg.mode_assigned {
                    resource.post_error(Error::AlreadySet, "mode already set");
                    return;
                }
                if !mode
                    .data::<WeakOutput>()
                    .is_some_and(|mode_output| mode_output == &output)
                {
                    resource.post_error(Error::InvalidMode, "mode does not belong to this head");
                    return;
                }
                cfg.mode_assigned = true;
            }
            Request::SetCustomMode {
                width,
                height,
                refresh,
            } => {
                if cfg.mode_assigned {
                    resource.post_error(Error::AlreadySet, "mode already set");
                    return;
                }
                if width <= 0 || height <= 0 {
                    resource.post_error(Error::InvalidCustomMode, "width/height must be positive");
                    return;
                }
                cfg.mode_assigned = true;
                cfg.custom_mode = Some((width, height, refresh));
            }
            Request::SetPosition { x, y } => {
                if cfg.position_set {
                    resource.post_error(Error::AlreadySet, "position already set");
                    return;
                }
                // The wire value is full-range i32 and there is no
                // per-field invalid_position error. Keep it intact here;
                // `finish_configuration` validates the complete proposed
                // desktop and returns the configuration-level `failed`
                // event when its edges or span do not fit logical i32.
                cfg.position_set = true;
                cfg.position = Some((x, y));
            }
            Request::SetTransform { transform } => {
                if cfg.transform_set {
                    resource.post_error(Error::AlreadySet, "transform already set");
                    return;
                }
                let WEnum::Value(transform) = transform else {
                    resource.post_error(Error::InvalidTransform, "transform outside enum range");
                    return;
                };
                cfg.transform_set = true;
                cfg.transform = Some(wl_transform_to_smithay(transform));
            }
            Request::SetScale { scale } => {
                if cfg.scale_set {
                    resource.post_error(Error::AlreadySet, "scale already set");
                    return;
                }
                if !scale.is_finite() || scale <= 0.0 {
                    resource.post_error(Error::InvalidScale, "scale must be finite and positive");
                    return;
                }
                cfg.scale_set = true;
                cfg.scale = Some(scale);
            }
            _ => {}
        }
    }
}

/// Shared `apply`/`test` handling: validates the transaction (already-used,
/// stale serial, every live head covered), decides whether the whole batch
/// is within what this first pass supports, and -- only for `apply`, and
/// only if supported -- actually mutates `Output`/`Space` state before
/// replying. Never applies a partial batch: either everything requested is
/// supported and all of it lands, or none of it does and the client gets
/// `failed`.
/// A live change to one output: `None` keeps the current value. Shared by
/// the wlr-output-management protocol and config hot reload so both go
/// through the same validation and apply path.
#[derive(Debug, Clone, Default)]
pub(crate) struct OutputChange {
    pub position: Option<Point<i32, Logical>>,
    pub transform: Option<Transform>,
    pub scale: Option<f64>,
    /// Only the current mode can be kept; anything else is unsupported here.
    pub custom_mode: Option<(i32, i32, i32)>,
}

/// Proposed logical rectangle of every changed output, or `None` when a
/// change needs a modeset or leaves the logical desktop invalid.
fn proposed_output_layout(
    state: &Smallvil,
    changes: &[(Output, OutputChange)],
) -> Option<Vec<Rectangle<i32, Logical>>> {
    changes
        .iter()
        .map(|(output, change)| {
            let mode = output.current_mode()?;
            if change.custom_mode.is_some_and(|(w, h, r)| {
                mode.size.w != w || mode.size.h != h || (r != 0 && mode.refresh != r)
            }) {
                return None;
            }
            let transform = change
                .transform
                .unwrap_or_else(|| output.current_transform());
            let scale = change
                .scale
                .unwrap_or_else(|| output.current_scale().fractional_scale());
            let size = logical_output_size(mode.size, transform, scale)?;
            let position = change
                .position
                .or_else(|| state.space.output_geometry(output).map(|geo| geo.loc))?;
            let old_position = state.space.output_geometry(output)?.loc;
            checked_output_delta(old_position, position)?;
            Some(Rectangle::new(position, size))
        })
        .collect()
}

/// Whether `changes` (one entry per live output) would be applied.
pub(crate) fn output_changes_supported(
    state: &Smallvil,
    changes: &[(Output, OutputChange)],
) -> bool {
    proposed_output_layout(state, changes)
        .is_some_and(|rects| validate_desktop_layout(rects.iter().copied()).is_ok())
}

/// Validates `changes` as one transaction and applies them: transform,
/// scale and position, floating windows follow their output, layer shells
/// re-arrange, and the desktop retiles. Returns `false` (and changes
/// nothing) when the result would need a modeset or an invalid layout.
pub(crate) fn apply_output_changes(
    state: &mut Smallvil,
    changes: &[(Output, OutputChange)],
) -> bool {
    if !output_changes_supported(state, changes) {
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
        smithay::desktop::layer_map_for_output(output).arrange();
        if let Some(pos) = change.position {
            state.space.map_output(output, pos);
            // Tiling recomputes from the output area; floating geometry
            // must be translated by the same output movement explicitly.
            if let Some(old_position) = old_position {
                // The transaction validator proved this exact translation
                // fits the coordinate domain before any output state was
                // mutated.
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
    // Connector removal performs the same reconciliation after unmapping
    // its output in the udev backend.
    let space = &state.space;
    if let Some(theme) = state.input.cursor_theme.as_mut() {
        theme.retain_scales(|scale| {
            space
                .outputs()
                .any(|output| output.current_scale().integer_scale() == scale)
        });
    }
    state.retile();
    state.wlr_output_management_state.refresh(&state.space);
    state.refresh_pointer_focus();
    true
}

fn finish_configuration(
    state: &mut Smallvil,
    resource: &ZwlrOutputConfigurationV1,
    data: &ConfigurationData,
    is_apply: bool,
) {
    use zwlr_output_configuration_v1::Error;

    let mut inner = data.0.lock().unwrap();
    if inner.used {
        resource.post_error(Error::AlreadyUsed, "apply/test already sent");
        return;
    }
    inner.used = true;

    if inner.created_serial != state.wlr_output_management_state.current_serial {
        resource.cancelled();
        return;
    }

    let live_heads: Vec<Output> = state.space.outputs().cloned().collect();
    if live_heads.iter().any(|o| !inner.ops.contains_key(o)) {
        resource.post_error(Error::UnconfiguredHead, "not every head was configured");
        return;
    }
    if inner.ops.keys().any(|o| !live_heads.contains(o)) {
        // A configured head disconnected mid-transaction.
        resource.cancelled();
        return;
    }

    let changes: Option<Vec<(Output, OutputChange)>> = inner
        .ops
        .iter()
        .map(|(output, op)| match op {
            HeadOp::Enabled(cfg) => Some((
                output.clone(),
                OutputChange {
                    position: cfg.position.map(Into::into),
                    transform: cfg.transform,
                    scale: cfg.scale,
                    custom_mode: cfg.custom_mode,
                },
            )),
            // Disabling heads needs a DRM modeset this layer does not own.
            HeadOp::Disabled => None,
        })
        .collect();
    let supported = match changes {
        Some(changes) if is_apply => apply_output_changes(state, &changes),
        Some(changes) => output_changes_supported(state, &changes),
        None => false,
    };
    if !supported {
        tracing::warn!(
            "Rejected output configuration whose mode or complete logical desktop is unsupported"
        );
        resource.failed();
        return;
    }

    resource.succeeded();
}
