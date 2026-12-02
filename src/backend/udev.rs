//! Standalone TTY/DRM backend: no host compositor, drives real display
//! hardware directly via KMS/DRM, GBM and a libseat session.
//!
//! One selected GPU drives every output and TideWM's concrete GLES effects;
//! additional non-excluded GPUs are render/import nodes for client offload.
//!
//! Connector hotplug migrates window ownership and rebuilds the affected
//! output state. Removing the managed GPU ends the session because this
//! backend has no second GPU to take ownership.
//!
//! Surface creation currently requires explicit modifier negotiation; a
//! failed `DrmCompositor` construction leaves that connector unpublished.

use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use smithay::reexports::wayland_server::Resource;
use smithay::{
    backend::{
        allocator::{
            format::FormatSet,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
            Format,
        },
        drm::{
            compositor::{DrmCompositor, FrameError, FrameFlags, PrimaryPlaneElement},
            exporter::gbm::GbmFramebufferExporter,
            DrmDevice, DrmDeviceFd, DrmDeviceNotifier, DrmEvent, DrmNode, NodeType,
        },
        egl::{EGLDevice, EGLDisplay},
        input::InputEvent,
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            element::{
                memory::MemoryRenderBufferRenderElement,
                solid::SolidColorRenderElement,
                surface::{
                    render_elements_from_surface_tree, KindEvaluation, WaylandSurfaceRenderElement,
                },
                texture::TextureRenderElement,
                Kind,
            },
            gles::{GlesRenderer, GlesTexture},
            multigpu::GpuManager,
            utils::import_surface_tree,
            ImportDma,
        },
        session::{libseat::LibSeatSession, Event as SessionEvent, Session},
        udev::{self, UdevBackend, UdevEvent},
    },
    desktop::{space::SpaceRenderElements, utils::OutputPresentationFeedback},
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::{
            ping::make_ping,
            timer::{TimeoutAction, Timer},
            EventLoop, LoopHandle, RegistrationToken,
        },
        drm::{
            control::{
                connector, crtc, Device as ControlDevice, Mode as DrmMode, ModeFlags, ModeTypeFlags,
            },
            Device as DrmRawDevice,
        },
        input::Libinput,
        rustix::fs::OFlags,
        wayland_protocols::wp::{
            linux_dmabuf::zv1::server::zwp_linux_dmabuf_feedback_v1::TrancheFlags,
            presentation_time::server::wp_presentation_feedback,
        },
        wayland_server::{backend::GlobalId, protocol::wl_surface::WlSurface},
    },
    utils::DeviceFd,
    wayland::{
        compositor::with_states,
        dmabuf::{DmabufFeedback, DmabufFeedbackBuilder},
        presentation::Refresh,
    },
};
use smithay_drm_extras::drm_scanner::{DrmScanEvent, DrmScanner};

use crate::{
    backend::multigpu::{gbm_gles_api, GbmGlesApi, ImportBridge},
    config::{GpuSelector, GpuVendor},
    cursor,
    output_defaults::{auto_scale, ModeCandidate},
    output_layout::{logical_output_size, resolve_output_position},
    state::{
        output_heads::{
            head_modes, mark_serial_unknown, set_output_modes, DisabledHead, HeadMode, OutputSetup,
        },
        LockRenderElement, SessionLock, Tide,
    },
};

use super::animation_pacing;

#[path = "udev_async_release.rs"]
mod async_release;
#[path = "udev_output_control.rs"]
mod output_control;

use super::{
    connector_identity::ConnectorIdentity,
    native_mode::{native_mode_index, NativeTiming},
};

const SUPPORTED_COLOR_FORMATS: &[smithay::backend::allocator::Fourcc] = &[
    smithay::backend::allocator::Fourcc::Argb8888,
    smithay::backend::allocator::Fourcc::Xrgb8888,
];

type GbmDrmCompositor = DrmCompositor<
    GbmAllocator<DrmDeviceFd>,
    GbmFramebufferExporter<DrmDeviceFd>,
    Option<OutputPresentationFeedback>,
    DrmDeviceFd,
>;

// Fixed to `GlesRenderer` (the `<=GlesRenderer>` form, no remaining
// generic parameter at all) rather than generic over a renderer type `R`
// the way this used to be declared: water-glass (Phase R1, see
// water_glass.rs) draws via a custom `GlesTexProgram`, which has no
// generic-renderer equivalent, so a `WaterGlass` variant here can only
// ever implement `RenderElement<GlesRenderer>`. This type was already only
// ever instantiated with `GlesRenderer` (and its `E` parameter always
// `WaylandSurfaceRenderElement<GlesRenderer>`) throughout this codebase --
// there is no second renderer backend -- so making both concrete costs
// nothing in practice and sidesteps a real limitation in how this macro
// threads a `where` bound through to the generated enum's own field types
// when a generic parameter is still involved.
smithay::backend::renderer::element::render_elements! {
    pub OutputRenderElements<=GlesRenderer>;
    Space = SpaceRenderElements<GlesRenderer, WaylandSurfaceRenderElement<GlesRenderer>>,
    Cursor = WaylandSurfaceRenderElement<GlesRenderer>,
    /// Toast (see toast.rs) and the udev-only fallback cursor glyph (see
    /// cursor.rs) are both single CPU-composited memory buffers -- no need
    /// for two variants wrapping the same underlying element type.
    Composited = MemoryRenderBufferRenderElement<GlesRenderer>,
    /// Shared attention-depth image, with an independent per-window damage ID.
    DepthImage = crate::depth_background::DepthImageElement,
    /// Static GPU copy of the built-in wallpaper. Unlike `Composited`, this
    /// does not retain the native artwork in CPU memory after import.
    Wallpaper = TextureRenderElement<GlesTexture>,
    /// `state::LockRenderElement<R>` (blank fill + lock-surface content)
    /// nested as its own variant rather than two separate ones -- avoids
    /// an ambiguous `From<WaylandSurfaceRenderElement<R>>` with `Cursor`
    /// above, and keeps the blank-vs-surface choice in one shared place.
    Lock = LockRenderElement<GlesRenderer>,
    /// Water-glass (Phase R1, see water_glass.rs), the reason this enum
    /// stopped being generic over the renderer -- see the comment above.
    WaterGlass = crate::water_glass::WaterGlassElement,
    /// Frosted-glass mode over the same captured backdrop as water glass.
    FrostGlass = crate::frost_glass::FrostGlassElement,
    /// A window's custom `.frag` effect over the same captured backdrop.
    CustomShader = crate::shader_effect::CustomShaderElement,
    /// Fixed-cost analytical shadow inserted directly behind each window.
    Shadow = crate::shadow::ShadowElement,
    /// Client surface tree clipped to compositor-owned rounded geometry.
    RoundedSurface = super::presentation::SurfaceRenderIdentity<crate::decoration::RoundedSurfaceElement>,
    /// Surface/subsurface or popup scaled around its window's top-left while
    /// a layout resize interpolates toward the new logical geometry.
    AnimatedSurface = smithay::backend::renderer::element::utils::RescaleRenderElement<
        WaylandSurfaceRenderElement<GlesRenderer>
    >,
    /// Rounded main surface with the same allocation-free resize transform.
    AnimatedRoundedSurface = super::presentation::SurfaceRenderIdentity<smithay::backend::renderer::element::utils::RescaleRenderElement<
        crate::decoration::RoundedSurfaceElement
    >>,
    /// Last imported client textures retained for the bounded close
    /// animation after the live Wayland surface has unmapped.
    WindowSnapshot = crate::window_animation::WindowSnapshotElement,
    /// Analytical solid/gradient border above its own window.
    Border = crate::decoration::BorderElement,
    /// Impulse ripple above windows and below compositor chrome.
    Ripple = crate::ripple::RippleElement,
    /// Allocation-free vertical pressure wave for direct Classic depth moves.
    DepthTransition = crate::depth_transition::DepthTransitionElement,
    /// World-anchored Ocean reference grid behind windows and above wallpaper.
    OceanCanvas = crate::ocean_canvas::OceanCanvasElement,
    /// Ambient caustic light over the wallpaper, below windows. Engine-
    /// agnostic; gated by `water_effects` plus its own enable.
    Caustics = crate::caustics::CausticsElement,
    /// Off-screen Ocean cue above windows and below compositor chrome.
    Compass = crate::compass::CompassElement,
    /// Captured outgoing workspace over the live incoming workspace.
    WorkspaceTransition = crate::workspace_transition::WorkspaceTransitionElement,
    /// Non-water slide/fade of one outgoing workspace snapshot.
    WorkspaceGlide = crate::workspace_transition::WorkspaceGlideElement,
    /// Analytical solid fills: dim-around and Classic snap preview.
    Dim = SolidColorRenderElement,
}

pub(crate) struct NativeDmabufFeedback {
    render: DmabufFeedback,
    formats: Vec<(DrmNode, FormatSet)>,
}

struct SurfaceData {
    dmabuf_feedback: Option<(DmabufFeedback, DmabufFeedback)>,
    compositor: GbmDrmCompositor,
    output: Output,
    /// The `wl_output` global id, retracted when this surface disconnects.
    global: GlobalId,
    /// A frame is queued and we're waiting for its VBlank; the KMS API
    /// doesn't allow submitting another one to the same CRTC until then.
    pending: bool,
    /// Content changed since this surface rendered. Persists across a tick
    /// skipped for pending VBlank.
    dirty: bool,
    /// `queue_frame` produces no VBlank when it returns `EmptyFrame`. Keep
    /// one estimated-VBlank timer armed in that case so animations get
    /// another render opportunity without turning the regular poll into a
    /// busy retry loop.
    empty_frame_retry_pending: Option<u64>,
    /// Consecutive frames that failed to render or queue; paces their retry.
    failed_frames: u32,
    /// DPMS-off state. Rendering is skipped until power-on marks it dirty;
    /// the next ordinary queue re-enables scanout after `clear()`.
    powered_off: bool,
    /// Last adaptive-sync target attempted for this surface. A failed DRM
    /// property change is not retried every rendered frame; a policy change
    /// (including entering/leaving fullscreen for on-demand mode) retries.
    vrr_target: Option<bool>,
    /// A VRR change accepted by `use_vrr` that no queued frame carried yet.
    vrr_commit: super::vrr_commit::VrrCommit,
    /// Raw drm-rs atomic async page-flip fast-path state beside `DrmCompositor`.
    async_state: super::async_flip::AsyncFlipState,
    /// Generation of the check that gives the arming client buffer back,
    /// while one is waiting (`udev_async_release.rs`).
    async_release_check_pending: Option<u64>,
}

struct DeviceData {
    drm: DrmDevice,
    gpu: UdevGpu,
    /// Open non-scanout devices stay alive so their render nodes remain
    /// registered and PRIME/offload buffers can be copied by `GpuManager`.
    render_only_devices: HashMap<DrmNode, RenderOnlyDevice>,
    surfaces: HashMap<crtc::Handle, SurfaceData>,
    libinput: Libinput,
    /// Retained for connector rescans on udev device changes.
    gbm: GbmDevice<DrmDeviceFd>,
    render_formats: Vec<Format>,
    scanner: DrmScanner,
    /// Source of unique timer generations. This lives on the device rather
    /// than `SurfaceData` so disconnecting and recreating a surface on the
    /// same CRTC cannot let an old timer match the new surface by accident.
    next_empty_frame_retry_generation: u64,
    /// Source of `SurfaceData::async_release_check_pending` generations, so
    /// a timer left from a replaced surface on the same CRTC does nothing.
    next_async_release_generation: u64,
}

#[derive(Clone)]
pub(crate) struct UdevGpu {
    manager: Rc<RefCell<GpuManager<GbmGlesApi>>>,
    primary_device_node: DrmNode,
    primary_render_node: DrmNode,
    pub(crate) drm_capabilities: super::perf::NativeDrmCapabilities,
}

impl UdevGpu {
    pub(crate) fn import_dmabuf(
        &self,
        dmabuf: &smithay::backend::allocator::dmabuf::Dmabuf,
    ) -> bool {
        let mut manager = self.manager.borrow_mut();
        let Ok(renderer) = manager.single_renderer(&self.primary_render_node) else {
            return false;
        };
        let imported = ImportBridge::new(renderer)
            .import_dmabuf(dmabuf, None)
            .is_ok();
        // The scanout feedback tranche advertises the KMS device. A
        // client can use that primary-node alias as its sampling hint.
        // Use the render-node identity the framebuffer exporter matches.
        if imported
            && dmabuf
                .node()
                .is_none_or(|node| node == self.primary_device_node)
        {
            dmabuf.set_node(Some(self.primary_render_node));
        }
        imported
    }

    /// Frees textures and imports already released on every GPU node.
    ///
    /// Each rendered frame cleans only the renderer it drew with, so the
    /// render-only GPUs that hold cross-GPU imports, and anything dropped
    /// after the last frame of an idle desktop, would otherwise wait. Smithay
    /// makes a context current only when it has something to destroy, so a
    /// node with nothing queued is not woken from runtime suspend.
    fn cleanup_texture_caches(&self) {
        // The timer never runs inside a render, but stay safe if a borrow
        // is ever held across it.
        if let Ok(mut manager) = self.manager.try_borrow_mut() {
            let _ = manager.cleanup_texture_cache();
        }
    }

