//! Hand-rolled wlr-output-management-unstable-v1: every connected head,
//! enabled or disabled, with every mode its backend can drive, and
//! transactional configuration of mode, position, transform, scale and
//! enabled state.
//!
//! Heads come from `Tide::output_head_states` snapshots, keyed by name
//! with a fresh id each time a head appears, and are diffed against what
//! clients last saw (niri's `OutputManagementManagerState::notify_changes`
//! works the same way). Requests only record what a client asked for;
//! `test` and `apply` hand the complete set to the shared output
//! transaction in `tide_core/state/output_config.rs`, which validates
//! everything first and rolls every output back when an apply fails.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use smithay::output::Mode;
use smithay::reexports::wayland_server::{
    backend::{ClientId, GlobalId},
    protocol::wl_output::Transform as WlTransform,
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
};
use smithay::utils::Transform;
use wayland_protocols_wlr::output_management::v1::server::{
    zwlr_output_configuration_head_v1::{self, ZwlrOutputConfigurationHeadV1},
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};

use crate::{
    state::{
        output_heads::{HeadMode, HeadState},
        EnableRequest, HeadRequest, ModeRequest,
    },
    Tide,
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

/// Identity of one appearance of a head. A head that disappears and comes
/// back gets a new id, so objects from before can never configure it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HeadId(u64);

/// A mode object's head and value.
#[derive(Debug, Clone, Copy)]
pub struct ModeData {
    head: HeadId,
    mode: Mode,
}

struct TrackedHead {
    id: HeadId,
    state: HeadState,
}

/// One head as one manager instance knows it.
struct ClientHead {
    id: HeadId,
    head: ZwlrOutputHeadV1,
    modes: Vec<(HeadMode, ZwlrOutputModeV1)>,
}

struct ManagerEntry {
    manager: ZwlrOutputManagerV1,
    heads: Vec<ClientHead>,
}

/// Global state: every bound manager with the head and mode objects it
/// was given, and the head snapshot clients last saw.
pub struct WlrOutputManagementState {
    #[allow(dead_code)]
    global: GlobalId,
    dh: DisplayHandle,
    managers: Vec<ManagerEntry>,
    heads: Vec<TrackedHead>,
    next_head_id: u64,
    current_serial: u32,
}

impl WlrOutputManagementState {
    pub fn new(dh: &DisplayHandle) -> Self {
        let global = dh.create_global::<Tide, ZwlrOutputManagerV1, ()>(VERSION, ());
        Self {
            global,
            dh: dh.clone(),
            managers: Vec::new(),
            heads: Vec::new(),
            next_head_id: 1,
            current_serial: 0,
        }
    }

    /// Diffs `new` against the last snapshot: heads that went away get
    /// `finished`, new heads are introduced, changed heads get their new
    /// modes and dynamic properties, and a fresh `done` serial follows when
    /// anything changed.
    pub(crate) fn update(&mut self, new: Vec<HeadState>) {
        let Self {
            dh,
            managers,
            heads,
            next_head_id,
            current_serial,
            ..
        } = self;
        let mut changed = false;

        heads.retain(|tracked| {
            if new.iter().any(|head| head.name == tracked.state.name) {
                return true;
            }
            changed = true;
            for entry in managers.iter_mut() {
                entry.heads.retain(|client_head| {
                    if client_head.id != tracked.id {
                        return true;
                    }
                    for (_, mode) in &client_head.modes {
                        mode.finished();
                    }
                    client_head.head.finished();
                    false
                });
            }
            false
        });

        for head in new {
            if let Some(tracked) = heads.iter_mut().find(|t| t.state.name == head.name) {
                if tracked.state == head {
                    continue;
                }
                changed = true;
                for entry in managers.iter_mut() {
                    if let Some(client_head) =
                        entry.heads.iter_mut().find(|known| known.id == tracked.id)
                    {
                        update_client_head(dh, client_head, &tracked.state, &head);
                    }
                }
                tracked.state = head;
            } else {
                changed = true;
                let id = HeadId(*next_head_id);
                *next_head_id += 1;
                for entry in managers.iter_mut() {
                    if let Some(client_head) = create_client_head(dh, &entry.manager, id, &head) {
                        entry.heads.push(client_head);
                    }
                }
                heads.push(TrackedHead { id, state: head });
            }
        }

        if changed {
            *current_serial = current_serial.wrapping_add(1);
            for entry in managers.iter() {
                entry.manager.done(*current_serial);
            }
        }
    }

    fn forget_manager(&mut self, manager: &ZwlrOutputManagerV1) {
        self.managers.retain(|entry| &entry.manager != manager);
    }
}

/// Introduces a head and all of its properties to one manager.
fn create_client_head(
    dh: &DisplayHandle,
    manager: &ZwlrOutputManagerV1,
    id: HeadId,
    state: &HeadState,
) -> Option<ClientHead> {
    let client = dh.get_client(manager.id()).ok()?;
    let head = client
        .create_resource::<ZwlrOutputHeadV1, HeadId, Tide>(dh, manager.version(), id)
        .ok()?;
    manager.head(&head);
    head.name(state.name.clone());
    head.description(state.description.clone());
    if state.physical_size.0 > 0 && state.physical_size.1 > 0 {
        head.physical_size(state.physical_size.0, state.physical_size.1);
    }
    let mut client_head = ClientHead {
        id,
        head,
        modes: Vec::with_capacity(state.modes.len()),
    };
    for mode in &state.modes {
        add_mode(dh, &client, &mut client_head, *mode);
    }
    send_dynamic_properties(&client_head, state);
    if client_head.head.version() >= 2 {
        client_head.head.make(state.make.clone());
        client_head.head.model(state.model.clone());
        // Optional in the protocol: an unknown serial sends nothing, as
        // wlroots and niri do, rather than a placeholder.
        if let Some(serial) = &state.serial_number {
            client_head.head.serial_number(serial.clone());
        }
    }
    Some(client_head)
}

fn add_mode(dh: &DisplayHandle, client: &Client, client_head: &mut ClientHead, mode: HeadMode) {
    let Ok(resource) = client.create_resource::<ZwlrOutputModeV1, ModeData, Tide>(
        dh,
        client_head.head.version(),
        ModeData {
            head: client_head.id,
            mode: mode.mode,
        },
    ) else {
        return;
    };
    client_head.head.mode(&resource);
    resource.size(mode.mode.size.w, mode.mode.size.h);
    if mode.mode.refresh > 0 {
        resource.refresh(mode.mode.refresh);
    }
    if mode.preferred {
        resource.preferred();
    }
    client_head.modes.push((mode, resource));
}

/// Sends what changed between `old` and `new` for one client's head.
/// Name, description, physical size, make, model and serial never change
/// over a head's lifetime.
fn update_client_head(
    dh: &DisplayHandle,
    client_head: &mut ClientHead,
    old: &HeadState,
    new: &HeadState,
) {
    if old.modes != new.modes {
        client_head.modes.retain(|(mode, resource)| {
            let keep = new.modes.contains(mode);
            if !keep {
                resource.finished();
            }
            keep
        });
        if let Ok(client) = dh.get_client(client_head.head.id()) {
            for mode in &new.modes {
                if !client_head.modes.iter().any(|(known, _)| known == mode) {
                    add_mode(dh, &client, client_head, *mode);
                }
            }
        }
    }
    if old.enabled != new.enabled || old.modes != new.modes {
        send_dynamic_properties(client_head, new);
    }
}

/// enabled, and for an enabled head its current mode, position, transform
/// and scale.
fn send_dynamic_properties(client_head: &ClientHead, state: &HeadState) {
    let Some(enabled) = state.enabled else {
        client_head.head.enabled(0);
        return;
    };
    client_head.head.enabled(1);
    let current = enabled
        .current_mode
        .and_then(|index| state.modes.get(index))
        .and_then(|mode| {
            client_head
                .modes
                .iter()
                .find(|(known, _)| known == mode)
                .map(|(_, resource)| resource)
        });
    if let Some(resource) = current {
        client_head.head.current_mode(resource);
    }
    client_head
        .head
        .position(enabled.position.x, enabled.position.y);
    client_head.head.transform(enabled.transform.into());
    client_head.head.scale(enabled.scale);
}

impl GlobalDispatch<ZwlrOutputManagerV1, ()> for Tide {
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
        let heads = mgmt
            .heads
            .iter()
            .filter_map(|tracked| create_client_head(dh, &manager, tracked.id, &tracked.state))
            .collect();
        manager.done(mgmt.current_serial);
        mgmt.managers.push(ManagerEntry { manager, heads });
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for Tide {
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
                state.wlr_output_management_state.forget_manager(manager);
            }
            _ => {}
        }
    }

    fn destroyed(state: &mut Self, _client: ClientId, resource: &ZwlrOutputManagerV1, _data: &()) {
        state.wlr_output_management_state.forget_manager(resource);
    }
}

