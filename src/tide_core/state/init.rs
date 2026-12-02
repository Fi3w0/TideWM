use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    sync::Arc,
    time::{Duration, Instant},
};

use smithay::{
    desktop::PopupManager,
    input::{pointer::CursorImageStatus, Seat, SeatState},
    utils::{Clock, Monotonic},
    wayland::{
        compositor::{CompositorClientState, CompositorState},
        content_type::ContentTypeState,
        cursor_shape::CursorShapeManagerState,
        dmabuf::DmabufState,
        fixes::FixesState,
        foreign_toplevel_list::ForeignToplevelListState,
        fractional_scale::FractionalScaleManagerState,
        idle_inhibit::IdleInhibitManagerState,
        idle_notify::IdleNotifierState,
        image_capture_source::{
            ImageCaptureSourceState, OutputCaptureSourceState, ToplevelCaptureSourceState,
        },
        image_copy_capture::ImageCopyCaptureState,
        input_method::InputMethodManagerState,
        keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitState,
        output::OutputManagerState,
        pointer_constraints::PointerConstraintsState,
        pointer_gestures::PointerGesturesState,
        presentation::PresentationState,
        relative_pointer::RelativePointerManagerState,
        security_context::SecurityContextState,
        selection::{
            data_device::DataDeviceState,
            ext_data_control::DataControlState as ExtDataControlState,
            primary_selection::PrimarySelectionState, wlr_data_control::DataControlState,
        },
        session_lock::SessionLockManagerState,
        shell::{
            kde::decoration::KdeDecorationState,
            wlr_layer::WlrLayerShellState,
            xdg::{decoration::XdgDecorationState, dialog::XdgDialogState, XdgShellState},
        },
        shm::ShmState,
        single_pixel_buffer::SinglePixelBufferState,
        tablet_manager::TabletManagerState,
        text_input::TextInputManagerState,
        viewporter::ViewporterState,
        virtual_keyboard::VirtualKeyboardManagerState,
        virtual_pointer::VirtualPointerManagerState,
        xdg_activation::XdgActivationState,
        xdg_foreign::XdgForeignState,
        xdg_system_bell::XdgSystemBellState,
        xdg_toplevel_icon::XdgToplevelIconManager,
        xdg_toplevel_tag::XdgToplevelTagManager,
    },
};

use smithay::reexports::wayland_protocols::wp::tearing_control::v1::server::wp_tearing_control_manager_v1::WpTearingControlManagerV1;
use wayland_protocols_wlr::screencopy::v1::server::zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1;

use crate::{config::Config, layout::Layouts};

use super::{
    focus::InputState,
    ipc::IpcState,
    physics::FloatPhysicsState,
    render::{RenderGpuState, RenderMotionState, RenderState, RenderWindowsState},
    trusted_client,
    workspace::WorkspaceState,
    ClientState, KeyboardFocusTarget, SessionLock, SpatialState, Tide,
};

use smithay::{
    input::keyboard::{KeyboardHandle, XkbConfig},
    reexports::{
        calloop::{generic::Generic, EventLoop, Interest, Mode, PostAction},
        wayland_server::Display,
    },
    wayland::socket::ListeningSocketSource,
};

/// Turns Num Lock on from the first frame when `input { numlock = true }`.
/// Startup only, like niri; a config reload leaves the current state alone.
fn apply_startup_numlock(keyboard: &KeyboardHandle<Tide>, enabled: bool) {
    if !enabled {
        return;
    }
    let mut modifier_state = keyboard.modifier_state();
    modifier_state.num_lock = true;
    keyboard.set_modifier_state(modifier_state);
}