    pub(crate) fn prepare_surface(&self, surface: &WlSurface) {
        let mut manager = self.manager.borrow_mut();
        if let Err(error) = manager.early_import(self.primary_render_node, surface) {
            tracing::debug!(%error, "Early multi-GPU surface import was not available");
        }
        match manager.single_renderer(&self.primary_render_node) {
            Ok(renderer) => {
                if let Err(error) = import_surface_tree(&mut ImportBridge::new(renderer), surface) {
                    tracing::warn!(%error, "Failed to prepare a client surface on the primary GPU");
                }
            }
            Err(error) => tracing::warn!(%error, "Primary GPU renderer is unavailable"),
        }
    }
}

struct OpenGpu {
    path: PathBuf,
    node: DrmNode,
    render_node: DrmNode,
    drm: DrmDevice,
    notifier: DrmDeviceNotifier,
    gbm: GbmDevice<DrmDeviceFd>,
    connected: bool,
    vendor: Option<GpuVendor>,
}

struct RenderOnlyDevice {
    token: RegistrationToken,
    render_node: DrmNode,
    drm: DrmDevice,
    _gbm: GbmDevice<DrmDeviceFd>,
}

pub fn init_udev(
    event_loop: &mut EventLoop<Tide>,
    state: &mut Tide,
) -> Result<(), Box<dyn std::error::Error>> {
    let display_handle = state.display_handle.clone();

    // Udev owns the display, so spawned clients can use this socket immediately.
    std::env::set_var("WAYLAND_DISPLAY", &state.socket_name);

    let (mut session, session_notifier) = LibSeatSession::new()
        .map_err(|e| format!("Failed to create a session (are you running from a TTY?): {e}"))?;
    let seat_name = session.seat();
    tracing::info!(seat_name, "Session created");
    // So input.rs's VT-switch keybind detection has something to call
    // change_vt() on; None under winit, where a host compositor already
    // owns VT switching.
    state.session = Some(session.clone());
    state.input.cursor_theme = cursor::Theme::load();

    let udev_backend = UdevBackend::new(&seat_name)?;
    let primary_gpu_path = udev::primary_gpu(&seat_name).ok().flatten();

    // Primary GPU first, then whatever else udev enumerates -- on hybrid
    // graphics the "primary" GPU may not be the one with a connected
    // display, so we try each in order until one works.
    let gpu_paths: Vec<PathBuf> = {
        let mut paths = Vec::new();
        if let Some(p) = primary_gpu_path {
            paths.push(p);
        }
        for (_, path) in udev_backend.device_list() {
            let p = path.to_path_buf();
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
        paths
    };
    if gpu_paths.is_empty() {
        return Err("No GPUs found".into());
    }
    tracing::info!(?gpu_paths, "GPU candidates");

    let open_flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK;

    let mut gpu_manager = GpuManager::new(gbm_gles_api())?;
    let mut opened = Vec::new();
    for path in &gpu_paths {
        let node = match DrmNode::from_path(path) {
            Ok(node) if node.ty() == NodeType::Primary => node,
            Ok(_) => continue,
            Err(error) => {
                tracing::debug!(path = %path.display(), %error, "Not a DRM primary node, skipping");
                continue;
            }
        };
        let vendor = gpu_vendor(path);
        if state
            .config
            .gpu
            .exclude
            .iter()
            .any(|selector| gpu_selector_matches(selector, path, node, node, vendor))
        {
            tracing::info!(path = %path.display(), ?vendor, "GPU excluded by configuration");
            continue;
        }
        let fd = match session.open(path, open_flags) {
            Ok(fd) => fd,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "Failed to open GPU");
                continue;
            }
        };
        let device_fd = DrmDeviceFd::new(DeviceFd::from(fd));
        let (drm, notifier) = match DrmDevice::new(device_fd.clone(), true) {
            Ok(pair) => pair,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "Failed to create DRM device");
                continue;
            }
        };
        let gbm = match GbmDevice::new(device_fd) {
            Ok(gbm) => gbm,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "Failed to create GBM device");
                continue;
            }
        };
        // SAFETY: the display holds its own clone of the GBM device, so the
        // native display it wraps outlives it.
        let egl_display = match unsafe { EGLDisplay::new(gbm.clone()) } {
            Ok(display) => display,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "Failed to create EGL display");
                continue;
            }
        };
        let render_node = EGLDevice::device_for_display(&egl_display)
            .ok()
            .and_then(|device| device.try_get_render_node().ok().flatten())
            .or_else(|| node.node_with_type(NodeType::Render).and_then(Result::ok))
            .unwrap_or(node);
        drop(egl_display);
        if let Err(error) = gpu_manager.as_mut().add_node(render_node, gbm.clone()) {
            tracing::warn!(path = %path.display(), %error, "Failed to register GPU renderer");
            continue;
        }
        if let Err(error) = gpu_manager.single_renderer(&render_node) {
            tracing::warn!(path = %path.display(), %error, "Failed to create GPU renderer");
            gpu_manager.as_mut().remove_node(&render_node);
            continue;
        }
        let connected = gpu_has_connected_display(&drm);
        tracing::info!(path = %path.display(), ?render_node, ?vendor, connected, "Opened GPU");
        opened.push(OpenGpu {
            path: path.clone(),
            node,
            render_node,
            drm,
            notifier,
            gbm,
            connected,
            vendor,
        });
    }
    if opened.is_empty() {
        return Err("No usable non-excluded GPUs found".into());
    }

    let requested = &state.config.gpu.render;
    let selected_explicit = if matches!(requested, GpuSelector::Auto) {
        None
    } else {
        opened.iter().position(|gpu| {
            gpu.connected
                && gpu_selector_matches(
                    requested,
                    &gpu.path,
                    gpu.node,
                    gpu.render_node,
                    gpu_vendor(&gpu.path),
                )
        })
    };
    if !matches!(requested, GpuSelector::Auto) && selected_explicit.is_none() {
        tracing::warn!(
            ?requested,
            "Requested render GPU is unavailable or has no connected display; using auto"
        );
    }
    let mut candidates = Vec::new();
    if let Some(index) = selected_explicit {
        candidates.push(index);
    }
    candidates.extend(
        opened
            .iter()
            .enumerate()
            .filter(|(index, gpu)| gpu.connected && Some(*index) != selected_explicit)
            .map(|(index, _)| index),
    );
    let mut selected: Option<(usize, Vec<Format>)> = None;
    for index in candidates {
        let gpu = &opened[index];
        match gpu_manager.single_renderer(&gpu.render_node) {
            Ok(mut renderer) => {
                let render_formats = renderer
                    .as_mut()
                    .egl_context()
                    .dmabuf_render_formats()
                    .iter()
                    .copied()
                    .collect();
                selected = Some((index, render_formats));
                break;
            }
            Err(error) => tracing::warn!(
                path = %gpu.path.display(),
                %error,
                "GPU has a connected display but its renderer could not be created; trying next"
            ),
        }
    }
    let (selected_index, render_formats) = selected.ok_or(
        "No GPU with a connected display and usable renderer found (are you running from a TTY?)",
    )?;
    let selected = opened.remove(selected_index);
    let OpenGpu {
        path: selected_path,
        node: selected_node,
        render_node,
        mut drm,
        notifier: drm_notifier,
        gbm,
        vendor,
        ..
    } = selected;
    state.tide.gpu_vendor = match vendor {
        Some(GpuVendor::Amd) => "amd",
        Some(GpuVendor::Nvidia) => "nvidia",
        Some(GpuVendor::Intel) => "intel",
        None => "unknown",
    };
    state.sync_tide();
    tracing::info!(path = %selected_path.display(), ?selected_node, ?render_node, "Using GPU for TideWM rendering and scanout");

    // Client-facing zwp_linux_dmabuf_v1 global: lets GPU-accelerated
    // clients hand us dmabuf-backed buffers instead of falling back to
    // slower shm. Formats here are import formats (what we can accept from
    // clients), distinct from `render_formats` above (what we can use for
    // our own scanout swapchain).
    {
        let primary_formats = gpu_manager.single_renderer(&render_node)?.dmabuf_formats();
        let mut feedback_formats = vec![(render_node, primary_formats.clone())];
        let mut builder = DmabufFeedbackBuilder::new(render_node.dev_id(), primary_formats);
        for gpu in &opened {
            let formats = gpu_manager
                .single_renderer(&gpu.render_node)?
                .dmabuf_formats();
            feedback_formats.push((gpu.render_node, formats.clone()));
            builder = builder.add_preference_tranche(
                gpu.render_node.dev_id(),
                TrancheFlags::empty(),
                formats,
                4..=6,
            );
        }
        match builder.build() {
            Ok(default_feedback) => {
                let global = state
                    .dmabuf_state
                    .create_global_with_default_feedback::<Tide>(
                        &display_handle,
                        &default_feedback,
                    );
                state.dmabuf_global = Some(global);
                state.native_dmabuf_feedback = Some(NativeDmabufFeedback {
                    render: default_feedback,
                    formats: feedback_formats,
                });
            }
            Err(e) => {
                tracing::warn!(%e, "Failed to build dmabuf feedback; GPU clients will fall back to shm");
            }
        }
    }

    // The protocol is usable only when acquire timeline points can wake
    // the event loop. The shared pre-commit hook installs their blockers;
    // Smithay retains release points with renderer/KMS buffer references.
    let syncobj_device = drm.device_fd().clone();
    if smithay::wayland::drm_syncobj::supports_syncobj_eventfd(&syncobj_device) {
        state.drm_syncobj_state =
            Some(smithay::wayland::drm_syncobj::DrmSyncobjState::new::<Tide>(
                &display_handle,
                syncobj_device,
            ));
    }

    // Libinput, fed by the same seat as the DRM session.
    let libinput_session = LibinputSessionInterface::from(session.clone());
    let mut libinput = Libinput::new_with_udev(libinput_session);
    libinput
        .udev_assign_seat(&seat_name)
        .map_err(|_| "Failed to assign libinput seat")?;
    let libinput_backend = LibinputInputBackend::new(libinput.clone());
    event_loop
        .handle()
        .insert_source(libinput_backend, |mut event, _, state: &mut Tide| {
            if let InputEvent::DeviceAdded { .. } | InputEvent::DeviceRemoved { .. } = &event {
                tracing::debug!(?event, "Input device topology changed");
            }
            if let InputEvent::DeviceAdded { device } = &mut event {
                state.register_input_device(device);
            }
            if let InputEvent::DeviceRemoved { device } = &event {
                state.unregister_input_device(device);
            }
            state.process_input_event(event);
        })?;

    // Scan connectors and create a DRM surface (+ Output) per connected one.
    let mut drm_scanner: DrmScanner = DrmScanner::new();
    let scan_result = drm_scanner.scan_connectors(&drm)?;
    let mut surfaces: HashMap<crtc::Handle, SurfaceData> = HashMap::new();

    for event in scan_result.iter() {
        if let DrmScanEvent::Connected {
            connector,
            crtc: Some(crtc),
        } = event
        {
            let name = connector_type_name(&connector);
            let identity = ConnectorIdentity::read(&drm, &connector, &name);
            if disabled_in_config(state, &identity, &name) {
                tracing::info!(
                    name,
                    "Output disabled in config; listing it as a disabled head"
                );
                continue;
            }
            match create_surface(
                &mut drm,
                &gbm,
                render_node,
                &render_formats,
                &connector,
                crtc,
                state,
                None,
            ) {
                Some(surface) => {
                    surfaces.insert(crtc, surface);
                }
                None => tracing::warn!(?crtc, "Failed to create DRM surface for connector"),
            }
        }
    }

    if surfaces.is_empty() {
        return Err("Display connected but failed to create any DRM surface".into());
    }

    let manager = Rc::new(RefCell::new(gpu_manager));
    let gpu = UdevGpu {
        manager,
        primary_device_node: selected_node,
        primary_render_node: render_node,
        drm_capabilities: super::perf::NativeDrmCapabilities::probe(&drm),
    };
    state.udev_gpu = Some(gpu.clone());

    let mut render_only_devices = HashMap::new();
    for extra in opened {
        let node = extra.node;
        let token = event_loop.handle().insert_source(
            extra.notifier,
            move |event, _, _state: &mut Tide| match event {
                DrmEvent::VBlank(crtc) => {
                    tracing::debug!(?node, ?crtc, "Unexpected VBlank on render-only GPU")
                }
                DrmEvent::Error(error) => {
                    tracing::warn!(?node, %error, "DRM error on render-only GPU")
                }
            },
        )?;
        render_only_devices.insert(
            node,
            RenderOnlyDevice {
                token,
                render_node: extra.render_node,
                drm: extra.drm,
                _gbm: extra.gbm,
            },
        );
    }

    let device = Rc::new(RefCell::new(DeviceData {
        drm,
        gpu,
        render_only_devices,
        surfaces,
        libinput,
        gbm,
        render_formats,
        scanner: drm_scanner,
        next_empty_frame_retry_generation: 0,
        next_async_release_generation: 0,
    }));

    // Damage propagation is event-driven on DRM. `request_redraw()` writes
    // this coalescing eventfd; the callback marks every CRTC dirty and renders
    // any one that is not already waiting for VBlank. A render which keeps an
    // animation alive pings again, but the pending flag prevents a second KMS
    // submission until that output's own VBlank, independently pacing mixed
    // refresh-rate outputs from their advertised modes.
    let (redraw_wakeup, redraw_source) = make_ping()?;
    let device_for_redraw = Rc::clone(&device);
    let loop_handle_for_redraw = event_loop.handle();
    event_loop
        .handle()
        .insert_source(redraw_source, move |(), _, state: &mut Tide| {
            animation_pacing::advance_frame_clocks(state);
            let retries = render_requested_surfaces(state, &device_for_redraw);
            for (crtc, delay) in retries {
                schedule_empty_frame_retry(
                    &loop_handle_for_redraw,
                    Rc::clone(&device_for_redraw),
                    crtc,
                    delay,
                );
            }
        })?;
    state.install_redraw_wakeup(redraw_wakeup);

    // wlr-output-management's backend: mode switches and enabling or
    // disabling connectors, plus the connected connectors left disabled.
    publish_disabled_heads(&device.borrow(), state);
    state.install_output_backend(Box::new(output_control::UdevOutputBackend {
        device: Rc::clone(&device),
    }));

    // wlr-output-power-management-v1's real backend hook (see
    // `Tide::set_output_power`, `handlers/wlr_output_power_management.rs`).
    // Off: `GbmDrmCompositor::clear()` -- DPMS off, planes disabled, no
    // further page-flips attempted on this CRTC until turned back on. On:
    // just stop skipping it and mark dirty; the ordinary render path's own
    // `queue_frame` is what actually re-enables per `clear()`'s own doc
    // comment. `find` rather than a direct crtc lookup: the hook is only
    // ever given an `Output`, not a `crtc::Handle`.
    let device_for_power = Rc::clone(&device);
    state.set_output_power = Some(Box::new(move |target: &Output, on: bool| {
        let mut dev = device_for_power.borrow_mut();
        let Some(surface) = dev.surfaces.values_mut().find(|s| &s.output == target) else {
            // Not one of ours -- a stale Output from an already-unplugged
            // monitor, or a request racing a disconnect. Not a hard error.
            return false;
        };
        if on {
            surface.powered_off = false;
            surface.dirty = true;
            true
        } else {
            match surface.compositor.clear() {
                Ok(()) => {
                    surface.async_state.reset_all();
                    surface.powered_off = true;
                    surface.pending = false;
                    true
                }
                Err(e) => {
                    tracing::warn!(%e, "Failed to power off output via DRM clear()");
                    false
                }
            }
        }
    }));

    // zwlr_gamma_control_manager_v1's real backend hooks (see
    // `Tide::gamma_size`/`set_gamma`, `handlers/wlr_gamma_control.rs`).
    // Both go through the legacy `DRM_IOCTL_MODE_{GET,SET}GAMMA` ioctls
    // (`drm::control::Device::{get_crtc,set_gamma}`) rather than the atomic
    // GAMMA_LUT blob property -- the kernel already shims the legacy path
    // onto atomic-only drivers, so this works uniformly without touching
    // atomic properties directly.
    let device_for_gamma_size = Rc::clone(&device);
    state.gamma_size = Some(Box::new(move |target: &Output| {
        let dev = device_for_gamma_size.borrow();
        let crtc = dev
            .surfaces
            .iter()
            .find(|(_, s)| &s.output == target)
            .map(|(&c, _)| c)?;
        ControlDevice::get_crtc(&dev.drm, crtc)
            .ok()
            .map(|info| info.gamma_length())
    }));

    let device_for_set_gamma = Rc::clone(&device);
    state.set_gamma = Some(Box::new(
        move |target: &Output, red: &[u16], green: &[u16], blue: &[u16]| {
            let dev = device_for_set_gamma.borrow();
            let Some(crtc) = dev
                .surfaces
                .iter()
                .find(|(_, s)| &s.output == target)
                .map(|(&c, _)| c)
            else {
                return false;
            };
            match ControlDevice::set_gamma(&dev.drm, crtc, red, green, blue) {
                Ok(()) => true,
                Err(e) => {
                    tracing::warn!(%e, "Failed to set gamma ramp via DRM");
                    false
                }
            }
        },
    ));

    // Do the initial render after `device` exists so an unexpectedly empty
    // first frame can use the same estimated-VBlank path as every later
    // render.
    let initial_retries = {
        let mut dev = device.borrow_mut();
        let gpu = dev.gpu.clone();
        let mut manager = gpu.manager.borrow_mut();
        let mut renderer = manager.single_renderer(&gpu.primary_render_node)?;
        dev.surfaces
            .iter_mut()
            .filter_map(|(&crtc, surface)| {
                render_surface(state, surface, renderer.as_mut()).map(|delay| (crtc, delay))
            })
            .collect::<Vec<_>>()
    };
    for (crtc, delay) in initial_retries {
        schedule_empty_frame_retry(&event_loop.handle(), Rc::clone(&device), crtc, delay);
    }

    // VBlank / DRM error events.
    let device_for_drm = Rc::clone(&device);
    let loop_handle_for_drm = event_loop.handle();
    event_loop
        .handle()
        .insert_source(drm_notifier, move |event, _meta, state: &mut Tide| {
            let vblank_crtc = match &event {
                DrmEvent::VBlank(crtc) => Some(*crtc),
                DrmEvent::Error(_) => None,
            };
            let retry = match event {
                DrmEvent::VBlank(crtc) => {
                    let mut dev = device_for_drm.borrow_mut();
                    let gpu = dev.gpu.clone();
                    let Some(surface) = dev.surfaces.get_mut(&crtc) else {
                        return;
                    };
                    let refresh = live_output_refresh_period(&surface.output)
                        .map(Refresh::fixed)
                        .unwrap_or(Refresh::Unknown);
                    if let Some(mut feedback) = surface.async_state.on_async_vblank() {
                        feedback.presented(
                            state.clock.now(),
                            refresh,
                            0,
                            wp_presentation_feedback::Kind::ZeroCopy,
                        );
                    } else {
                        match surface.compositor.frame_submitted() {
                            // The submitted frame carried the wp_presentation
                            // feedback collected at render time as its user
                            // data; this VBlank is the moment that content
                            // actually hit the display. This smithay revision's
                            // DrmEvent carries no hardware timestamp/sequence,
                            // so the clock read and seq 0 are as precise as it
                            // gets -- HwClock/HwCompletion flags are
                            // deliberately not claimed.
                            // `Ok(None)`: no `DrmCompositor` frame was pending,
                            // so this VBlank replaced nothing the async path
                            // holds on screen.
                            Ok(None) => {}
                            Ok(Some(user_data)) => {
                                surface.async_state.on_compositor_vblank();
                                if let Some(mut feedback) = user_data {
                                    feedback.presented(
                                        state.clock.now(),
                                        refresh,
                                        0,
                                        wp_presentation_feedback::Kind::Vsync,
                                    );
                                }
                            }
                            Err(e) => {
                                surface.async_state.clear_pending_arm();
                                tracing::warn!(%e, "frame_submitted error");
                            }
                        }
                    }
                    if surface.pending {
                        state.finish_fifo_frame(&surface.output);
                    }
                    surface.pending = false;
                    // Defensive: `clear()` cancels any in-flight frame, so
                    // a VBlank shouldn't fire for a powered-off surface in
                    // practice, but a power-off racing an already-queued
                    // frame is exactly the kind of timing this guard is
                    // cheap insurance against.
                    if surface.dirty && !surface.powered_off {
                        animation_pacing::advance_frame_clocks(state);
                        let mut manager = gpu.manager.borrow_mut();
                        match manager.single_renderer(&gpu.primary_render_node) {
                            Ok(mut renderer) => render_surface(state, surface, renderer.as_mut())
                                .map(|delay| (crtc, delay)),
                            Err(error) => {
                                tracing::error!(%error, "Primary renderer unavailable at VBlank");
                                None
                            }
                        }
                    } else {
                        None
                    }
                }
                DrmEvent::Error(e) => {
                    tracing::error!(%e, "DRM error");
                    None
                }
            };

            if let Some((crtc, delay)) = retry {
                schedule_empty_frame_retry(
                    &loop_handle_for_drm,
                    Rc::clone(&device_for_drm),
                    crtc,
                    delay,
                );
            }
            if let Some(crtc) = vblank_crtc {
                async_release::schedule_release_check(
                    &loop_handle_for_drm,
                    Rc::clone(&device_for_drm),
                    crtc,
                );
            }
        })?;

    // VT switching: give up DRM master and pause libinput while switched
    // away, reclaim and force a full re-render on the way back.
    let device_for_session = Rc::clone(&device);
    let loop_handle_for_session = event_loop.handle();
    event_loop.handle().insert_source(
        session_notifier,
        move |event, _, state: &mut Tide| {
            let retries = match event {
                SessionEvent::PauseSession => {
                    let mut dev = device_for_session.borrow_mut();
                    tracing::info!("Session paused (VT switch away)");
                    for surface in dev.surfaces.values_mut() {
                        surface.async_state.reset_all();
                    }
                    dev.libinput.suspend();
                    dev.drm.pause();
                    for device in dev.render_only_devices.values_mut() {
                        device.drm.pause();
                    }
                    Vec::new()
                }
                SessionEvent::ActivateSession => {
                    let mut dev = device_for_session.borrow_mut();
                    tracing::info!("Session resumed (VT switch back)");
                    let DeviceData { drm, libinput, .. } = &mut *dev;
                    if let Err(error) = super::session::resume_scanout(drm, libinput) {
                        tracing::error!(%error, "Session remains paused after failed scanout recovery");
                        return;
                    }
                    for device in dev.render_only_devices.values_mut() {
                        if let Err(e) = device.drm.activate(false) {
                            tracing::warn!(%e, "Failed to reactivate render-only DRM device");
                        }
                    }
                    let gpu = dev.gpu.clone();
                    let mut manager = gpu.manager.borrow_mut();
                    let Ok(mut renderer) = manager.single_renderer(&gpu.primary_render_node) else {
                        tracing::error!("Primary renderer unavailable after VT resume");
                        return;
                    };
                    let mut retries = Vec::new();
                    for (&crtc, surface) in dev.surfaces.iter_mut() {
                        surface.async_state.reset_all();
                        if let Err(e) = surface.compositor.reset_state() {
                            tracing::warn!(%e, output = %surface.output.name(), "Failed to reset DRM surface state");
                        }
                        surface.pending = false;
                        surface.dirty = true;
                        // A VT-switch-away/back always wakes every output,
                        // deliberately not trying to preserve a
                        // wlr-output-power-management-v1 blank across it:
                        // `reset_state()` above already re-primes the DRM
                        // surface from scratch, so continuing to treat it
                        // as off here would just be internally
                        // inconsistent with what `reset_state()` already
                        // did.
                        surface.powered_off = false;
                        state
                            .wlr_output_power_management_state
                            .force_on(&surface.output);
                        let retry = render_surface(state, surface, renderer.as_mut());
                        tracing::info!(
                            output = %surface.output.name(),
                            queued = surface.pending,
                            empty_frame_retry = retry.is_some(),
                            "VT resume: first frame after reset"
                        );
                        if let Some(delay) = retry {
                            retries.push((crtc, delay));
                        }
                    }
                    retries
                }
            };

            for (crtc, delay) in retries {
                schedule_empty_frame_retry(
                    &loop_handle_for_session,
                    Rc::clone(&device_for_session),
                    crtc,
                    delay,
                );
            }
        },
    )?;

    // Connector changes are meaningful only on the selected scanout GPU.
    // Whole render-only GPUs may appear/disappear at runtime and are added to
    // or removed from the import manager without changing output ownership.
    let device_for_udev = Rc::clone(&device);
    let loop_handle_for_udev = event_loop.handle();
    let mut session_for_udev = session.clone();
    event_loop.handle().insert_source(
        udev_backend,
        move |event, _, state: &mut Tide| match event {
            UdevEvent::Added { device_id, path } => {
                let Ok(node) = DrmNode::from_path(&path) else {
                    return;
                };
                if node.ty() != NodeType::Primary {
                    return;
                }
                // Check before doing any of the open/DRM/GBM/EGL work below --
                // udev can fire a duplicate or already-tracked `Added` (e.g. a
                // spurious re-add of the primary GPU), and there's no reason to
                // open and immediately discard a device fd for that case.
                {
                    let dev = device_for_udev.borrow();
                    if dev.render_only_devices.contains_key(&node)
                        || device_id == dev.drm.device_id()
                    {
                        return;
                    }
                }
                let vendor = gpu_vendor(&path);
                if state
                    .config
                    .gpu
                    .exclude
                    .iter()
                    .any(|selector| gpu_selector_matches(selector, &path, node, node, vendor))
                {
                    tracing::info!(?device_id, ?path, "Hot-added GPU is excluded");
                    return;
                }
                let fd = match session_for_udev.open(&path, open_flags) {
                    Ok(fd) => fd,
                    Err(error) => {
                        tracing::warn!(?path, %error, "Failed to open hot-added GPU");
                        return;
                    }
                };
                let device_fd = DrmDeviceFd::new(DeviceFd::from(fd));
                let (drm, notifier) = match DrmDevice::new(device_fd.clone(), true) {
                    Ok(pair) => pair,
                    Err(error) => {
                        tracing::warn!(?path, %error, "Failed to initialize hot-added DRM device");
                        return;
                    }
                };
                let gbm = match GbmDevice::new(device_fd) {
                    Ok(gbm) => gbm,
                    Err(error) => {
                        tracing::warn!(?path, %error, "Failed to initialize hot-added GBM device");
                        return;
                    }
                };
                // SAFETY: the display holds its own clone of the GBM device,
                // so the native display it wraps outlives it.
                let display = match unsafe { EGLDisplay::new(gbm.clone()) } {
                    Ok(display) => display,
                    Err(error) => {
                        tracing::warn!(?path, %error, "Failed to initialize hot-added EGL device");
                        return;
                    }
                };
                let render_node = EGLDevice::device_for_display(&display)
                    .ok()
                    .and_then(|device| device.try_get_render_node().ok().flatten())
                    .or_else(|| node.node_with_type(NodeType::Render).and_then(Result::ok))
                    .unwrap_or(node);
                drop(display);

                let mut dev = device_for_udev.borrow_mut();
                if let Err(error) = dev
                    .gpu
                    .manager
                    .borrow_mut()
                    .as_mut()
                    .add_node(render_node, gbm.clone())
                {
                    tracing::warn!(?path, %error, "Failed to register hot-added GPU renderer");
                    return;
                }
                let renderer_error = {
                    let mut manager = dev.gpu.manager.borrow_mut();
                    manager.single_renderer(&render_node).err()
                };
                if let Some(error) = renderer_error {
                    tracing::warn!(?path, %error, "Failed to create hot-added GPU renderer");
                    dev.gpu
                        .manager
                        .borrow_mut()
                        .as_mut()
                        .remove_node(&render_node);
                    return;
                }
                let token = match loop_handle_for_udev.insert_source(
                    notifier,
                    move |event, _, _state: &mut Tide| {
                        if let DrmEvent::Error(error) = event {
                            tracing::warn!(?node, %error, "DRM error on hot-added render-only GPU");
                        }
                    },
                ) {
                    Ok(token) => token,
                    Err(error) => {
                        tracing::warn!(%error, "Failed to register hot-added GPU event source");
                        dev.gpu
                            .manager
                            .borrow_mut()
                            .as_mut()
                            .remove_node(&render_node);
                        return;
                    }
                };
                dev.render_only_devices.insert(
                    node,
                    RenderOnlyDevice {
                        token,
                        render_node,
                        drm,
                        _gbm: gbm,
                    },
                );
                tracing::info!(
                    ?device_id,
                    ?path,
                    ?render_node,
                    "Registered hot-added render-only GPU"
                );
                refresh_dmabuf_feedback(state, &dev.gpu, dev.render_only_devices.values());
            }
            UdevEvent::Changed { device_id } => {
                let mut dev = device_for_udev.borrow_mut();
                if device_id != dev.drm.device_id() {
                    tracing::debug!(?device_id, "udev change on a different device, ignoring");
                    return;
                }
                tracing::info!(?device_id, "udev device changed, rescanning connectors");
                handle_connector_change(&mut dev, state);
            }
            UdevEvent::Removed { device_id } => {
                let mut dev = device_for_udev.borrow_mut();
                if device_id == dev.drm.device_id() {
                    tracing::error!(
                        ?device_id,
                        "The GPU TideWM is driving was removed; ending the session so \
                         control returns to the login/session manager (output ownership \
                         cannot migrate between GPUs at runtime)"
                    );
                    drop(dev);
                    // The compositor cannot render anything without its only
                    // GPU, so staying alive would mean a permanently black
                    // live session. Stopping the loop runs the normal
                    // teardown path -- the same fail-closed mechanism the
                    // session-lock client-crash path already uses.
                    state.loop_signal.stop();
                } else {
                    let node = dev
                        .render_only_devices
                        .keys()
                        .find(|node| node.dev_id() == device_id)
                        .copied();
                    if let Some(node) = node {
                        if let Some(device) = dev.render_only_devices.remove(&node) {
                            loop_handle_for_udev.remove(device.token);
                            dev.gpu
                                .manager
                                .borrow_mut()
                                .as_mut()
                                .remove_node(&device.render_node);
                            tracing::info!(?device_id, ?node, "Removed render-only GPU");
                            refresh_dmabuf_feedback(
                                state,
                                &dev.gpu,
                                dev.render_only_devices.values(),
                            );
                        }
                    } else {
                        tracing::debug!(?device_id, "udev device removed (not opened by TideWM)");
                    }
                }
            }
        },
    )?;

    // Slow maintenance fallback for clocks which can become actionable with
    // no external event (urgent repeats, automatic depth, cleanup). Rendering
    // itself is driven by the redraw eventfd above and each CRTC's VBlank.
    // An output that animates re-arms its own frames, so only animation no
    // output shows and scheduled caustics shorten the wake period.
    let device_for_timer = Rc::clone(&device);
    let mut last_texture_cleanup = Instant::now();
    event_loop
        .handle()
        .insert_source(Timer::immediate(), move |_, _, state: &mut Tide| {
            // Rate-limited, and never while VT-switched away: GL work on a
            // paused device has nothing to free and nothing to gain.
            if last_texture_cleanup.elapsed() >= TEXTURE_CACHE_CLEANUP_INTERVAL {
                last_texture_cleanup = Instant::now();
                let device = device_for_timer.borrow();
                if device.drm.is_active() {
                    device.gpu.cleanup_texture_caches();
                    drop(device);
                    state.ebb_after_texture_cleanup();
                }
            }
            let screens_off = {
                let device = device_for_timer.borrow();
                device.surfaces.values().all(|surface| surface.powered_off)
            };
            state.ebb_tick(screens_off);
            state.ebb_maintain(screens_off);
            animation_pacing::advance_frame_clocks(state);
            let active = state.has_active_animation();

            state.refresh_space();
            state.popups.cleanup();
            state.refresh_popup_grab();
            state.cleanup_capture();

            state.native_fifo_tick(|output| {
                let device = device_for_timer.borrow();
                if !device.drm.is_active() {
                    return None;
                }
                device
                    .surfaces
                    .values()
                    .find(|surface| &surface.output == output && !surface.powered_off)
                    .map(|surface| output_refresh_period(&surface.output))
            });
            let mut pacing = Vec::new();
            for surface in device_for_timer
                .borrow()
                .surfaces
                .values()
                .filter(|surface| !surface.powered_off)
            {
                let output = &surface.output;
                let sample = animation_pacing::OutputPacing::sample(
                    state,
                    output,
                    output_refresh_period(output),
                    active,
                );
                // A due caustics frame, or an animation whose frame chain
                // stopped (a failed queue leaves no VBlank or retry), needs
                // one wake; the output re-arms itself from there.
                let chain_idle = !surface.pending && surface.empty_frame_retry_pending.is_none();
                if sample.caustics.is_some_and(|delay| delay.is_zero())
                    || (sample.animating && chain_idle)
                {
                    state.request_output_redraw(output);
                }
                pacing.push(sample);
            }
            state.render.motion.native_maintenance.record_tick(
                active,
                pacing.iter().filter(|output| output.animating).count(),
            );
            TimeoutAction::ToDuration(animation_pacing::maintenance_delay(active, &pacing))
        })?;

    Ok(())
}