impl Dispatch<ZwlrOutputHeadV1, HeadId> for Tide {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _resource: &ZwlrOutputHeadV1,
        _request: zwlr_output_head_v1::Request,
        _data: &HeadId,
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        // Only request is `release` (destructor); nothing to do beyond the
        // `destroyed` cleanup below.
    }

    fn destroyed(state: &mut Self, _client: ClientId, resource: &ZwlrOutputHeadV1, _data: &HeadId) {
        for entry in &mut state.wlr_output_management_state.managers {
            entry
                .heads
                .retain(|client_head| &client_head.head != resource);
        }
    }
}

impl Dispatch<ZwlrOutputModeV1, ModeData> for Tide {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _resource: &ZwlrOutputModeV1,
        _request: zwlr_output_mode_v1::Request,
        _data: &ModeData,
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(
        state: &mut Self,
        _client: ClientId,
        resource: &ZwlrOutputModeV1,
        data: &ModeData,
    ) {
        for entry in &mut state.wlr_output_management_state.managers {
            for client_head in &mut entry.heads {
                if client_head.id == data.head {
                    client_head.modes.retain(|(_, mode)| mode != resource);
                }
            }
        }
    }
}

/// One requested change to a single head within a configuration.
enum HeadOp {
    Disabled,
    Enabled(EnabledHeadConfig),
}