impl Tide {
    pub fn new(event_loop: &mut EventLoop<'static, Tide>, display: Display<Self>) -> Self {
        let start_time = std::time::Instant::now();
        let config_lua =
            crate::wave::new_lua().expect("creating the config Lua state must not fail");
        let tide = crate::wave::TideInfo {
            backend: "unknown", // main.rs sets backend_name after backend init
            gpu_vendor: crate::wave::detect_gpu_vendor(),
            ..Default::default()
        };
        let (config, startup_config_error, startup_config_warnings) =
            Config::load_with_error_in(&config_lua, &tide);
        // Copied out before `config` moves into the `Self { config, .. }`
        // field below, so `layout: ...` further down can still read it.
        let default_layout = config.default_layout;
        let master_orientation = config.master_orientation;
        let bsp_split_bias = config.bsp_split_bias;
        let workspace_algorithm_overrides = config.workspace_algorithm_overrides();
        let ui_theme = crate::ui_theme::UiTheme::from_config(&config);
        let ocean = if config.spatial_engine.ownership() == crate::config::SpatialOwnership::Ocean {
            crate::ocean::OceanSpace::from_config(&config.ocean)
        } else {
            crate::ocean::OceanSpace::default()
        };

        let dh = display.handle();

        let compositor_state = CompositorState::new::<Self>(&dh);
        crate::handlers::alpha_modifier::register(&dh);
        crate::handlers::commit_timing::register(&dh);
        crate::handlers::fifo::register(&dh);
        crate::handlers::pointer_warp::register(&dh);
        let fixes_state = FixesState::new::<Self>(&dh);
        let xdg_shell_state = XdgShellState::new::<Self>(&dh);
        let xdg_decoration_state = XdgDecorationState::new::<Self>(&dh);
        let kde_decoration_state = KdeDecorationState::new::<Self>(
            &dh,
            smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode::Server,
        );
        let layer_shell_state = WlrLayerShellState::new::<Self>(&dh);
        let shm_state = ShmState::new::<Self>(&dh, vec![]);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let pointer_constraints_state = PointerConstraintsState::new::<Self>(&dh);
        let relative_pointer_state = RelativePointerManagerState::new::<Self>(&dh);
        let mut seat_state = SeatState::new();
        let data_device_state = DataDeviceState::new::<Self>(&dh);
        let primary_selection_state = PrimarySelectionState::new::<Self>(&dh);
        let data_control_state =
            DataControlState::new::<Self, _>(&dh, Some(&primary_selection_state), trusted_client);
        let ext_data_control_state = ExtDataControlState::new::<Self, _>(
            &dh,
            Some(&primary_selection_state),
            trusted_client,
        );
        let session_lock_state = SessionLockManagerState::new::<Self, _>(&dh, trusted_client);
        let xdg_activation_state = XdgActivationState::new::<Self>(&dh);
        let xdg_foreign_state = XdgForeignState::new::<Self>(&dh);
        let xdg_dialog_state = XdgDialogState::new::<Self>(&dh);
        let mut xdg_toplevel_icon_manager = XdgToplevelIconManager::new::<Self>(&dh);
        // Advertise the sizes TideWM-owned consumers are most likely to use.
        // Clients remain free to submit other sizes as required by the
        // protocol; these are preferences, not limits.
        xdg_toplevel_icon_manager.replace_icon_sizes([32, 48, 64, 128]);
        let xdg_toplevel_tag_manager = XdgToplevelTagManager::new::<Self>(&dh);
        let single_pixel_buffer_state = SinglePixelBufferState::new::<Self>(&dh);
        let clock = Clock::<Monotonic>::new();
        let presentation_state = PresentationState::new::<Self>(&dh, clock.id() as u32);
        let fractional_scale_manager_state = FractionalScaleManagerState::new::<Self>(&dh);
        let foreign_toplevel_list_state =
            ForeignToplevelListState::new_with_filter::<Self>(&dh, trusted_client);
        // The older wlr-foreign-toplevel-management-v1 protocol (hand-rolled,
        // no Smithay module). See `handlers/wlr_foreign_toplevel.rs`.
        let wlr_foreign_toplevel_state =
            crate::handlers::wlr_foreign_toplevel::WlrForeignToplevelState::new(&dh);
        let wlr_output_management_state =
            crate::handlers::wlr_output_management::WlrOutputManagementState::new(&dh);
        let wlr_output_power_management_state =
            crate::handlers::wlr_output_power_management::WlrOutputPowerManagementState::new(&dh);
        let wlr_gamma_control_state =
            crate::handlers::wlr_gamma_control::WlrGammaControlState::new(&dh);
        let ext_workspace_state = crate::handlers::ext_workspace::ExtWorkspaceState::new(&dh);
        let keyboard_shortcuts_inhibit_state = KeyboardShortcutsInhibitState::new::<Self>(&dh);
        let pointer_gestures_state = PointerGesturesState::new::<Self>(&dh);
        let cursor_shape_manager_state = CursorShapeManagerState::new::<Self>(&dh);
        let text_input_manager_state = TextInputManagerState::new::<Self>(&dh);
        let input_method_manager_state =
            InputMethodManagerState::new::<Self, _>(&dh, trusted_client);
        let virtual_keyboard_manager_state =
            VirtualKeyboardManagerState::new::<Self, _>(&dh, trusted_client);
        let virtual_pointer_manager_state =
            VirtualPointerManagerState::new::<Self, _>(&dh, trusted_client);
        let xdg_system_bell_state = XdgSystemBellState::new::<Self>(&dh);
        let _security_context_state = SecurityContextState::new::<Self, _>(&dh, trusted_client);
        let popups = PopupManager::default();
        let viewporter_state = ViewporterState::new::<Self>(&dh);
        let tablet_manager_state = TabletManagerState::new::<Self>(&dh);
        let image_capture_source_state = ImageCaptureSourceState::new();
        let output_capture_source_state =
            OutputCaptureSourceState::new_with_filter::<Self, _>(&dh, trusted_client);
        let toplevel_capture_source_state =
            ToplevelCaptureSourceState::new_with_filter::<Self, _>(&dh, trusted_client);
        let image_copy_capture_state =
            ImageCopyCaptureState::new_with_filter::<Self, _>(&dh, trusted_client);
        let wlr_screencopy_global = dh.create_global::<Self, ZwlrScreencopyManagerV1, ()>(3, ());
        let tearing_control_global = dh.create_global::<Self, WpTearingControlManagerV1, ()>(1, ());
        let hyprland_toplevel_export_global = dh.create_global::<
            Self,
            crate::protocols::hyprland_toplevel_export::server::hyprland_toplevel_export_manager_v1::HyprlandToplevelExportManagerV1,
            (),
        >(2, ());

        // A seat is a group of keyboards, pointer and touch devices.
        // A seat typically has a pointer and maintains a keyboard focus and a pointer focus.
        let mut seat: Seat<Self> = seat_state.new_wl_seat(&dh, "winit");

        // Notify clients that we have a keyboard, for the sake of the example we assume that keyboard is always present.
        // You may want to track keyboard hot-plug in real compositor.
        //
        // A bad `xkb_layout`/`xkb_variant`/`xkb_options` in the user's
        // config must not take the whole compositor down with it -- fall
        // back to the default keymap (which always compiles) and log it,
        // rather than unwrapping a config-controlled `Result`.
        let keyboard = match seat.add_keyboard(
            config.input.xkb_config(),
            config.input.repeat_delay,
            config.input.repeat_rate,
        ) {
            Ok(keyboard) => keyboard,
            Err(_) => {
                tracing::error!(
                    layout = %config.input.xkb_layout,
                    variant = %config.input.xkb_variant,
                    options = ?config.input.xkb_options,
                    "Configured XKB keymap failed to compile, falling back to default layout"
                );
                seat.add_keyboard(
                    XkbConfig::default(),
                    config.input.repeat_delay,
                    config.input.repeat_rate,
                )
                .expect("default XKB keymap must always compile")
            }
        };
        apply_startup_numlock(&keyboard, config.input.numlock);

        // Notify clients that we have a pointer (mouse)
        // Here we assume that there is always pointer plugged in
        seat.add_pointer();

        // Advertise touch unconditionally too, matching pointer/keyboard
        // above and the same "just advertise it" precedent `PointerGesturesState`
        // already uses for a capability that may or may not have real
        // hardware behind it -- a client simply never gets touch events if
        // there's no touch panel, harmless either way.
        seat.add_touch();

        // A space represents a two-dimensional plane. Windows and Outputs can be mapped onto it.
        //
        // Windows get a position and stacking order through mapping.
        // Outputs become views of a part of the Space and can be rendered via Space::render_output.
        let space = crate::tide_core::window_space::WindowSpace::default();

        let socket_name = Self::init_wayland_listener(display, event_loop);

        // Get the loop signal, used to stop the event loop
        let loop_handle = event_loop.handle();
        let loop_signal = event_loop.get_signal();

        let idle_inhibit_manager_state = IdleInhibitManagerState::new::<Self>(&dh);
        let content_type_state = ContentTypeState::new::<Self>(&dh);
        let idle_notifier_state = IdleNotifierState::<Self>::new(&dh, loop_handle.clone());

        let (depth_wake, depth_source) =
            smithay::reexports::calloop::ping::make_ping().expect("creating depth artwork wakeup");
        loop_handle
            .insert_source(depth_source, |(), _, state: &mut Tide| {
                state.poll_depth_background();
            })
            .expect("registering depth artwork wakeup");

        Self {
            start_time,
            display_handle: dh,
            xwayland_satellite_pid: None,
            xwayland_display: None,
            x11_overlay: crate::x11_overlay::X11OverlayState::default(),
            x11_settings: crate::xwayland_settings::X11SettingsState::default(),
            backend_name: "unknown",
            input: InputState {
                window_focus: None,
                on_demand_layer_focus: None,
                keyboard_focus: KeyboardFocusTarget::None,
                focus_history: Vec::new(),
                focus_recent: Vec::new(),
                cycling_focus: false,
                popup_grab: None,
                active_mode: None,
                rescue_keybinds_active: false,
                helper_keys_down: HashSet::new(),
                keyboard_layout_state: None,
                virtual_keyboard_keymap: None,
                configured_keymap: None,
                minimap_trigger_down: false,
                compositor_gesture: None,
                suppressed_pointer_buttons: HashSet::new(),
                touch_slots: HashMap::new(),
                classic_tile_drag: None,
                floating_dragging: HashSet::new(),
                scroll_pointer_refresh_pending: false,
                last_pointer_motion: Instant::now(),
                cursor_idle_timer_armed: false,
                last_activity: Instant::now(),
                pointer_contents: None,
                cursor_status: CursorImageStatus::default_named(),
                dnd_icon: None,
                cursor_theme: None,
                known_input_devices: Vec::new(),
                touchpads_disabled: false,
                input_device_outputs: HashMap::new(),
                is_lid_closed: false,
                is_tablet_mode: false,
            },
            config_lua,
            ebb: crate::ebb::Ebb::default(),
            tide,
            handler_depth: 0,
            config_warnings: startup_config_warnings.clone(),

            spatial: SpatialState {
                engine: config.spatial_engine,
                workspaces: WorkspaceState {
                    layout: {
                        let mut layout = Layouts::default();
                        layout.set_default_algorithm(default_layout);
                        layout.set_master_orientation(master_orientation);
                        layout.set_split_bias(bsp_split_bias);
                        layout.set_workspace_algorithm_overrides(workspace_algorithm_overrides);
                        layout
                    },
                    floating_workspace: HashMap::new(),
                    pinned: HashSet::new(),
                    pseudo_tiled: HashSet::new(),
                    scratchpad_previous: HashMap::new(),
                    scratchpad_named: HashMap::new(),
                    workspace_previous: HashMap::new(),
                    workspace_step_output: None,
                    workspace_created_empty_fired: HashSet::new(),
                    output_pins: HashMap::new(),
                    classic_depth: crate::classic_depth::ClassicDepthDeck::default(),
                },
                ocean,
            },
            config,
            config_watcher: None,
            toast: None,
            config_error_overlay: startup_config_error
                .map(|message| {
                    crate::error_overlay::ConfigErrorOverlay::new(
                        message,
                        crate::error_overlay::OverlaySeverity::Error,
                        ui_theme,
                    )
                })
                .or_else(|| {
                    (!startup_config_warnings.is_empty()).then(|| {
                        crate::error_overlay::ConfigErrorOverlay::new(
                            startup_config_warnings.join("; "),
                            crate::error_overlay::OverlaySeverity::Warning,
                            ui_theme,
                        )
                    })
                }),
            builtin_wallpaper: crate::wallpaper::BuiltinWallpaper::build(),
            overview: None,
            minimap_peek: None,
            depth_deck_overlay: None,
            #[cfg(feature = "screencast")]
            screencast_picker: None,
            welcome_hint: None,
            last_config_event: Instant::now() - Duration::from_secs(1),
            config_reload_timer_armed: false,
            last_bell: None,

            ipc: IpcState {
                pick: None,
                subscribers: HashMap::new(),
                seen: None,
                flush_token: None,
                next_subscriber_id: 1,
            },

            space,
            render: RenderState {
                gpu: RenderGpuState {
                    water_glass_program: None,
                    frost_glass_program: None,
                    shadow_program: None,
                    rounded_surface_program: None,
                    border_program: None,
                    ripple_program: None,
                    workspace_transition_program: None,
                    depth_transition_program: None,
                    ocean_canvas_program: None,
                    caustics_program: crate::caustics::CausticsProgramCache::default(),
                    compass_program: None,
                    custom_shader_programs: Default::default(),
                    custom_shader_compile_budget: 0,
                    custom_shader_instances: HashMap::new(),
                    custom_shader_bypassed: HashSet::new(),
                    custom_shader_bypasses: 0,
                    backdrop_textures: HashMap::new(),
                    layer_alpha_masks: HashMap::new(),
                    layer_dim_buffers: HashMap::new(),
                    window_frame_snapshots: HashMap::new(),
                },
                windows: RenderWindowsState {
                    window_opacity: HashMap::new(),
                    window_glass_modes: HashMap::new(),
                    window_shader_assignments: HashMap::new(),
                    layer_shader_assignments: HashMap::new(),
                    glass_anim: HashMap::new(),
                    window_depths: HashMap::new(),
                    depth_last_tick: Instant::now(),
                    depth_captured: HashMap::new(),
                    depth_media: Default::default(),
                },
                presentation_visited: HashSet::new(),
                motion: RenderMotionState {
                    ripples: Vec::new(),
                    window_open_animations: HashMap::new(),
                    cascade_window_animations: HashMap::new(),
                    window_move_animations: HashMap::new(),
                    closing_window_animations: Vec::new(),
                    pending_workspace_transitions: HashMap::new(),
                    workspace_transitions: HashMap::new(),
                    workspace_glides: HashMap::new(),
                    depth_transitions: HashMap::new(),
                    swim_cameras: HashMap::new(),
                    workspace_scroll_cameras: HashMap::new(),
                    ocean_canvases: HashMap::new(),
                    caustics: HashMap::new(),
                    compasses: HashMap::new(),
                    depth_background: crate::depth_background::DepthBackground::new(depth_wake),
                    depth_background_timer: None,
                    depth_background_deadline: None,
                    snap_preview: None,
                    redraw_requests: crate::redraw::RedrawRequests::global(),
                    redraw_wakeup: None,
                    native_render_stats: HashMap::new(),
                    native_maintenance: Default::default(),
                },
            },
            physics: FloatPhysicsState {
                window_viscosity: HashMap::new(),
                window_sway: HashMap::new(),
                window_float_physics: HashMap::new(),
                window_float_ambient: HashMap::new(),
                window_float_bodies: HashMap::new(),
                float_physics_accum: 0.0,
                float_physics_last_tick: Instant::now(),
                float_physics_wave_clock: Instant::now(),
                window_currents: HashMap::new(),
                window_buoyancy: HashMap::new(),
                buoyancy_dirty: true,
                buoyancy_camera_revision: 0,
                buoyancy_camera_was_moving: false,
                buoyancy_visible_on: HashMap::new(),
            },
            loop_handle,
            loop_signal,
            socket_name,

            compositor_state,
            commit_timing: Default::default(),
            fifo: Default::default(),
            fixes_state,
            drm_syncobj_state: None,
            dmabuf_blocker_sources: HashMap::new(),
            dmabuf_blocker_source_count: 0,
            xdg_shell_state,
            xdg_decoration_state,
            kde_decoration_state,
            layer_shell_state,
            shm_state,
            output_manager_state,
            pointer_constraints_state,
            relative_pointer_state,
            seat_state,
            data_device_state,
            primary_selection_state,
            data_control_state,
            ext_data_control_state,
            session_lock_state,
            session_lock: SessionLock::Unlocked,
            session_lock_client: None,
            lock_surfaces: HashMap::new(),
            locked_outputs: HashSet::new(),
            lock_blank: HashMap::new(),
            xdg_activation_state,
            xdg_foreign_state,
            xdg_dialog_state,
            xdg_toplevel_icon_manager,
            xdg_toplevel_tag_manager,
            single_pixel_buffer_state,
            presentation_state,
            clock,
            fractional_scale_manager_state,
            foreign_toplevel_list_state,
            foreign_toplevels: HashMap::new(),
            foreign_toplevel_numeric_ids: HashMap::new(),
            next_foreign_toplevel_numeric_id: 1,
            wlr_foreign_toplevel_state: Some(wlr_foreign_toplevel_state),
            ext_workspace_state,
            wlr_output_management_state,
            output_heads: Default::default(),
            wlr_output_power_management_state,
            set_output_power: None,
            wlr_gamma_control_state,
            gamma_size: None,
            set_gamma: None,
            wlr_foreign_toplevels: HashMap::new(),
            keyboard_shortcuts_inhibit_state,
            pointer_gestures_state,
            cursor_shape_manager_state,
            text_input_manager_state,
            input_method_manager_state,
            virtual_keyboard_manager_state,
            virtual_pointer_manager_state,
            xdg_system_bell_state,
            popups,
            unmapped_popup_surfaces: HashSet::new(),
            unmapped_toplevels: HashMap::new(),
            unmapped_layer_surfaces: HashSet::new(),
            viewporter_state,
            tablet_manager_state,
            image_capture_source_state,
            output_capture_source_state,
            toplevel_capture_source_state,
            image_copy_capture_state,
            wlr_screencopy_global,
            hyprland_toplevel_export_global,
            tearing_control_global,
            capture_sessions: Vec::new(),
            virtual_outputs: HashMap::new(),
            tab_style_generation: 0,
            pending_captures: Vec::new(),
            idle_inhibit_manager_state,
            content_type_state,
            idle_notifier_state,
            idle_inhibitors: HashMap::new(),
            seat,

            dmabuf_state: DmabufState::new(),
            native_dmabuf_feedback: None,
            dmabuf_global: None,
            udev_gpu: None,
            session: None,
            fullscreen: HashMap::new(),
            windowed_fullscreen: HashSet::new(),
            pending_fullscreen: HashMap::new(),
            maximized: HashMap::new(),
            swallowed: HashMap::new(),
            lifecycle_flutter: HashMap::new(),
            expected_tiled_size: HashMap::new(),
            tiled_size_refusals: HashMap::new(),
            flutter_floated: HashSet::new(),
            initial_toplevel_identity: HashMap::new(),
            remembered_floating_sizes: HashMap::new(),
            urgent: HashSet::new(),
            urgent_pulse_last: HashMap::new(),
            urgent_pulse_tick: Instant::now(),
            window_tags: HashMap::new(),
            groups: Vec::new(),
            next_ui_node_id: 1_000,
            #[cfg(feature = "screencast")]
            screencast: None,
            #[cfg(feature = "accessibility")]
            accessibility: None,
            #[cfg(feature = "accessibility")]
            accessibility_sync_timer_armed: false,
        }
    }