/// Consume coalesced damage requests and render each included ready CRTC once.
/// A CRTC already waiting for VBlank keeps its own `dirty` bit and is picked
/// up by the DRM event handler, so a slow output never blocks a faster one.
fn render_requested_surfaces(
    state: &mut Tide,
    device: &Rc<RefCell<DeviceData>>,
) -> Vec<(crtc::Handle, Duration)> {
    let mut dev = device.borrow_mut();
    let redraw = state.take_redraw_requests();
    for surface in dev.surfaces.values_mut() {
        if redraw.includes(&surface.output) {
            surface.dirty = true;
            state
                .render
                .motion
                .native_render_stats
                .entry(surface.output.clone())
                .or_default()
                .record_redraw_request();
        }
    }

    // While VT-switched away, preserve dirty state for ActivateSession's
    // reset/re-render path instead of logging DeviceInactive in a loop.
    if !dev.drm.is_active() {
        return Vec::new();
    }

    let gpu = dev.gpu.clone();
    let mut manager = gpu.manager.borrow_mut();
    let Ok(mut renderer) = manager.single_renderer(&gpu.primary_render_node) else {
        tracing::error!("Primary GPU renderer unavailable");
        return Vec::new();
    };
    let mut retries = Vec::new();
    for (&crtc, surface) in dev.surfaces.iter_mut() {
        if surface.powered_off {
            state.fail_captures_for_output(&surface.output);
            continue;
        }
        if surface_redraw_ready(
            surface.dirty,
            surface.pending,
            surface.empty_frame_retry_pending.is_some(),
        ) {
            if let Some(delay) = render_surface(state, surface, renderer.as_mut()) {
                retries.push((crtc, delay));
            }
        }
        // Capture requests use the same redraw wakeup and need the active EGL
        // renderer even if scanout damage collapsed to an empty frame.
        state.render_pending_captures(renderer.as_mut(), &surface.output, true);
        state.capture_pending_workspace_transition(renderer.as_mut(), &surface.output);
    }
    state.render_virtual_outputs(renderer.as_mut(), true);
    retries
}