#[derive(Default)]
struct EnabledHeadConfig {
    mode: Option<ModeRequest>,
    position: Option<(i32, i32)>,
    transform: Option<Transform>,
    scale: Option<f64>,
}

struct ConfigurationInner {
    /// The serial the client passed to `create_configuration`. A mismatch
    /// at apply/test time means the heads changed after the client built
    /// this configuration, and the protocol answers `cancelled`.
    created_serial: u32,
    used: bool,
    /// Keyed by head id, never by `Output`: a configuration a client keeps
    /// around must not keep a disconnected output alive.
    ops: HashMap<HeadId, HeadOp>,
}

#[derive(Clone)]
pub struct ConfigurationData(Arc<Mutex<ConfigurationInner>>);

pub struct ConfigHeadData {
    config: ConfigurationData,
    head: HeadId,
}

impl Dispatch<ZwlrOutputConfigurationV1, ConfigurationData> for Tide {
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
                let Some(&head_id) = head.data::<HeadId>() else {
                    return;
                };
                data_init.init(
                    id,
                    ConfigHeadData {
                        config: data.clone(),
                        head: head_id,
                    },
                );
                let mut inner = data.0.lock().unwrap();
                if inner.used {
                    resource.post_error(Error::AlreadyUsed, "enable_head after apply/test");
                    return;
                }
                if inner.ops.contains_key(&head_id) {
                    resource.post_error(Error::AlreadyConfiguredHead, "head already configured");
                    return;
                }
                inner
                    .ops
                    .insert(head_id, HeadOp::Enabled(EnabledHeadConfig::default()));
            }
            Request::DisableHead { head } => {
                let Some(&head_id) = head.data::<HeadId>() else {
                    return;
                };
                let mut inner = data.0.lock().unwrap();
                if inner.used {
                    resource.post_error(Error::AlreadyUsed, "disable_head after apply/test");
                    return;
                }
                if inner.ops.contains_key(&head_id) {
                    resource.post_error(Error::AlreadyConfiguredHead, "head already configured");
                    return;
                }
                inner.ops.insert(head_id, HeadOp::Disabled);
            }
            Request::Apply => finish_configuration(state, resource, data, true),
            Request::Test => finish_configuration(state, resource, data, false),
            Request::Destroy => {}
            _ => {}
        }
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, ConfigHeadData> for Tide {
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

        let mut inner = data.config.0.lock().unwrap();
        if inner.used {
            // Requests after apply/test only change a finished object.
            return;
        }
        let Some(HeadOp::Enabled(cfg)) = inner.ops.get_mut(&data.head) else {
            return;
        };

        match request {
            Request::SetMode { mode } => {
                if cfg.mode.is_some() {
                    resource.post_error(Error::AlreadySet, "mode already set");
                    return;
                }
                let Some(mode_data) = mode
                    .data::<ModeData>()
                    .filter(|mode_data| mode_data.head == data.head)
                else {
                    resource.post_error(Error::InvalidMode, "mode does not belong to this head");
                    return;
                };
                cfg.mode = Some(ModeRequest::Exact(mode_data.mode));
            }
            Request::SetCustomMode {
                width,
                height,
                refresh,
            } => {
                if cfg.mode.is_some() {
                    resource.post_error(Error::AlreadySet, "mode already set");
                    return;
                }
                if width <= 0 || height <= 0 || refresh < 0 {
                    resource.post_error(
                        Error::InvalidCustomMode,
                        "width/height must be positive and refresh not negative",
                    );
                    return;
                }
                cfg.mode = Some(ModeRequest::Custom {
                    width,
                    height,
                    refresh_mhz: refresh,
                });
            }
            Request::SetPosition { x, y } => {
                if cfg.position.is_some() {
                    resource.post_error(Error::AlreadySet, "position already set");
                    return;
                }
                // The wire value is full-range i32 and there is no
                // per-field invalid_position error. The transaction
                // validates the complete proposed desktop and answers
                // `failed` when its edges or span do not fit logical i32.
                cfg.position = Some((x, y));
            }
            Request::SetTransform { transform } => {
                if cfg.transform.is_some() {
                    resource.post_error(Error::AlreadySet, "transform already set");
                    return;
                }
                let WEnum::Value(transform) = transform else {
                    resource.post_error(Error::InvalidTransform, "transform outside enum range");
                    return;
                };
                cfg.transform = Some(wl_transform_to_smithay(transform));
            }
            Request::SetScale { scale } => {
                if cfg.scale.is_some() {
                    resource.post_error(Error::AlreadySet, "scale already set");
                    return;
                }
                if !scale.is_finite() || scale <= 0.0 {
                    resource.post_error(Error::InvalidScale, "scale must be finite and positive");
                    return;
                }
                cfg.scale = Some(scale);
            }
            _ => {}
        }
    }
}