    fn init_wayland_listener(display: Display<Tide>, event_loop: &mut EventLoop<Tide>) -> OsString {
        // Creates a new listening socket, automatically choosing the next available `wayland` socket name.
        let listening_socket = ListeningSocketSource::new_auto().unwrap();

        // Get the name of the listening socket.
        // Clients will connect to this socket.
        let socket_name = listening_socket.socket_name().to_os_string();

        let loop_handle = event_loop.handle();

        let (disconnect_sender, disconnect_source) =
            smithay::reexports::calloop::channel::channel();
        loop_handle
            .insert_source(disconnect_source, |event, _, state: &mut Tide| {
                if let smithay::reexports::calloop::channel::Event::Msg(client_id) = event {
                    state.handle_client_disconnect(client_id);
                }
            })
            .expect("Failed to init the client-disconnect event source.");

        let sender_for_clients = disconnect_sender.clone();
        loop_handle
            .insert_source(listening_socket, move |client_stream, _, state| {
                // Inside the callback, you should insert the client into the display.
                //
                // You may also associate some data with the client when inserting the client.
                if let Err(err) = state.display_handle.insert_client(
                    client_stream,
                    Arc::new(ClientState {
                        compositor_state: CompositorClientState::default(),
                        security_context: None,
                        disconnect_sender: Some(sender_for_clients.clone()),
                    }),
                ) {
                    tracing::warn!(%err, "Failed to register incoming Wayland client");
                }
            })
            .expect("Failed to init the wayland event source.");

        // You also need to add the display itself to the event loop, so that client events will be processed by wayland-server.
        loop_handle
            .insert_source(
                Generic::new(display, Interest::READ, Mode::Level),
                |_, display, state| {
                    // Safety: we don't drop the display
                    if let Err(err) = unsafe { display.get_mut().dispatch_clients(state) } {
                        tracing::error!(%err, "Wayland display dispatch failed; stopping cleanly");
                        state.loop_signal.stop();
                        return Ok(PostAction::Remove);
                    }
                    Ok(PostAction::Continue)
                },
            )
            .unwrap();

        socket_name
    }
}