fn gpu_has_connected_display(drm: &DrmDevice) -> bool {
    let Ok(res) = ControlDevice::resource_handles(drm) else {
        return false;
    };
    res.connectors().iter().any(|&handle| {
        ControlDevice::get_connector(drm, handle, true)
            .is_ok_and(|c| c.state() == connector::State::Connected)
    })
}

fn gpu_vendor(path: &std::path::Path) -> Option<GpuVendor> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let card = path.file_name()?.to_str()?;
    let vendor = std::fs::read_to_string(format!("/sys/class/drm/{card}/device/vendor")).ok()?;
    match vendor
        .trim()
        .trim_start_matches("0x")
        .to_ascii_lowercase()
        .as_str()
    {
        "1002" => Some(GpuVendor::Amd),
        "10de" => Some(GpuVendor::Nvidia),
        "8086" => Some(GpuVendor::Intel),
        _ => None,
    }
}

fn gpu_selector_matches(
    selector: &GpuSelector,
    path: &std::path::Path,
    primary_node: DrmNode,
    render_node: DrmNode,
    vendor: Option<GpuVendor>,
) -> bool {
    match selector {
        GpuSelector::Auto => false,
        GpuSelector::Vendor(expected) => vendor == Some(*expected),
        GpuSelector::Path(expected) => {
            expected == path
                || DrmNode::from_path(expected).is_ok_and(|node| {
                    node == primary_node
                        || node == render_node
                        || node.node_with_type(NodeType::Primary).and_then(Result::ok)
                            == Some(primary_node)
                        || node.node_with_type(NodeType::Render).and_then(Result::ok)
                            == Some(render_node)
                })
        }
    }
}

fn refresh_dmabuf_feedback<'a>(
    state: &mut Tide,
    gpu: &UdevGpu,
    devices: impl Iterator<Item = &'a RenderOnlyDevice>,
) {
    let Some(global) = state.dmabuf_global else {
        return;
    };
    let mut manager = gpu.manager.borrow_mut();
    let Ok(primary_renderer) = manager.single_renderer(&gpu.primary_render_node) else {
        return;
    };
    let primary_formats = primary_renderer.dmabuf_formats();
    let mut formats = vec![(gpu.primary_render_node, primary_formats.clone())];
    let mut builder = DmabufFeedbackBuilder::new(gpu.primary_render_node.dev_id(), primary_formats);
    for device in devices {
        let Ok(renderer) = manager.single_renderer(&device.render_node) else {
            continue;
        };
        let device_formats = renderer.dmabuf_formats();
        formats.push((device.render_node, device_formats.clone()));
        builder = builder.add_preference_tranche(
            device.render_node.dev_id(),
            TrancheFlags::empty(),
            device_formats,
            4..=6,
        );
    }
    match builder.build() {
        Ok(feedback) => {
            state.dmabuf_state.set_default_feedback(&global, &feedback);
            state.native_dmabuf_feedback = Some(NativeDmabufFeedback {
                render: feedback,
                formats,
            });
        }
        Err(error) => tracing::warn!(%error, "Failed to refresh multi-GPU DMA-BUF feedback"),
    }
}

fn connector_type_name(connector: &connector::Info) -> String {
    format!(
        "{}-{}",
        connector.interface().as_str(),
        connector.interface_id()
    )
}

/// `connector`'s modes as [`ModeCandidate`]s. When the kernel flags no mode
/// preferred, the one matching the EDID's preferred timing stands in
/// (`native_mode::native_mode_index`).
fn mode_candidates(connector: &connector::Info, edid: Option<NativeTiming>) -> Vec<ModeCandidate> {
    let mut candidates: Vec<ModeCandidate> = connector
        .modes()
        .iter()
        .map(|mode| ModeCandidate {
            width: i32::from(mode.size().0),
            height: i32::from(mode.size().1),
            refresh_mhz: Mode::from(*mode).refresh,
            preferred: mode.mode_type().contains(ModeTypeFlags::PREFERRED),
            interlaced: mode.flags().contains(ModeFlags::INTERLACE),
            // Every mode here comes from the kernel; TideWM makes up none.
            generated: false,
        })
        .collect();
    if let Some(native) = native_mode_index(&candidates, edid) {
        candidates[native].preferred = true;
    }
    candidates
}

/// The display's native mode: the kernel's preferred mode, else the EDID's
/// preferred timing.
fn connector_preferred_mode(
    connector: &connector::Info,
    edid: Option<NativeTiming>,
) -> Option<DrmMode> {
    let index = native_mode_index(&mode_candidates(connector, edid), None)?;
    connector.modes().get(index).copied()
}

/// The mode clients see flagged as preferred, even when TideWM drives
/// another one: the native mode, else the automatic mode, so a connector
/// that reports no preferred mode still advertises one.
fn advertised_preferred_mode(
    connector: &connector::Info,
    edid: Option<NativeTiming>,
) -> Option<DrmMode> {
    connector_preferred_mode(connector, edid).or_else(|| pick_default_mode(connector, edid))
}

/// The mode a connector comes up in when the config names none: the native
/// size at its highest refresh rate, by KWin's rule in
/// `output_defaults::pick_default_mode`.
fn pick_default_mode(connector: &connector::Info, edid: Option<NativeTiming>) -> Option<DrmMode> {
    let candidates = mode_candidates(connector, edid);
    let is_vga = connector.interface() == connector::Interface::VGA;
    crate::output_defaults::pick_default_mode(&candidates, is_vga)
        .and_then(|index| connector.modes().get(index).copied())
}