/// Shared `apply`/`test` handling: protocol checks (already used, stale
/// serial, every head configured), then the output transaction. `apply`
/// either lands completely or leaves every output as it was.
fn finish_configuration(
    state: &mut Tide,
    resource: &ZwlrOutputConfigurationV1,
    data: &ConfigurationData,
    is_apply: bool,
) {
    use zwlr_output_configuration_v1::Error;

    let requests = {
        let mut inner = data.0.lock().unwrap();
        if inner.used {
            resource.post_error(Error::AlreadyUsed, "apply/test already sent");
            return;
        }
        inner.used = true;

        let mgmt = &state.wlr_output_management_state;
        if inner.created_serial != mgmt.current_serial {
            resource.cancelled();
            return;
        }
        if inner
            .ops
            .keys()
            .any(|id| !mgmt.heads.iter().any(|tracked| tracked.id == *id))
        {
            // A configured head went away mid-transaction.
            resource.cancelled();
            return;
        }
        if mgmt
            .heads
            .iter()
            .any(|tracked| !inner.ops.contains_key(&tracked.id))
        {
            resource.post_error(Error::UnconfiguredHead, "not every head was configured");
            return;
        }
        mgmt.heads
            .iter()
            .map(|tracked| HeadRequest {
                name: tracked.state.name.clone(),
                enable: match &inner.ops[&tracked.id] {
                    HeadOp::Disabled => None,
                    HeadOp::Enabled(cfg) => Some(EnableRequest {
                        mode: cfg.mode.unwrap_or(ModeRequest::Keep),
                        position: cfg.position.map(Into::into),
                        transform: cfg.transform,
                        scale: cfg.scale,
                    }),
                },
            })
            .collect::<Vec<_>>()
    };

    // Hold head updates until the reply is out: the protocol sends
    // `succeeded` first, then the new state and its `done`.
    state.begin_output_batch();
    let result = if is_apply {
        state.apply_output_configuration(&requests)
    } else {
        state.test_output_configuration(&requests)
    };
    match result {
        Ok(()) => resource.succeeded(),
        Err(error) => {
            tracing::warn!(%error, apply = is_apply, "Rejected output configuration");
            resource.failed();
        }
    }
    state.end_output_batch();
}