/// Config-driven mode selection: `requested` (an `OutputConfig::mode` string
/// like `"1920x1080@60"`) is matched against every mode the connector
/// actually reports. Choose the closest calculated refresh within half a Hz,
/// preserving whole-Hz config compatibility while distinguishing fractional
/// modes such as 59.94 and 60. Falls back to [`pick_default_mode`] if
/// `requested` is `None` or matches nothing.
fn pick_mode(
    connector: &connector::Info,
    edid: Option<NativeTiming>,
    requested: Option<&str>,
) -> Option<DrmMode> {
    let modes = connector.modes();
    if let Some(requested) = requested {
        if let Some((w, h, refresh)) = crate::config::parse_mode_str(requested) {
            let found = modes
                .iter()
                .filter(|m| {
                    let (mw, mh) = m.size();
                    mw as i32 == w && mh as i32 == h
                })
                .filter_map(|m| {
                    let difference = refresh
                        .map(|r| (f64::from(Mode::from(*m).refresh) / 1000.0 - r).abs())
                        .unwrap_or(0.0);
                    (difference < 0.5).then_some((m, difference))
                })
                .min_by(|(_, a), (_, b)| a.total_cmp(b))
                .map(|(mode, _)| mode);
            if let Some(m) = found {
                return Some(*m);
            }
            tracing::warn!(
                requested,
                "Configured output mode not found; using the automatic mode"
            );
        } else {
            tracing::warn!(
                requested,
                "Failed to parse configured output mode; using the automatic mode"
            );
        }
    }
    pick_default_mode(connector, edid)
}

/// Modes to try, in order, when bringing up `connector` without an output
/// transaction: the configured or automatic mode, then the connector's
/// preferred mode in case the faster automatic one fails to light up.
fn startup_modes(
    connector: &connector::Info,
    edid: Option<NativeTiming>,
    requested: Option<&str>,
) -> Vec<DrmMode> {
    let mut modes: Vec<DrmMode> = pick_mode(connector, edid, requested).into_iter().collect();
    if let Some(preferred) = connector_preferred_mode(connector, edid) {
        if !modes.contains(&preferred) {
            modes.push(preferred);
        }
    }
    modes
}

/// Every mode `connector` reports, in the kernel's order, for
/// wlr-output-management, with [`advertised_preferred_mode`] flagged.
fn connector_head_modes(connector: &connector::Info, edid: Option<NativeTiming>) -> Vec<HeadMode> {
    let preferred = advertised_preferred_mode(connector, edid);
    head_modes(
        connector
            .modes()
            .iter()
            .map(|mode| (Mode::from(*mode), Some(*mode) == preferred)),
    )
}

/// Whether the config turns this connector off with `enabled = false`.
/// The block may address the monitor by connector name or by its
/// `make model serial` description, like every other output lookup.
fn disabled_in_config(state: &Tide, identity: &ConnectorIdentity, connector_name: &str) -> bool {
    crate::config::OutputConfig::find(
        &state.config.outputs,
        connector_name,
        &identity.make,
        &identity.model,
        identity.serial_number.as_deref(),
    )
    .is_some_and(|config| !config.enabled)
}

/// Lists connected connectors that have no scanout surface as disabled
/// heads, so output management can show and enable them.
fn publish_disabled_heads(dev: &DeviceData, state: &mut Tide) {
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

/// Brings up scanout and an `Output` for `connector` on `crtc`. `setup`
/// comes from an output transaction enabling a head; without it the mode,
/// scale, transform and position come from the connector's config block,
/// as on startup and hotplug.
#[allow(clippy::too_many_arguments)]
fn create_surface(
    drm: &mut DrmDevice,
    gbm: &GbmDevice<DrmDeviceFd>,
    render_node: DrmNode,
    render_formats: &[Format],
    connector: &connector::Info,
    crtc: crtc::Handle,
    state: &mut Tide,
    setup: Option<OutputSetup>,
) -> Option<SurfaceData> {
    let connector_name = connector_type_name(connector);
    let identity = ConnectorIdentity::read(drm, connector, &connector_name);
    let output_config = crate::config::OutputConfig::find(
        &state.config.outputs,
        &connector_name,
        &identity.make,
        &identity.model,
        identity.serial_number.as_deref(),
    )
    .cloned();

    let modes = match setup {
        Some(setup) => vec![connector
            .modes()
            .iter()
            .find(|mode| Mode::from(**mode) == setup.mode)
            .copied()?],
        None => startup_modes(
            connector,
            identity.preferred_timing,
            output_config.as_ref().and_then(|c| c.mode.as_deref()),
        ),
    };
    let attempts = modes.len();
    for (attempt, mode) in modes.into_iter().enumerate() {
        if attempt > 0 {
            tracing::warn!(
                connector_name,
                size = ?mode.size(),
                refresh = mode.vrefresh(),
                "Retrying output setup with the connector's preferred mode"
            );
        }
        let surface = create_surface_in_mode(
            drm,
            gbm,
            render_node,
            render_formats,
            connector,
            crtc,
            state,
            setup,
            output_config.as_ref(),
            &identity,
            mode,
        );
        if surface.is_some() || attempt + 1 == attempts {
            return surface;
        }
    }
    None
}

/// One attempt of [`create_surface`] in `mode`. Nothing is published
/// unless every step succeeds, so a failed attempt can be retried.
#[allow(clippy::too_many_arguments)]
fn create_surface_in_mode(
    drm: &mut DrmDevice,
    gbm: &GbmDevice<DrmDeviceFd>,
    render_node: DrmNode,
    render_formats: &[Format],
    connector: &connector::Info,
    crtc: crtc::Handle,
    state: &mut Tide,
    setup: Option<OutputSetup>,
    output_config: Option<&crate::config::OutputConfig>,
    identity: &ConnectorIdentity,
    mode: DrmMode,
) -> Option<SurfaceData> {
    let connector_name = connector_type_name(connector);
    tracing::info!(
        connector_name,
        size = ?mode.size(),
        refresh = mode.vrefresh(),
        "Setting up output"
    );

    let drm_surface = match drm.create_surface(crtc, mode, &[connector.handle()]) {
        Ok(s) => s,
        Err(e) => {
            tracing::error!(%e, connector_name, "Failed to create DRM surface");
            return None;
        }
    };

    // Report live VRR capability. The requested policy is applied by
    // `render_surface`, where on-demand fullscreen state is current.
    match drm_surface.vrr_supported(connector.handle()) {
        Ok(support) => tracing::info!(
            connector_name,
            configured = ?output_config
                .as_ref()
                .and_then(|config| config.adaptive_sync)
                .unwrap_or(state.config.adaptive_sync),
            hardware_support = ?support,
            "Adaptive-sync (VRR) capability"
        ),
        Err(e) => tracing::debug!(%e, connector_name, "Could not query VRR support"),
    }

    let (phys_w, phys_h) = connector.size().unwrap_or((0, 0));
    let output = Output::new(
        connector_name.clone(),
        PhysicalProperties {
            size: (phys_w as i32, phys_h as i32).into(),
            subpixel: Subpixel::Unknown,
            make: identity.make.clone(),
            model: identity.model.clone(),
            serial_number: identity.physical_serial(),
        },
    );
    if identity.serial_number.is_none() {
        mark_serial_unknown(&output);
    }
    // Smithay derives millihertz from pixel clock, horizontal/vertical totals,
    // and scan flags; DRM's integer vrefresh field loses fractional rates.
    let output_mode = Mode::from(mode);
    set_output_modes(
        &output,
        connector_head_modes(connector, identity.preferred_timing),
    );
    // An `output` block's scale wins; otherwise the scale follows the
    // panel's physical size and this mode.
    let scale = Scale::Fractional(match setup {
        Some(setup) => setup.scale,
        None => output_config.and_then(|c| c.scale).unwrap_or_else(|| {
            auto_scale(
                (phys_w as i32, phys_h as i32),
                (output_mode.size.w, output_mode.size.h),
            )
        }),
    });
    tracing::info!(
        connector_name,
        physical_size_mm = ?(phys_w, phys_h),
        scale = scale.fractional_scale(),
        automatic = setup.is_none() && output_config.and_then(|c| c.scale).is_none(),
        "Output scale"
    );
    let transform = match setup {
        Some(setup) => setup.transform,
        None => output_config
            .map(|c| c.transform)
            .unwrap_or_default()
            .to_transform(),
    };
    let Some(logical_size) =
        logical_output_size(output_mode.size, transform, scale.fractional_scale())
    else {
        tracing::error!(
            connector_name,
            mode = ?output_mode.size,
            scale = scale.fractional_scale(),
            ?transform,
            "Output geometry does not fit TideWM's logical coordinate domain"
        );
        return None;
    };
    let requested_position = match setup {
        Some(setup) => Some(setup.position),
        None => output_config
            .and_then(|config| config.position)
            .map(Into::into),
    };
    let Some((position, preserved_request)) = resolve_output_position(
        state
            .space
            .outputs()
            .filter_map(|output| state.space.output_geometry(output)),
        requested_position,
        logical_size,
    ) else {
        tracing::error!(
            connector_name,
            ?logical_size,
            "Could not place output inside TideWM's logical coordinate domain"
        );
        return None;
    };
    if requested_position.is_some() && !preserved_request {
        tracing::warn!(
            connector_name,
            requested = ?requested_position,
            fallback = ?position,
            ?logical_size,
            "Configured output position exceeds the representable desktop; using automatic placement"
        );
    }
    output.change_current_state(
        Some(output_mode),
        Some(transform),
        Some(scale),
        Some(position),
    );
    // Clients see the connector's own preferred mode flagged as preferred,
    // which may differ from the faster mode TideWM picked.
    output.set_preferred(
        advertised_preferred_mode(connector, identity.preferred_timing)
            .map(Mode::from)
            .unwrap_or(output_mode),
    );

    let mut planes = match drm.planes(&crtc) {
        Ok(p) => p,
        Err(e) => {
            tracing::error!(%e, connector_name, "Failed to query CRTC planes");
            return None;
        }
    };
    // Using an overlay plane on an Nvidia card breaks scanout.
    if let Ok(driver) = drm.get_driver() {
        let is_nvidia = driver
            .name()
            .to_string_lossy()
            .to_lowercase()
            .contains("nvidia")
            || driver
                .description()
                .to_string_lossy()
                .to_lowercase()
                .contains("nvidia");
        if is_nvidia {
            planes.overlay = vec![];
        }
    }

    let allocator = GbmAllocator::new(
        gbm.clone(),
        GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
    );
    let compositor = match DrmCompositor::new(
        &output,
        drm_surface,
        Some(planes),
        allocator,
        GbmFramebufferExporter::new(gbm.clone(), render_node.into()),
        SUPPORTED_COLOR_FORMATS.iter().copied(),
        render_formats.iter().copied(),
        drm.cursor_size(),
        Some(gbm.clone()),
    ) {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(%e, connector_name, "Failed to create DRM compositor");
            return None;
        }
    };

    // Publish the output only after every fallible DRM setup step succeeds.
    // A failed plane query or compositor construction must not leave a
    // mapped `wl_output` global that has no scanout surface behind it.
    let global = state.connect_output(&output, position);

    let async_state =
        super::async_flip::AsyncFlipState::new(compositor.surface(), gbm.clone(), render_node);
    Some(SurfaceData {
        dmabuf_feedback: None,
        compositor,
        output,
        global,
        pending: false,
        dirty: true,
        empty_frame_retry_pending: None,
        failed_frames: 0,
        powered_off: false,
        vrr_target: None,
        vrr_commit: super::vrr_commit::VrrCommit::default(),
        async_state,
        async_release_check_pending: None,
    })
}

/// Rescans connectors on `dev`'s GPU and reconciles `dev.surfaces` with
/// whatever changed: a newly connected display gets a fresh `create_surface`
/// call (same path startup uses), a disconnected one gets torn down and
/// unmapped from `state.space`. Called on the udev `Changed` event for this
/// device -- see `init_udev`'s hotplug registration.
fn handle_connector_change(dev: &mut DeviceData, state: &mut Tide) {
    let scan_result = match dev.scanner.scan_connectors(&dev.drm) {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(%e, "Failed to rescan DRM connectors");
            return;
        }
    };

    for event in scan_result.iter() {
        match event {
            DrmScanEvent::Connected {
                connector,
                crtc: Some(crtc),
            } => {
                if dev.surfaces.contains_key(&crtc) {
                    continue;
                }
                let name = connector_type_name(&connector);
                let identity = ConnectorIdentity::read(&dev.drm, &connector, &name);
                if disabled_in_config(state, &identity, &name) {
                    tracing::info!(
                        name,
                        "Output disabled in config; listing it as a disabled head"
                    );
                    continue;
                }
                match create_surface(
                    &mut dev.drm,
                    &dev.gbm,
                    dev.gpu.primary_render_node,
                    &dev.render_formats,
                    &connector,
                    crtc,
                    state,
                    None,
                ) {
                    Some(surface) => {
                        tracing::info!(?crtc, "New output connected");
                        state.retile();
                        dev.surfaces.insert(crtc, surface);
                    }
                    None => tracing::warn!(
                        ?crtc,
                        "Failed to create DRM surface for newly connected output"
                    ),
                }
            }
            DrmScanEvent::Disconnected {
                crtc: Some(crtc), ..
            } => {
                if let Some(surface) = dev.surfaces.remove(&crtc) {
                    tracing::info!(?crtc, "Output disconnected");
                    // Every window owned by this output migrates to a
                    // still-connected fallback (same workspace numbers) so
                    // neither tiled nor floating content becomes permanently
                    // unreachable. No-op if this was the only output.
                    state.disconnect_output(&surface.output);
                    state.retract_output_global(surface.global);
                }
            }
            DrmScanEvent::Changed {
                connector,
                crtc: Some(crtc),
            } => {
                if let Some(surface) = dev.surfaces.get(&crtc) {
                    // Only the modes and the EDID's preferred timing are
                    // refreshed here. Make, model and serial stay as the
                    // output was created with: Smithay fixes an `Output`'s
                    // `PhysicalProperties` (and the description built from
                    // them) at `Output::new`, and wlr-output-management
                    // treats them as constant per head. A monitor swapped
                    // without a disconnect (some KVMs and docks) keeps the
                    // old identity until it is unplugged or disabled and
                    // enabled again; disabled heads re-read it every time.
                    let name = connector_type_name(&connector);
                    let edid =
                        ConnectorIdentity::read(&dev.drm, &connector, &name).preferred_timing;
                    set_output_modes(&surface.output, connector_head_modes(&connector, edid));
                    if let Some(preferred) = advertised_preferred_mode(&connector, edid) {
                        surface.output.set_preferred(Mode::from(preferred));
                    }
                }
            }
            _ => {}
        }
    }
    publish_disabled_heads(dev, state);
    state.refresh_output_heads();
}

/// How often the maintenance timer sweeps every GPU's released textures.
const TEXTURE_CACHE_CLEANUP_INTERVAL: Duration = Duration::from_secs(5);

/// Estimate one retrace from the output's live millihertz refresh value. If a
/// mode is temporarily absent, retry slowly instead of assuming hardware.
fn output_refresh_period(output: &Output) -> Duration {
    live_output_refresh_period(output).unwrap_or_else(|| Duration::from_secs(1))
}

/// One retrace derived from the output's advertised live mode. Callers which
/// cannot proceed without a real cadence use `None` rather than inventing one.
pub(crate) fn live_output_refresh_period(output: &Output) -> Option<Duration> {
    output
        .current_mode()
        .and_then(|mode| {
            u64::try_from(mode.refresh)
                .ok()
                .filter(|refresh| *refresh > 0)
        })
        .map(|refresh_millihz| Duration::from_nanos(1_000_000_000_000 / refresh_millihz))
}

fn surface_redraw_ready(dirty: bool, pending: bool, retry_pending: bool) -> bool {
    dirty && !pending && !retry_pending
}

/// Whether an estimated-VBlank timer renders when it fires. It only paces
/// the CRTC after an empty frame; it renders when damage was requested while
/// it waited or the previous frame left an animation running, and never on a
/// powered-off CRTC. Otherwise the output goes idle, like niri's `Niri::on_estimated_vblank_timer` moving
/// `WaitingForEstimatedVBlank` to `Idle`.
fn estimated_vblank_renders(dirty: bool, powered_off: bool) -> bool {
    dirty && !powered_off
}

/// `FrameError::EmptyFrame` does not produce a page flip, and therefore no
/// VBlank event to drive the next render. Arm at most one estimated-VBlank
/// timer per CRTC. Redraw requests that arrive meanwhile only mark the
/// surface dirty. The timer renders once if the surface is dirty and re-arms
/// only when that render still has an active animation, so a damage-free
/// client commit cannot create a permanent wake-up loop and an idle output
/// does not render a second empty frame.
fn schedule_empty_frame_retry<'l>(
    loop_handle: &LoopHandle<'l, Tide>,
    device: Rc<RefCell<DeviceData>>,
    crtc: crtc::Handle,
    delay: Duration,
) {
    let generation = {
        let mut dev = device.borrow_mut();
        let Some(surface) = dev.surfaces.get(&crtc) else {
            return;
        };
        if surface.empty_frame_retry_pending.is_some() {
            return;
        }

        dev.next_empty_frame_retry_generation =
            dev.next_empty_frame_retry_generation.wrapping_add(1);
        let generation = dev.next_empty_frame_retry_generation;
        dev.surfaces
            .get_mut(&crtc)
            .unwrap()
            .empty_frame_retry_pending = Some(generation);
        generation
    };

    let weak_device = Rc::downgrade(&device);
    let retry_loop_handle = loop_handle.clone();
    let insert_result = loop_handle.insert_source(
        Timer::from_duration(delay),
        move |_, _, state: &mut Tide| {
            let Some(device) = weak_device.upgrade() else {
                return TimeoutAction::Drop;
            };

            let retry = {
                let mut dev = device.borrow_mut();
                if !dev.drm.is_active() {
                    if let Some(surface) = dev.surfaces.get_mut(&crtc) {
                        if surface.empty_frame_retry_pending == Some(generation) {
                            surface.empty_frame_retry_pending = None;
                            surface.dirty = true;
                        }
                    }
                    return TimeoutAction::Drop;
                }

                let gpu = dev.gpu.clone();
                let Some(surface) = dev.surfaces.get_mut(&crtc) else {
                    return TimeoutAction::Drop;
                };
                // A successful queue may have cancelled this timer and a
                // later EmptyFrame may already have armed its replacement.
                // Only the exact timer generation that is still registered
                // may consume the pending retry.
                if surface.empty_frame_retry_pending != Some(generation) {
                    return TimeoutAction::Drop;
                }

                surface.empty_frame_retry_pending = None;
                if !surface.powered_off {
                    state.finish_fifo_frame(&surface.output);
                }
                // Powered off via wlr-output-power-management-v1 since this
                // retry was armed (`compositor.clear()`, see
                // `Tide::set_output_power`, does not itself cancel an
                // already-scheduled retry timer) -- don't render or queue a
                // frame on a CRTC that's supposed to be dark. `dirty` is
                // left alone: powering back on is what sets it, not this.
                // Otherwise, nothing queued while this timer paced the CRTC
                // means the output goes idle instead of rendering a second
                // empty frame.
                if !estimated_vblank_renders(surface.dirty, surface.powered_off) {
                    if !surface.powered_off {
                        state
                            .render
                            .motion
                            .native_render_stats
                            .entry(surface.output.clone())
                            .or_default()
                            .record_idle_estimated_vblank();
                    }
                    return TimeoutAction::Drop;
                }
                // The maintenance timer no longer ticks at an animating
                // output's rate, so this chain advances its own physics.
                animation_pacing::advance_frame_clocks(state);
                let mut manager = gpu.manager.borrow_mut();
                let retry = match manager.single_renderer(&gpu.primary_render_node) {
                    Ok(mut renderer) => render_surface(state, surface, renderer.as_mut()),
                    Err(error) => {
                        tracing::error!(%error, "Primary renderer unavailable for retry");
                        None
                    }
                };
                retry.filter(|_| surface.dirty || state.fifo_frame_pending(&surface.output))
            };

            if let Some(delay) = retry {
                schedule_empty_frame_retry(&retry_loop_handle, Rc::clone(&device), crtc, delay);
            }

            TimeoutAction::Drop
        },
    );

    if let Err(e) = insert_result {
        // Preserve the redraw if calloop rejects the timer. The regular
        // bounded poll will retry instead of silently losing the frame.
        if let Some(surface) = device.borrow_mut().surfaces.get_mut(&crtc) {
            if surface.empty_frame_retry_pending == Some(generation) {
                surface.empty_frame_retry_pending = None;
                surface.dirty = true;
            }
        }
        tracing::warn!(%e, ?crtc, "Failed to schedule empty-frame retry");
    }
}

/// Names an element reported above a fullscreen window: the layer namespace
/// or window app_id for a client surface, otherwise TideWM's element type.
/// Runs only on fullscreen frames that are blocked, for one element.
fn scanout_blocker_label(state: &Tide, output: &Output, element: &OutputRenderElements) -> String {
    use smithay::backend::renderer::element::{Element, Id};
    if element.kind() == Kind::Cursor {
        return "cursor".to_owned();
    }
    let id = element.id();
    let owns = |root: &WlSurface| {
        let found = std::cell::Cell::new(false);
        smithay::wayland::compositor::with_surface_tree_downward(
            root,
            (),
            |_, _, _| smithay::wayland::compositor::TraversalAction::DoChildren(()),
            |surface, _, _| {
                if Id::from_wayland_resource(surface) == *id {
                    found.set(true);
                }
            },
            |_, _, _| !found.get(),
        );
        found.get()
    };
    for layer in smithay::desktop::layer_map_for_output(output).layers() {
        if owns(layer.wl_surface()) {
            return format!("layer:{}", layer.namespace());
        }
    }
    for window in state.space.elements() {
        let Some(toplevel) = window.toplevel() else {
            continue;
        };
        if owns(toplevel.wl_surface()) {
            let (app_id, _) = state.toplevel_identity(toplevel.wl_surface());
            return format!("window:{}", app_id.unwrap_or_default());
        }
    }
    #[allow(unreachable_patterns)]
    let kind = match element {
        OutputRenderElements::Space(_) => "space",
        OutputRenderElements::Cursor(_) => "cursor",
        OutputRenderElements::Composited(_) => "composited",
        OutputRenderElements::DepthImage(_) => "depth-image",
        OutputRenderElements::Wallpaper(_) => "wallpaper",
        OutputRenderElements::Lock(_) => "lock",
        OutputRenderElements::WaterGlass(_) => "water-glass",
        OutputRenderElements::FrostGlass(_) => "frost-glass",
        OutputRenderElements::CustomShader(_) => "custom-shader",
        OutputRenderElements::Shadow(_) => "shadow",
        OutputRenderElements::RoundedSurface(_) => "rounded-surface",
        OutputRenderElements::AnimatedSurface(_) => "animated-surface",
        OutputRenderElements::AnimatedRoundedSurface(_) => "animated-rounded-surface",
        OutputRenderElements::WindowSnapshot(_) => "window-snapshot",
        OutputRenderElements::Border(_) => "border",
        OutputRenderElements::Ripple(_) => "ripple",
        OutputRenderElements::DepthTransition(_) => "depth-transition",
        OutputRenderElements::OceanCanvas(_) => "ocean-canvas",
        OutputRenderElements::Caustics(_) => "caustics",
        OutputRenderElements::Compass(_) => "compass",
        OutputRenderElements::WorkspaceTransition(_) => "workspace-transition",
        OutputRenderElements::WorkspaceGlide(_) => "workspace-glide",
        OutputRenderElements::Dim(_) => "dim",
        _ => "other",
    };
    kind.to_owned()
}

fn render_surface(
    state: &mut Tide,
    surface: &mut SurfaceData,
    renderer: &mut GlesRenderer,
) -> Option<Duration> {
    let frame_start = Instant::now();
    let mut sample = super::perf::RenderSample::default();
    super::scene::prepare_render_scene(state);
    surface.dirty = false;

    let locked = !matches!(state.session_lock, SessionLock::Unlocked);

    let output = &surface.output;
    let vrr_requested = match state.adaptive_sync_for(&output.name()) {
        crate::config::AdaptiveSync::Off => false,
        crate::config::AdaptiveSync::On => true,
        crate::config::AdaptiveSync::OnDemand => {
            !locked
                && state
                    .fullscreen
                    .values()
                    .any(|entry| entry.output == output.name())
        }
    };
    if surface.compositor.vrr_enabled() != vrr_requested
        && surface.vrr_target != Some(vrr_requested)
    {
        surface.vrr_target = Some(vrr_requested);
        match surface.compositor.use_vrr(vrr_requested) {
            Ok(()) => {
                surface.vrr_commit.changed();
                tracing::info!(
                    output = output.name(),
                    enabled = vrr_requested,
                    "Adaptive-sync (VRR) state changed"
                )
            }
            Err(error) => tracing::warn!(
                %error,
                output = output.name(),
                enabled = vrr_requested,
                "Failed to change adaptive-sync (VRR) state"
            ),
        }
    } else if surface.compositor.vrr_enabled() == vrr_requested {
        surface.vrr_target = Some(vrr_requested);
    }
    // Built once for this frame and shared by every consumer below; nothing
    // between here and the frame callbacks moves a window. A locked frame
    // draws no windows, but presentation feedback still needs the scene to
    // clear their scanout state.
    let scene = match state.render_placements(output) {
        Some(scene) => scene,
        None if locked => Vec::new(),
        None => return None,
    };
    let placements: &[crate::placement::PlacedWindow] = if locked { &[] } else { &scene };
    // The renderer has a current EGL context here, but the DRM target has
    // not been bound by `render_frame` yet. Capture now so glass uses the
    // current window position in this visible frame; capturing afterward
    // made interactive moves visibly trail and flicker. Same-sized captures
    // reuse their existing window texture.
    let backdrop_start = Instant::now();
    if !locked {
        state.capture_window_backdrops(renderer, output, placements);
        state.capture_layer_backdrops(renderer, output, placements);
    }
    sample.backdrops = backdrop_start.elapsed();
    let size = output
        .current_mode()
        .map(|m| output.current_transform().transform_size(m.size))
        .unwrap_or_default();
    let output_scale = output.current_scale();
    let scale = output_scale.fractional_scale();
    let output_loc = state
        .space
        .output_geometry(output)
        .map(|geo| geo.loc)
        .unwrap_or_default();

    let toast_element = (!locked)
        .then(|| state.toast_element(output, renderer))
        .flatten();
    if state.toast.as_ref().is_some_and(|toast| toast.expired()) {
        state.toast = None;
        #[cfg(feature = "accessibility")]
        state.sync_accessibility_tree();
    }

    // `cursor_hide_after_ms` (`Tide::note_pointer_motion` arms the
    // wake-up timer that gets a render to actually run at this moment on an
    // otherwise-static desktop) takes priority over everything else below --
    // independent of `cursor_always_visible`, which only concerns a
    // *client's* own hide request, not this compositor-driven timer.
    let idle_hidden = state.config.cursor_hide_after_ms > 0
        && state.input.last_pointer_motion.elapsed()
            >= Duration::from_millis(state.config.cursor_hide_after_ms as u64);
    // A locked pointer (`wp-pointer-constraints-v1`, e.g. Minecraft's mouse
    // look) never receives absolute motion, so its last on-screen position
    // is permanently stale -- always hide the system cursor while locked
    // rather than render a frozen arrow, regardless of `cursor_always_visible`
    // (which only concerns a client's own hide request, not this).
    let pointer_locked = state.pointer_is_locked();
    // Otherwise, `cursor_always_visible` overrides a client's own hide
    // request (`CursorImageStatus::Hidden`, e.g. a terminal hiding its
    // pointer glyph after inactivity) -- falls back to the plain default
    // arrow, the same as an unrecognized named icon would.
    let forced_visible_status = CursorImageStatus::Named(CursorIcon::Default);
    let hidden_status = CursorImageStatus::Hidden;
    // While locked, never reuse a client-provided cursor surface from the
    // desktop underneath. A compositor-owned default glyph is safe to draw
    // over the lock and keeps the pointer usable before the lock client sets
    // its own state.
    // A waiting `pick-window` or `pick-color` shows a crosshair so the next
    // click reads as "choose", whatever cursor the client under the pointer
    // asked for.
    let pick_status = CursorImageStatus::Named(CursorIcon::Crosshair);
    let effective_cursor_status = if locked {
        &forced_visible_status
    } else if state.ipc.pick.is_some() {
        &pick_status
    } else if idle_hidden || pointer_locked {
        &hidden_status
    } else if matches!(state.input.cursor_status, CursorImageStatus::Hidden)
        && state.config.cursor_always_visible
    {
        &forced_visible_status
    } else {
        &state.input.cursor_status
    };

    let (cursor_surface_element, cursor_glyph_element) = match effective_cursor_status {
        CursorImageStatus::Surface(cursor_surface) => {
            let hotspot = with_states(cursor_surface, |states| {
                states
                    .data_map
                    .get::<CursorImageSurfaceData>()
                    .map(|data| data.lock().unwrap().hotspot)
                    .unwrap_or_default()
            });
            let pointer_loc = state
                .seat
                .get_pointer()
                .map(|p| p.current_location())
                .unwrap_or_default();
            let local = (pointer_loc - output_loc.to_f64()).to_physical(scale)
                - hotspot.to_f64().to_physical(scale);
            let elements: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                render_elements_from_surface_tree(
                    renderer,
                    cursor_surface,
                    local.to_i32_round(),
                    scale,
                    1.0,
                    KindEvaluation::from_fn(crate::handlers::alpha_modifier::cursor_kind),
                );
            (elements, None)
        }
        CursorImageStatus::Hidden => (Vec::new(), None),
        CursorImageStatus::Named(icon) => {
            let icon = *icon;
            let pointer_loc = state
                .seat
                .get_pointer()
                .map(|p| p.current_location())
                .unwrap_or_default();
            let local = (pointer_loc - output_loc.to_f64()).to_physical(scale);
            let elapsed = state.start_time.elapsed();
            let glyph = state
                .input
                .cursor_theme
                .as_mut()
                .and_then(|theme| {
                    theme.render_element(renderer, local, output_scale, elapsed, icon)
                })
                .or_else(|| cursor::fallback_glyph_element(renderer, local.into()));
            (Vec::new(), glyph)
        }
    };

    // A client drag'n'drop icon rides with the pointer, drawn with the cursor
    // elements. Never over the lock screen, same as client cursor surfaces.
    let mut cursor_surface_element = cursor_surface_element;
    if !locked {
        if let Some(icon) = state.input.dnd_icon.as_ref().filter(|icon| icon.is_alive()) {
            let pointer_loc = state
                .seat
                .get_pointer()
                .map(|p| p.current_location())
                .unwrap_or_default();
            let local = (pointer_loc - output_loc.to_f64()).to_physical(scale);
            cursor_surface_element.extend(render_elements_from_surface_tree(
                renderer,
                icon,
                local.to_i32_round(),
                scale,
                1.0,
                Kind::Unspecified,
            ));
        }
    }

    // Locked: skip window/layer-shell rendering (and the group tab strip,
    // which would otherwise leak window titles over the lock screen)
    // entirely, rather than rendering them and relying on the lock
    // elements below to opaquely cover them -- `space_render_elements`
    // pulls layer-shell content from `layer_map_for_output(output)`
    // unconditionally, independent of whatever `spaces` it's given, so an
    // empty space alone would not have hidden a panel/bar.

    // The overview shows window titles too -- same lock-gating as the tab
    // strip above, same reasoning.
    let overview_element = if locked {
        None
    } else {
        state
            .overview
            .as_ref()
            .filter(|overview| overview.output_name() == output.name())
            .and_then(|overview| overview.render_element(renderer))
    };
    // The minimap can show window titles too -- same lock-gating, same
    // reasoning as the overview above it.
    let minimap_element = if locked {
        Vec::new()
    } else {
        state.minimap_frame_element(renderer, output)
    };
    let depth_deck_element = if locked {
        None
    } else {
        state
            .depth_deck_overlay
            .as_ref()
            .filter(|deck| deck.output_name() == output.name())
            .and_then(|deck| deck.render_element(renderer))
    };
    let picker_element = if locked {
        None
    } else {
        state.screencast_picker_element(output, renderer)
    };

    let error_element = if locked {
        None
    } else {
        state.config_error_element(output, renderer)
    };
    let snap_preview = if locked {
        None
    } else {
        state.snap_preview_element(output)
    };

    let (mut depth_elements, depth_surfaces) = if locked {
        (HashMap::new(), Vec::new())
    } else {
        state.depth_frame_elements(renderer, output, placements)
    };
    #[allow(clippy::mutable_key_type)]
    let mut glass_layers = if locked {
        HashMap::new()
    } else {
        let surfaces = state.glass_eligible_surfaces(placements);
        let mut layers = state.glass_layer_elements(renderer, output, placements, &surfaces);
        layers.extend(state.layer_glass_elements(renderer, output));
        layers
    };
    // Glass windows render in their normal z-slot (the walk inserts each
    // glass layer behind its own surface); only depth-replaced windows are
    // skipped.
    let replaced_surfaces = depth_surfaces;
    // Insert backdrop effects inside the desktop walk so they remain above
    // layer-shell Background surfaces and below windows.
    let ripple_layers = if locked {
        Default::default()
    } else {
        state.ripple_frame_elements(renderer, output, placements)
    };
    let ocean_canvas = (!locked)
        .then(|| state.ocean_canvas_frame_element(renderer, output))
        .flatten();
    let caustics = (!locked)
        .then(|| state.caustics_frame_element(renderer, output))
        .flatten();
    let backdrop: Vec<OutputRenderElements> = ocean_canvas
        .into_iter()
        .chain(caustics)
        .chain(ripple_layers.below_windows)
        .collect();
    let space_elements = if locked {
        Vec::new()
    } else {
        state.desktop_render_elements(
            renderer,
            output,
            placements,
            &replaced_surfaces,
            &mut depth_elements,
            &mut glass_layers,
            backdrop,
            true,
        )?
    };

    let lock_elements = if locked {
        state.lock_render_elements(output, renderer)
    } else {
        Vec::new()
    };

    // Background-level placeholder behind compositor chrome and absent on lock.
    let welcome_element = if locked || !state.should_show_welcome_hint() {
        None
    } else {
        state.welcome_hint.as_ref().and_then(|hint| {
            hint.render_element(renderer, size, output.current_scale().fractional_scale())
        })
    };

    let wallpaper_element = if locked {
        None
    } else {
        state.wallpaper_element(output, renderer)
    };

    let workspace_transition = if locked {
        None
    } else {
        state.workspace_transition_frame_element(renderer, output)
    };
    let workspace_glide = if locked {
        None
    } else {
        state.workspace_glide_frame_element(output)
    };
    let depth_transition = if locked {
        None
    } else {
        state.depth_transition_frame_element(renderer, output)
    };
    let compass_elements = if locked {
        Vec::new()
    } else {
        state.compass_frame_elements(renderer, output)
    };
    let closing_windows = if locked {
        Vec::new()
    } else {
        state.closing_window_frame_elements(renderer, output)
    };
    // Keep both cursor representations above compositor overlays when
    // Smithay falls back to drawing them on the primary plane.
    let cursor_surface_count = cursor_surface_element.len();
    let has_software_cursor = cursor_glyph_element.is_some();
    let mut elements: Vec<OutputRenderElements> = Vec::new();
    elements.extend(
        cursor_surface_element
            .into_iter()
            .map(OutputRenderElements::Cursor),
    );
    elements.extend(cursor_glyph_element.map(OutputRenderElements::Composited));
    elements.extend(ripple_layers.above_all);
    elements.extend(
        picker_element
            .into_iter()
            .chain(minimap_element)
            .chain(depth_deck_element)
            .chain(overview_element)
            .chain(toast_element)
            .chain(error_element)
            .chain(welcome_element)
            .map(OutputRenderElements::Composited),
    );
    elements.extend(depth_transition);
    elements.extend(ripple_layers.above_windows);
    elements.extend(snap_preview.map(OutputRenderElements::Dim));
    elements.extend(compass_elements);
    elements.extend(workspace_transition);
    elements.extend(workspace_glide);
    elements.extend(closing_windows);
    elements.extend(space_elements);
    elements.extend(wallpaper_element.map(OutputRenderElements::Wallpaper));
    elements.extend(lock_elements.into_iter().map(OutputRenderElements::Lock));
    elements.extend(ripple_layers.below_all);

    let render_start = Instant::now();
    sample.scene = render_start
        .duration_since(frame_start)
        .saturating_sub(sample.backdrops);

    use smithay::backend::renderer::element::Element;
    let output_scale_f64 = smithay::utils::Scale::from(output.current_scale().fractional_scale());
    let output_phys = output.current_mode().map(|mode| {
        smithay::utils::Rectangle::from_size(output.current_transform().transform_size(mode.size))
    });
    let fullscreen_surface = (!locked)
        .then(|| {
            state
                .fullscreen
                .iter()
                .find(|(_, entry)| entry.output == output.name())
                .map(|(surface, _)| surface.clone())
        })
        .flatten();
    let atomic_async_supported = state
        .udev_gpu
        .as_ref()
        .is_some_and(|gpu| gpu.drm_capabilities.supports_atomic_async_flip());
    let tearing_requested = atomic_async_supported
        && fullscreen_surface
            .as_ref()
            .is_some_and(|surface| state.tearing_enabled_for_surface(&output.name(), surface));
    let cursor_snapshot = output_phys.and_then(|output_phys| {
        super::async_flip::snapshot_cursor(
            &elements,
            output_scale_f64,
            has_software_cursor,
            cursor_surface_count,
            output_phys,
        )
    });

    if surface.async_state.is_armed() {
        use super::async_flip::AsyncExitReason;
        sample.async_exit = match (
            tearing_requested,
            fullscreen_surface.as_ref(),
            output_phys,
            cursor_snapshot.as_ref(),
        ) {
            (true, Some(_), Some(_), None) => Some(AsyncExitReason::CursorImage),
            (true, Some(fs_surface), Some(output_phys), Some(cursor_snap)) => {
                let queue_start = Instant::now();
                let outcome = surface.async_state.try_async_flip(
                    surface.compositor.surface(),
                    &elements,
                    fs_surface,
                    output_phys,
                    output_scale_f64,
                    cursor_snap,
                    state.config.async_cursor_move,
                    output.current_transform(),
                    async_release::release_window(output),
                    |states| state.take_presentation_feedback(output, states, &scene),
                );
                if let Some(report) = surface.async_state.take_cursor_move_report() {
                    sample.cursor_move = report.ok;
                    sample.cursor_move_failed = !report.ok;
                    sample.cursor_move_ioctl = report.ioctl;
                }
                match outcome {
                    super::async_flip::AsyncFlipOutcome::Skipped {
                        cursor_plane,
                        render_states,
                    } => {
                        // The client has nothing new (at most the cursor
                        // moved), so no flip and no VBlank: handle it like an
                        // empty frame and stay armed.
                        sample.empty = true;
                        sample.cursor_plane = cursor_plane;
                        state.send_layer_frames(output, state.start_time.elapsed(), &render_states);
                        state.send_window_frames(output, state.start_time.elapsed(), placements);
                        state.has_active_animation();
                        if state.output_has_active_animation(output, placements) {
                            surface.dirty = true;
                            sample.animation_rearm = true;
                        }
                        sample.total = frame_start.elapsed();
                        state.ebb.watch.frame(true);
                        state
                            .render
                            .motion
                            .native_render_stats
                            .entry(output.clone())
                            .or_default()
                            .record(sample);
                        let fifo_queued = state.queue_fifo_frame(output, &render_states);
                        return (surface.dirty || fifo_queued)
                            .then(|| output_refresh_period(output));
                    }
                    super::async_flip::AsyncFlipOutcome::Submitted {
                        cursor_plane,
                        render_states,
                    } => {
                        state.queue_fifo_frame(output, &render_states);
                        sample.queue = Some(queue_start.elapsed());
                        sample.submitted = true;
                        sample.primary_scanout = true;
                        sample.cursor_plane = cursor_plane;
                        sample.async_flip = true;
                        sample.fullscreen = Some(super::perf::ScanoutBlocker::Clear);
                        surface.pending = true;
                        surface.empty_frame_retry_pending = None;
                        if let Some((render, scanout)) = &surface.dmabuf_feedback {
                            state.send_native_dmabuf_feedback(
                                output,
                                &render_states,
                                render,
                                scanout,
                                placements,
                            );
                        }
                        state.send_layer_frames(output, state.start_time.elapsed(), &render_states);
                        state.send_window_frames(output, state.start_time.elapsed(), placements);
                        state.has_active_animation();
                        if state.output_has_active_animation(output, placements) {
                            surface.dirty = true;
                            sample.animation_rearm = true;
                        }
                        sample.total = frame_start.elapsed();
                        state.ebb.watch.frame(false);
                        state
                            .render
                            .motion
                            .native_render_stats
                            .entry(output.clone())
                            .or_default()
                            .record(sample);
                        return None;
                    }
                    super::async_flip::AsyncFlipOutcome::Rejected => {
                        sample.async_flip_failed = true;
                        None
                    }
                    super::async_flip::AsyncFlipOutcome::NotEligible(reason) => Some(reason),
                }
            }
            _ => Some(AsyncExitReason::Other),
        };
    }

    surface.async_state.prepare_for_compositor_frame();

    let render_result = surface.compositor.render_frame::<_, OutputRenderElements>(
        renderer,
        &elements,
        [0.05, 0.05, 0.05, 1.0],
        FrameFlags::ALLOW_PRIMARY_PLANE_SCANOUT_ANY
            | if state.config.hardware_cursor {
                FrameFlags::ALLOW_CURSOR_PLANE_SCANOUT
            } else {
                FrameFlags::empty()
            },
    );
    sample.render = render_start.elapsed();

    // Report-only: on frames with a fullscreen window, note what would keep
    // its surface off the primary plane (see `tidectl perf`).
    let cursor_on_plane = render_result
        .as_ref()
        .ok()
        .and_then(|frame| frame.cursor_element)
        .map(Element::id);
    sample.fullscreen = fullscreen_surface
        .as_ref()
        .zip(output_phys)
        .map(|(fs_surface, phys)| {
            super::perf::scanout_blocker(
                &elements,
                &smithay::backend::renderer::element::Id::from_wayland_resource(fs_surface),
                phys,
                output_scale_f64,
                cursor_on_plane,
            )
        });
    if let Some(super::perf::ScanoutBlocker::ElementAbove(index)) = sample.fullscreen {
        sample.fullscreen_above = Some(scanout_blocker_label(state, output, &elements[index]));
    }

    let empty_frame_retry = match render_result {
        Ok(mut render_result) => {
            sample.primary_scanout = !matches!(
                render_result.primary_element,
                PrimaryPlaneElement::Swapchain(_)
            );
            sample.cursor_plane = render_result.cursor_element.is_some();
            let pending_arm = if tearing_requested
                && sample.primary_scanout
                && sample.fullscreen == Some(super::perf::ScanoutBlocker::Clear)
                && render_result.overlay_elements.is_empty()
            {
                fullscreen_surface.as_ref().and_then(|fs_surface| {
                    let cursor_snap = cursor_snapshot.as_ref()?;
                    let cursor_plane_matches = matches!(
                        cursor_snap,
                        super::async_flip::ArmedCursor::HardwarePlane { .. }
                    ) == render_result.cursor_element.is_some();
                    if !cursor_plane_matches {
                        return None;
                    }
                    let target_id =
                        smithay::backend::renderer::element::Id::from_wayland_resource(fs_surface);
                    let element = elements.iter().find(|elem| elem.id() == &target_id)?;
                    surface.async_state.build_armed_scanout(
                        surface.compositor.surface(),
                        element,
                        fs_surface,
                        output_scale_f64,
                        cursor_snap.clone(),
                    )
                })
            } else {
                None
            };
            for element in render_result.states.states.values() {
                use smithay::backend::renderer::element::{
                    RenderElementPresentationState::Rendering, RenderingReason,
                };
                match element.presentation_state {
                    Rendering {
                        reason: Some(RenderingReason::FormatUnsupported),
                    } => sample.scanout_format_unsupported = true,
                    Rendering {
                        reason: Some(RenderingReason::ScanoutFailed),
                    } => sample.scanout_test_failed = true,
                    _ => {}
                }
            }
            sample.needs_sync = render_result.needs_sync();
            sample.empty = render_result.is_empty;
            if let PrimaryPlaneElement::Swapchain(ref element) = render_result.primary_element {
                sample.fence_present = element.sync.contains_fence();
                sample.fence_exportable = element.sync.is_exportable();
            }
            super::presentation::report_surface_identities(&elements, &mut render_result.states);
            // KMS can consume the renderer's fence directly on the normal
            // path. If Smithay says it cannot, wait for the swapchain image
            // here before handing it to KMS. Niri, DriftWM and Smithay's own
            // DrmOutputManager all follow this contract.
            if render_result.needs_sync() {
                if let PrimaryPlaneElement::Swapchain(ref element) = render_result.primary_element {
                    // `Fence::wait` blocks on `eglClientWaitSyncKHR` with an
                    // infinite timeout; per that call's own spec (see
                    // Smithay's safety comment on `EGLFence::client_wait`),
                    // the only error it can return is an invalid sync
                    // object, not a transient interruption despite the
                    // error type's name -- retrying forever, as this used
                    // to, would hang the only event-loop thread on a single
                    // bad fence permanently, the same class of freeze the
                    // 0.15.1 `TileMoveGrab` deadlock caused. One attempt,
                    // then present whatever the swapchain already has
                    // rather than never presenting again.
                    let wait_start = Instant::now();
                    if let Err(e) = element.sync.wait() {
                        tracing::error!(%e, "GPU fence wait failed (non-retryable); presenting without waiting");
                    }
                    if sample.fence_present {
                        sample.fence_wait = Some(wait_start.elapsed());
                    }
                }
            }

            // wp_presentation feedback travels as the frame's user data so
            // the VBlank handler can present it with the flip's timing. If
            // `queue_frame` fails (including EmptyFrame) the value is
            // dropped, which discards the callbacks -- the correct answer
            // for content that never reached the display.
            let feedback = state.take_presentation_feedback(output, &render_result.states, &scene);
            if let Some(default) = &state.native_dmabuf_feedback {
                if surface
                    .dmabuf_feedback
                    .as_ref()
                    .is_none_or(|(render, _)| render != &default.render)
                {
                    // Limit the primary-plane tranche to formats we can also
                    // import, so a rejected plane still has a render fallback.
                    let (primary, formats) = &default.formats[0];
                    let plane_formats = &surface.compositor.surface().plane_info().formats;
                    let scanout_formats: Vec<_> =
                        plane_formats.intersection(formats).copied().collect();
                    let mut builder = DmabufFeedbackBuilder::new(primary.dev_id(), formats.clone());
                    if let Ok(device) = surface.compositor.surface().device_fd().dev_id() {
                        builder = builder.add_preference_tranche(
                            device,
                            TrancheFlags::Scanout,
                            scanout_formats,
                            4..=6,
                        );
                    }
                    for (node, formats) in default.formats.iter().skip(1) {
                        builder = builder.add_preference_tranche(
                            node.dev_id(),
                            TrancheFlags::empty(),
                            formats.clone(),
                            4..=6,
                        );
                    }
                    match builder.build() {
                        Ok(scanout) => {
                            surface.dmabuf_feedback = Some((default.render.clone(), scanout))
                        }
                        Err(error) => {
                            tracing::warn!(%error, "Failed to build output DMA-BUF feedback")
                        }
                    }
                }
                if let Some((render, scanout)) = &surface.dmabuf_feedback {
                    state.send_native_dmabuf_feedback(
                        output,
                        &render_result.states,
                        render,
                        scanout,
                        placements,
                    );
                }
            }

            let queue_start = Instant::now();
            let retry = match surface.compositor.queue_frame(Some(feedback)) {
                Ok(()) => {
                    state.queue_fifo_frame(output, &render_result.states);
                    surface.async_state.note_sync_scanout_queued(pending_arm);
                    surface.vrr_commit.frame_queued();
                    sample.submitted = true;
                    surface.pending = true;
                    // A previously armed timer may still fire, but it will
                    // observe this flag and become a no-op.
                    surface.empty_frame_retry_pending = None;
                    // Only counts once the locked frame actually queued --
                    // see `mark_output_locked_frame`'s doc comment. No-op
                    // while unlocked or already `Locked`.
                    state.mark_output_locked_frame(output);
                    None
                }
                Err(FrameError::EmptyFrame) => {
                    state.queue_fifo_frame(output, &render_result.states);
                    surface.async_state.clear_pending_arm();
                    sample.empty = true;
                    // `DrmCompositor` saw nothing to change, but KMS may still
                    // show a client buffer or cursor position the async path
                    // set. Reset it so the retry commits every plane. This is
                    // the only async exit that needs `reset_state`, which
                    // leaks a mode blob on this Smithay revision.
                    // A VRR change with nothing else to draw needs the same
                    // full commit, or KMS keeps the old setting until damage.
                    let diverged = surface.async_state.take_compositor_divergence();
                    if diverged || surface.vrr_commit.needs_forced_commit() {
                        if let Err(e) = surface.compositor.reset_state() {
                            tracing::warn!(%e, "Failed to reset DRM compositor state after async flip");
                        }
                        surface.dirty = true;
                    }
                    Some(output_refresh_period(output))
                }
                Err(e) => {
                    surface.async_state.clear_pending_arm();
                    sample.failed = true;
                    tracing::warn!(%e, "Failed to queue DRM frame");
                    surface.dirty = true;
                    None
                }
            };
            sample.queue = Some(queue_start.elapsed());
            if !locked {
                state.send_layer_frames(output, state.start_time.elapsed(), &render_result.states);
            }
            retry
        }
        Err(e) => {
            sample.failed = true;
            tracing::warn!(%e, "Failed to render DRM frame");
            surface.dirty = true;
            None
        }
    };

    // Locked windows/layers aren't rendered above, so telling them a frame
    // was presented would just burn client CPU redrawing content nobody
    // sees; the lock surface gets its own frame callback instead.
    if locked {
        state.send_lock_frames(output, state.start_time.elapsed());
        state.send_dnd_icon_frames(output, state.start_time.elapsed());
    } else {
        state.send_window_frames(output, state.start_time.elapsed(), placements);
    }

    // Keep this CRTC's animation chain local to its own VBlank cadence. A
    // successful queue leaves `pending` set until that VBlank; an empty
    // frame uses the mode-derived retry timer. Going through the global
    // redraw eventfd here would immediately retry an EmptyFrame and turn an
    // otherwise damage-free animation gate into a busy loop.
    state.has_active_animation();
    if state.output_has_active_animation(output, placements) {
        surface.dirty = true;
        sample.animation_rearm = true;
    }

    // A failed frame leaves no VBlank and no retry timer; retry it on the
    // estimated-VBlank timer instead of waiting for another wake.
    let empty_frame_retry = if sample.failed {
        surface.failed_frames = surface.failed_frames.saturating_add(1);
        Some(animation_pacing::failed_frame_retry(
            output_refresh_period(output),
            surface.failed_frames,
        ))
    } else {
        surface.failed_frames = 0;
        empty_frame_retry
    };

    sample.total = frame_start.elapsed();
    state.ebb.watch.frame(sample.empty);
    state
        .render
        .motion
        .native_render_stats
        .entry(output.clone())
        .or_default()
        .record(sample);
    empty_frame_retry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_retry_period_comes_from_the_live_mode() {
        let output = Output::new(
            "test".to_string(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "test".to_string(),
                model: "test".to_string(),
                serial_number: "test".to_string(),
            },
        );
        for refresh in [59_940, 60_000, 119_880, 165_000] {
            output.change_current_state(
                Some(Mode {
                    // Deliberately arbitrary: scheduling must not depend on a
                    // familiar monitor resolution.
                    size: (37, 23).into(),
                    refresh,
                }),
                None,
                None,
                None,
            );

            assert_eq!(
                output_refresh_period(&output),
                Duration::from_nanos(1_000_000_000_000 / refresh as u64)
            );
        }
        for invalid in [0, -1] {
            output.change_current_state(
                Some(Mode {
                    size: (37, 23).into(),
                    refresh: invalid,
                }),
                None,
                None,
                None,
            );
            assert_eq!(live_output_refresh_period(&output), None);
        }
    }

    #[test]
    fn idle_estimated_vblank_does_not_render_another_empty_frame() {
        // Damage requested while the timer waited, or an animation left
        // running by the previous frame, renders once at the estimate.
        assert!(estimated_vblank_renders(true, false));
        // Nothing queued: the empty frame that armed the timer was the last
        // one until something requests a redraw.
        assert!(!estimated_vblank_renders(false, false));
        assert!(!estimated_vblank_renders(true, true));
        assert!(!estimated_vblank_renders(false, true));
    }

    #[test]
    fn estimated_vblank_wait_blocks_immediate_redraw() {
        assert!(surface_redraw_ready(true, false, false));
        assert!(!surface_redraw_ready(true, true, false));
        assert!(!surface_redraw_ready(true, false, true));
        assert!(!surface_redraw_ready(false, false, false));
    }
}
