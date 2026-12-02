use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    desktop::{
        find_popup_root_surface, get_popup_toplevel_coords, layer_map_for_output,
        PopupKeyboardGrab, PopupKind, PopupManager, PopupPointerGrab, PopupUngrabStrategy, Window,
        WindowSurfaceType,
    },
    input::{
        pointer::{Focus, GrabStartData as PointerGrabStartData},
        Seat,
    },
    output::Output,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{
            protocol::{wl_output, wl_seat, wl_surface::WlSurface},
            Resource,
        },
    },
    utils::{Rectangle, Serial, Size, SERIAL_COUNTER},
    wayland::shell::xdg::{
        dialog::ToplevelDialogHint, PopupSurface, PositionerState, ToplevelSurface,
        XdgShellHandler, XdgShellState,
    },
};

use crate::{
    grabs::{resize_grab, GrabCompletion, MoveSurfaceGrab, ResizeSurfaceGrab},
    state::{
        clamp_rect_visible, FullscreenEntry, LifecycleFlutter, MaximizedEntry, PopupGrabState,
        SessionLock,
    },
    Tide,
};

impl XdgShellHandler for Tide {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let window = Window::new_wayland_window(surface);
        let wl_surface = window.toplevel().unwrap().wl_surface().clone();

        // Creating an xdg_toplevel role does not map a window. The client
        // first performs an empty commit, receives and acknowledges an
        // initial configure, and only becomes mapped once it commits a
        // non-null buffer. Niri follows the same explicit lifecycle; doing
        // layout/focus work here made empty roles visible to WM policy and
        // made a later null-buffer unmap indistinguishable from a hidden
        // workspace.
        self.unmapped_toplevels.insert(wl_surface, window);
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        let preferred_output = self.preferred_output_for_toplevel(surface.wl_surface());

        // Many clients destroy the xdg role directly without first
        // committing a null buffer. The last-frame snapshot is independent
        // of the live role, so this path can animate exactly like unmap.
        self.start_window_close_animation(surface.wl_surface());
        self.restore_swallowed(surface.wl_surface());
        self.pending_fullscreen.remove(surface.wl_surface());
        self.unmapped_toplevels.remove(surface.wl_surface());
        self.detach_mapped_toplevel(surface.wl_surface());
        self.initial_toplevel_identity.remove(surface.wl_surface());
        self.forget_toplevel_flutter(surface.wl_surface());
        self.forget_window_focus(surface.wl_surface());
        self.retile();
        self.repair_keyboard_focus(preferred_output.as_deref(), SERIAL_COUNTER.next_serial());
        #[cfg(feature = "screencast")]
        self.refresh_screencast_windows();
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        self.handle_toplevel_identity_changed(surface.wl_surface(), ToplevelIdentityChange::AppId);
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        self.handle_toplevel_identity_changed(surface.wl_surface(), ToplevelIdentityChange::Title);
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        self.unconstrain_popup(&surface);
        self.unmapped_popup_surfaces
            .insert(surface.wl_surface().clone());
        if let Err(err) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            tracing::warn!(?err, "Failed to track xdg popup");
        }
    }

    fn popup_destroyed(&mut self, surface: PopupSurface) {
        self.unmapped_popup_surfaces.remove(surface.wl_surface());
        // The popup pixels are part of its root Window/LayerSurface render
        // element. Removing the role does not otherwise dirty that output.
        self.request_redraw();
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            let geometry = positioner.get_geometry();
            state.geometry = geometry;
            state.positioner = positioner;
        });
        self.unconstrain_popup(&surface);
        surface.send_repositioned(token);
    }

    fn move_request(&mut self, surface: ToplevelSurface, seat: wl_seat::WlSeat, serial: Serial) {
        // Every window is tiled for now (no floating support yet), so a free
        // drag would just be overwritten by the next retile. Revisit once
        // floating windows exist: this check will then only block tiled ones.
        if self
            .spatial
            .workspaces
            .layout
            .contains(surface.wl_surface())
            || self.spatial.ocean.is_tiled(surface.wl_surface())
            || self.fullscreen.contains_key(surface.wl_surface())
            || self.maximized.contains_key(surface.wl_surface())
        {
            return;
        }

        let Some(seat) = Seat::from_resource(&seat) else {
            return;
        };
        if seat != self.seat {
            return;
        }

        let wl_surface = surface.wl_surface();

        if let Some(start_data) = check_grab(&seat, wl_surface, serial) {
            let pointer = seat.get_pointer().unwrap();

            // The grab is correctly scoped to this surface, but it may
            // legitimately no longer be mapped (floated-and-hidden on
            // another workspace, or destroyed, between the click and this
            // request) -- bail instead of panicking.
            let Some(window) = self
                .space
                .elements()
                .find(|w| w.toplevel().unwrap().wl_surface() == wl_surface)
                .cloned()
            else {
                return;
            };
            let Some(initial_window_location) = self.space.element_location(&window) else {
                return;
            };

            let last_location = start_data.location;
            let view_scale = self
                .output_for_point(start_data.location)
                .map(|output| self.spatial.ocean.camera(&output.name()).zoom)
                .unwrap_or(1.0);
            let grab = MoveSurfaceGrab {
                start_data,
                window,
                initial_window_location,
                view_scale,
                smart_attach_ocean: self.spatial.engine.ownership()
                    == crate::config::SpatialOwnership::Ocean
                    && self.config.ocean.smart_tiling,
                last_location,
                completion: GrabCompletion::default(),
            };

            pointer.set_grab(self, grab, serial, Focus::Clear);
        }
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        // See move_request: tiled windows don't free-resize yet.
        if self
            .spatial
            .workspaces
            .layout
            .contains(surface.wl_surface())
            || self.spatial.ocean.is_tiled(surface.wl_surface())
            || self.fullscreen.contains_key(surface.wl_surface())
            || self.maximized.contains_key(surface.wl_surface())
        {
            return;
        }

        let Some(seat) = Seat::from_resource(&seat) else {
            return;
        };
        if seat != self.seat {
            return;
        }

        let wl_surface = surface.wl_surface();

        if let Some(start_data) = check_grab(&seat, wl_surface, serial) {
            let pointer = seat.get_pointer().unwrap();

            // See move_request: the grab can outlive the surface being mapped.
            let Some(window) = self
                .space
                .elements()
                .find(|w| w.toplevel().unwrap().wl_surface() == wl_surface)
                .cloned()
            else {
                return;
            };
            let Some(initial_window_location) = self.space.element_location(&window) else {
                return;
            };
            let initial_window_size = window.geometry().size;

            surface.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Resizing);
            });

            surface.send_pending_configure();

            let view_scale = self
                .output_for_point(start_data.location)
                .map(|output| self.spatial.ocean.camera(&output.name()).zoom)
                .unwrap_or(1.0);
            let grab = ResizeSurfaceGrab::start(
                start_data,
                window,
                edges.into(),
                Rectangle::new(initial_window_location, initial_window_size),
                view_scale,
            );

            pointer.set_grab(self, grab, serial, Focus::Clear);
        }
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        wl_output: Option<wl_output::WlOutput>,
    ) {
        let wl_surface = surface.wl_surface().clone();
        let before = self.sizing_state(&wl_surface);
        self.do_fullscreen_request(surface, wl_output);
        self.refresh_wlr_toplevel_state(&wl_surface);
        self.emit_sizing_change(&wl_surface, before);
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        let wl_surface = surface.wl_surface().clone();
        let before = self.sizing_state(&wl_surface);
        self.do_unfullscreen(&surface);
        self.emit_sizing_change(&wl_surface, before);
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        let wl_surface = surface.wl_surface().clone();
        let before = self.sizing_state(&wl_surface);
        self.do_maximize_request(surface);
        self.refresh_wlr_toplevel_state(&wl_surface);
        self.emit_sizing_change(&wl_surface, before);
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        let wl_surface = surface.wl_surface().clone();
        let before = self.sizing_state(&wl_surface);
        self.do_unmaximize_request(surface);
        self.refresh_wlr_toplevel_state(&wl_surface);
        self.emit_sizing_change(&wl_surface, before);
    }

    fn grab(&mut self, surface: PopupSurface, _seat: wl_seat::WlSeat, serial: Serial) {
        let popup = PopupKind::Xdg(surface);
        let Ok(root) = find_popup_root_surface(&popup) else {
            tracing::debug!("Ignoring popup grab without a live root surface");
            return;
        };

        if !matches!(self.session_lock, SessionLock::Unlocked) {
            tracing::debug!("Dismissing popup grab while the session is locked");
            let _ = PopupManager::dismiss_popup(&root, &popup);
            return;
        }

        let Some(has_keyboard_grab) = self.popup_grab_policy(&root) else {
            tracing::debug!("Dismissing popup grab whose root does not own focus");
            let _ = PopupManager::dismiss_popup(&root, &popup);
            return;
        };

        let mut grab = match self
            .popups
            .grab_popup(root.clone(), popup, &self.seat, serial)
        {
            Ok(grab) => grab,
            Err(err) => {
                tracing::debug!(?err, "Ignoring invalid popup grab");
                return;
            }
        };

        let keyboard = self.seat.get_keyboard().unwrap();
        let pointer = self.seat.get_pointer().unwrap();
        let keyboard_mismatch = has_keyboard_grab
            && keyboard.is_grabbed()
            && !(keyboard.has_grab(serial)
                || grab
                    .previous_serial()
                    .is_some_and(|previous| keyboard.has_grab(previous)));
        let pointer_mismatch = pointer.is_grabbed()
            && !(pointer.has_grab(serial)
                || grab
                    .previous_serial()
                    .is_some_and(|previous| pointer.has_grab(previous)));
        if keyboard_mismatch || pointer_mismatch {
            tracing::debug!("Dismissing popup grab that conflicts with an unrelated grab");
            grab.ungrab(PopupUngrabStrategy::All);
            return;
        }

        if has_keyboard_grab {
            keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        }
        pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
        self.input.popup_grab = Some(PopupGrabState {
            root,
            grab,
            has_keyboard_grab,
        });
        // Keep logical focus/activation on the root while immediately moving
        // real wl_keyboard focus to the topmost popup, as Smithay's Anvil
        // example does. Waiting for the first key event leaves menus briefly
        // focused on their parent.
        self.reconcile_keyboard_focus(serial);
    }
}

impl Tide {
    /// At most one fullscreen window per output: pre-empt any existing one on
    /// `output`, telling it (not just our own bookkeeping) that it is no
    /// longer fullscreen.
    fn preempt_fullscreen_owner(&mut self, wl_surface: &WlSurface, output: &Output) {
        let existing = self
            .fullscreen
            .iter()
            .find(|(candidate, entry)| *candidate != wl_surface && entry.output == output.name())
            .map(|(surface, _)| surface.clone());
        if let Some(existing_surface) = existing {
            let existing_toplevel = self
                .toplevel_window(&existing_surface)
                .as_ref()
                .and_then(|w| w.toplevel().cloned());
            match existing_toplevel {
                Some(existing_toplevel) => self.do_unfullscreen(&existing_toplevel),
                // The window is between states (its toplevel couldn't be
                // resolved right now) and do_unfullscreen never ran, so its
                // FullscreenEntry would otherwise survive untouched --
                // leaving two entries claiming the same output once the
                // insert adds this window's own, violating "at most one
                // fullscreen per output" (checked by assert_state_invariants
                // in debug builds, silently violated in release). Drop the
                // stale bookkeeping directly since there's no live toplevel
                // left to send an unfullscreen configure to anyway.
                None => {
                    self.fullscreen.remove(&existing_surface);
                }
            }
        }
    }

    fn do_fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        wl_output: Option<wl_output::WlOutput>,
    ) {
        let wl_surface = surface.wl_surface().clone();
        let Some(window) = self.toplevel_window(&wl_surface) else {
            Self::send_forced_configure(&surface);
            return;
        };
        resize_grab::cancel(&wl_surface);
        surface.with_pending_state(|state| {
            state.states.unset(xdg_toplevel::State::Resizing);
        });

        let pre_map = self.unmapped_toplevels.contains_key(&wl_surface);
        let requested_output = wl_output.as_ref().and_then(Output::from_resource);
        // A mapped window's Layouts/FloatingTag ownership is authoritative.
        // Merely changing FullscreenEntry to a different client-hinted output
        // left the window owned by A but sized for B. Explicit monitor actions
        // perform that ownership transaction; this client hint is honored only
        // before first map, as permitted by xdg-shell.
        let owned_output = self
            .preferred_output_for_toplevel(&wl_surface)
            .and_then(|name| self.output_by_name(&name));
        let output = if pre_map {
            requested_output.or_else(|| self.primary_output())
        } else {
            if requested_output
                .as_ref()
                .is_some_and(|requested| owned_output.as_ref() != Some(requested))
            {
                tracing::debug!(
                    "Ignoring fullscreen output hint for a mapped window on another output"
                );
            }
            owned_output
                .or(requested_output)
                .or_else(|| self.primary_output())
        };
        let Some(output) = output else {
            Self::send_forced_configure(&surface);
            return;
        };

        // Toolkits may reassert fullscreen on focus changes. Re-sending the
        // target state is required, but exiting and re-entering here would
        // recapture the fullscreen viewport as the windowed restore geometry.
        if self
            .fullscreen
            .get(&wl_surface)
            .is_some_and(|entry| entry.output == output.name())
        {
            let Some(output_geo) = self.space.output_geometry(&output) else {
                Self::send_forced_configure(&surface);
                return;
            };
            surface.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Fullscreen);
                state.states.unset(xdg_toplevel::State::Maximized);
                state.states.unset(xdg_toplevel::State::Resizing);
                state.size = Some(output_geo.size);
            });
            Self::send_forced_configure(&surface);
            self.retile();
            return;
        }

        // Validate that the output is still mapped before changing the
        // existing fullscreen owner. A stale wl_output hint must not evict a
        // valid fullscreen window and then abort for missing geometry.
        let Some(output_geo) = self.space.output_geometry(&output) else {
            Self::send_forced_configure(&surface);
            return;
        };

        // Before first map, record fullscreen intent and configure the
        // unmapped surface without evicting any live fullscreen owner or
        // entering `self.fullscreen`; `map_toplevel` promotes it on map.
        if pre_map {
            self.pending_fullscreen.insert(wl_surface, output.name());
            surface.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Fullscreen);
                state.states.unset(xdg_toplevel::State::Maximized);
                state.states.unset(xdg_toplevel::State::Resizing);
                state.size = Some(output_geo.size);
            });
            Self::send_forced_configure(&surface);
            return;
        }

        // Real fullscreen takes over from windowed (fake) fullscreen: the
        // protocol state is already set, so the path below only adds the
        // entry and sizing. Leaving real fullscreen later returns to the
        // normal tile or float, never back into windowed mode. Dropped only
        // here, after every early return above, so a request that bails out
        // leaves membership and the protocol state in step.
        self.windowed_fullscreen.remove(&wl_surface);
        self.preempt_fullscreen_owner(&wl_surface, &output);

        // Only a floating window needs its rect remembered -- a tiled one
        // never leaves its `Layouts` slot (see `Tide::retile`), so it
        // has somewhere to fall back to for free.
        let (previous_restore_rect, previous_was_pinned) = self
            .fullscreen
            .remove(&wl_surface)
            .map(|entry| (entry.restore_rect, entry.was_pinned))
            .unwrap_or((None, false));
        let restore_rect = previous_restore_rect
            .or_else(|| {
                self.maximized
                    .get(&wl_surface)
                    .map(|entry| entry.restore_rect)
            })
            .or_else(|| {
                if !self.unmapped_toplevels.contains_key(&wl_surface)
                    && !self.spatial.workspaces.layout.contains(&wl_surface)
                    && !self.spatial.ocean.is_tiled(&wl_surface)
                {
                    self.space.element_geometry(&window)
                } else {
                    None
                }
            });

        let active_pin = match self.spatial.engine.ownership() {
            crate::config::SpatialOwnership::Workspaces => {
                self.spatial.workspaces.pinned.remove(&wl_surface)
            }
            crate::config::SpatialOwnership::Ocean => {
                self.spatial.workspaces.pinned.remove(&wl_surface);
                self.spatial.ocean.unpin_from_screen(&wl_surface)
            }
        };
        let was_pinned = previous_was_pinned || active_pin;
        if was_pinned {
            let active_workspace = self
                .spatial
                .workspaces
                .layout
                .active_workspace(&output.name());
            if let Some(tag) = self
                .spatial
                .workspaces
                .floating_workspace
                .get_mut(&wl_surface)
            {
                tag.output = output.name();
                tag.workspace = active_workspace;
            }
        }
        self.fullscreen.insert(
            wl_surface,
            FullscreenEntry {
                output: output.name(),
                restore_rect,
                was_pinned,
                pin_floated_it: false,
            },
        );

        surface.with_pending_state(|state| {
            state.states.set(xdg_toplevel::State::Fullscreen);
            state.states.unset(xdg_toplevel::State::Maximized);
            state.states.unset(xdg_toplevel::State::Resizing);
            state.size = Some(output_geo.size);
        });
        // Before the client's initial empty commit, keep this in pending
        // state; `handle_commit` will include it in the initial configure.
        Self::send_forced_configure(&surface);

        self.retile();
        if self.focused_window_surface().as_ref() == Some(surface.wl_surface()) {
            self.reveal_scroll_window(surface.wl_surface());
        }
    }

    fn do_maximize_request(&mut self, surface: ToplevelSurface) {
        let wl_surface = surface.wl_surface();
        // Only meaningful for a floating window -- a tiled one already
        // fills its slot. The protocol still requires a reply either way.
        if self.spatial.workspaces.layout.contains(wl_surface)
            || self.spatial.ocean.is_tiled(wl_surface)
        {
            self.maximized.remove(wl_surface);
            // No `state.size` write here: it's a documented no-op for a
            // tiled window, which already has the correct size from
            // whichever last set it -- retile()'s own configure for the
            // ordinary case, or do_fullscreen_request's explicit
            // `state.size = Some(output_geo.size)` if this window is also
            // fullscreen (pending state carries forward, it isn't reset
            // per call). Writing it again here just re-asserts a size the
            // client already has, forcing a configure round-trip and
            // redraw for a value that never actually changed.
            surface.with_pending_state(|state| {
                state.states.unset(xdg_toplevel::State::Maximized);
                state.states.unset(xdg_toplevel::State::Resizing);
                if self.fullscreen.contains_key(wl_surface) {
                    state.states.set(xdg_toplevel::State::Fullscreen);
                }
            });
            Self::send_forced_configure(&surface);
            return;
        }
        if self.unmapped_toplevels.contains_key(wl_surface) {
            self.maximized.remove(wl_surface);
            surface.with_pending_state(|state| {
                state.states.unset(xdg_toplevel::State::Maximized);
            });
            Self::send_forced_configure(&surface);
            return;
        }
        let Some(window) = self.toplevel_window(wl_surface) else {
            Self::send_forced_configure(&surface);
            return;
        };
        resize_grab::cancel(wl_surface);
        let output = self
            .preferred_output_for_toplevel(wl_surface)
            .and_then(|name| self.output_by_name(&name))
            .or_else(|| self.primary_output());
        let Some(output) = output else {
            Self::send_forced_configure(&surface);
            return;
        };
        let Some(area) = self.output_tiling_area(&output) else {
            Self::send_forced_configure(&surface);
            return;
        };
        // Same area (and gap) tiled windows use, so a maximized floating
        // window looks visually consistent with the tiled layer around it.
        let workspace = self
            .spatial
            .workspaces
            .layout
            .active_workspace(&output.name());
        let rect = crate::layout::inset(area, self.gaps_for(&output.name(), workspace));

        if !self.maximized.contains_key(wl_surface) {
            let restore_rect = self
                .fullscreen
                .get(wl_surface)
                .and_then(|entry| entry.restore_rect)
                .or_else(|| self.space.element_geometry(&window))
                .or_else(|| {
                    self.spatial
                        .workspaces
                        .floating_workspace
                        .get(wl_surface)
                        .map(|tag| tag.rect)
                });
            let Some(restore_rect) = restore_rect else {
                Self::send_forced_configure(&surface);
                return;
            };
            self.maximized.insert(
                wl_surface.clone(),
                MaximizedEntry {
                    output: output.name(),
                    restore_rect,
                },
            );
        }

        // While fullscreen, maximize is return-mode intent only. The two
        // protocol states and their competing geometries must never be active
        // simultaneously.
        if !self.fullscreen.contains_key(wl_surface) {
            // Windowed fullscreen keeps the client-facing Fullscreen state
            // (Maximized stays suppressed until it ends); the maximize
            // geometry still applies underneath.
            let windowed = self.windowed_fullscreen.contains(wl_surface);
            surface.with_pending_state(|state| {
                if windowed {
                    state.states.set(xdg_toplevel::State::Fullscreen);
                    state.states.unset(xdg_toplevel::State::Maximized);
                } else {
                    state.states.set(xdg_toplevel::State::Maximized);
                    state.states.unset(xdg_toplevel::State::Fullscreen);
                }
                state.states.unset(xdg_toplevel::State::Resizing);
                state.size = Some(rect.size);
            });
            if self.window_is_visible(wl_surface) {
                self.space.map_element(window, rect.loc, false);
            }
        }
        Self::send_forced_configure(&surface);
        self.retile();
    }

    fn do_unmaximize_request(&mut self, surface: ToplevelSurface) {
        let wl_surface = surface.wl_surface();
        let entry = self.maximized.remove(wl_surface);
        surface.with_pending_state(|state| {
            state.states.unset(xdg_toplevel::State::Maximized);
        });

        // Fullscreen remains the current mode; this request only cancels the
        // maximized mode that would otherwise be restored on fullscreen exit.
        if self.fullscreen.contains_key(wl_surface) {
            Self::send_forced_configure(&surface);
            return;
        }

        if let Some(mut entry) = entry {
            entry.restore_rect.size = self
                .floating_size_constraints_for(wl_surface)
                .clamp(entry.restore_rect.size);
            surface.with_pending_state(|state| {
                state.size = Some(entry.restore_rect.size);
            });
            if let Some(tag) = self
                .spatial
                .workspaces
                .floating_workspace
                .get_mut(wl_surface)
            {
                tag.rect = entry.restore_rect;
            }
            let window = self
                .space
                .elements()
                .find(|window| {
                    window
                        .toplevel()
                        .is_some_and(|toplevel| toplevel.wl_surface() == wl_surface)
                })
                .cloned();
            if let Some(window) = window {
                self.space
                    .map_element(window, entry.restore_rect.loc, false);
            }
        }
        Self::send_forced_configure(&surface);
        self.retile();
    }
}

// Xdg Shell

fn check_grab(
    seat: &Seat<Tide>,
    surface: &WlSurface,
    serial: Serial,
) -> Option<PointerGrabStartData<Tide>> {
    let pointer = seat.get_pointer()?;

    // Check that this surface has a click grab.
    if !pointer.has_grab(serial) {
        return None;
    }

    let start_data = pointer.grab_start_data()?;

    let (focus, _) = start_data.focus.as_ref()?;
    // If the focus was for a different surface, ignore the request. A
    // client could otherwise get a valid grab serial from clicking one of
    // its own surfaces, then request move/resize naming a *different*
    // surface it also owns -- same-client alone doesn't catch that.
    if focus != surface {
        return None;
    }

    Some(start_data)
}

/// Should be called on `WlSurface::commit`
pub fn handle_commit(state: &mut Tide, surface: &WlSurface) {
    let tracking = if state.unmapped_toplevels.contains_key(surface) {
        ToplevelTracking::Unmapped
    } else if state.mapped_toplevel_window(surface).is_some() {
        ToplevelTracking::Mapped
    } else {
        ToplevelTracking::Unknown
    };

    let has_buffer =
        with_renderer_surface_state(surface, |renderer_state| renderer_state.buffer().is_some())
            .unwrap_or(false);

    let transition = lifecycle_transition(tracking, has_buffer);
    match transition {
        ToplevelTransition::Map => {
            // Mapping rules consume the client's natural geometry before the
            // generic post-lifecycle Window::on_commit call. Smithay clamps
            // that geometry to its cached bbox, which is still empty on the
            // first buffer unless we initialize it here. Keep the later
            // commit path for existing windows and null-buffer unmaps intact.
            if let Some(window) = state.unmapped_toplevels.get(surface) {
                window.on_commit();
            }
            state.note_toplevel_flutter(surface, true);
            state.map_toplevel(surface);
        }
        ToplevelTransition::Unmap => {
            state.note_toplevel_flutter(surface, false);
            state.unmap_toplevel(surface);
        }
        ToplevelTransition::None => {
            // The map commit itself is the client's natural size, sent
            // before it ever saw the tiled configure -- never count it.
            // From the second commit on, a tiled window that keeps
            // rendering at a different size is refusing the tile.
            if tracking == ToplevelTracking::Mapped {
                state.note_tiled_size_refusal(surface);
            }
        }
    }

    #[cfg(feature = "screencast")]
    match transition {
        ToplevelTransition::Map | ToplevelTransition::Unmap => {
            state.refresh_screencast_windows();
        }
        ToplevelTransition::None if tracking == ToplevelTracking::Mapped => {
            state.refresh_screencast_window(surface);
        }
        ToplevelTransition::None => {}
    }

    // Only a commit that *started* in the unmapped state can be the empty
    // initial commit. The null-buffer commit which just produced `Unmap`
    // ends the old mapped lifetime; the client must make a subsequent empty
    // commit for the fresh configure handshake, as Niri does. The pinned
    // Smithay revision resets `initial_configure_sent` in its xdg role hook
    // before this handler runs.
    if tracking == ToplevelTracking::Unmapped && !has_buffer {
        let Some(window) = state.unmapped_toplevels.get(surface) else {
            return;
        };
        let toplevel = window.toplevel().unwrap();
        if !toplevel.is_initial_configure_sent() {
            toplevel.send_configure();
        }
    }

    // Handle popup commits. PopupManager tracks role/tree lifetime but does
    // not distinguish a mapped popup from a role kept alive after committing
    // a null buffer, so mirror the explicit toplevel/layer lifecycle here.
    let popup_was_unmapped = state.unmapped_popup_surfaces.contains(surface);
    state.popups.commit(surface);
    if let Some(popup) = state.popups.find_popup(surface) {
        match popup {
            PopupKind::Xdg(ref xdg) => {
                if popup_was_unmapped && has_buffer {
                    state.unmapped_popup_surfaces.remove(surface);
                } else if !popup_was_unmapped && !has_buffer {
                    state.unmapped_popup_surfaces.insert(surface.clone());
                    let root = find_popup_root_surface(&popup).ok();
                    state.unmap_popup_grab(surface, root.as_ref());
                } else if popup_was_unmapped && !has_buffer && !xdg.is_initial_configure_sent() {
                    if let Err(err) = xdg.send_configure() {
                        // A client can disappear between commit dispatch and
                        // configure emission. That ends this popup lifetime;
                        // it must never take the compositor down with it.
                        tracing::debug!(%err, "Popup vanished before initial configure");
                    }
                }
            }
            PopupKind::InputMethod(ref _input_method) => {}
        }
        // A popup changes its window's capture size; keep the size a
        // portal would negotiate for that window in step.
        #[cfg(feature = "screencast")]
        if let Ok(root) = find_popup_root_surface(&popup) {
            state.refresh_screencast_window(&root);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToplevelTracking {
    Unknown,
    Unmapped,
    Mapped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToplevelTransition {
    None,
    Map,
    Unmap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToplevelIdentityChange {
    AppId,
    Title,
}

impl ToplevelIdentityChange {
    fn invalidates_title_ui(self) -> bool {
        self == Self::Title
    }
}

fn lifecycle_transition(tracking: ToplevelTracking, has_buffer: bool) -> ToplevelTransition {
    match (tracking, has_buffer) {
        (ToplevelTracking::Unmapped, true) => ToplevelTransition::Map,
        (ToplevelTracking::Mapped, false) => ToplevelTransition::Unmap,
        _ => ToplevelTransition::None,
    }
}

const FLUTTER_WINDOW: std::time::Duration = std::time::Duration::from_millis(1000);
const FLUTTER_FLOPS: u32 = 3;

fn retain_flutter_record(
    record: &LifecycleFlutter,
    floated: bool,
    now: std::time::Instant,
) -> bool {
    floated
        || record
            .last_unmapped_at
            .is_some_and(|at| now.saturating_duration_since(at) <= FLUTTER_WINDOW)
}

fn remove_flutter_tracking<K: Eq + std::hash::Hash>(
    lifecycle: &mut std::collections::HashMap<K, LifecycleFlutter>,
    floated: &mut std::collections::HashSet<K>,
    key: &K,
) {
    lifecycle.remove(key);
    floated.remove(key);
}

fn swallowed_restore_destination(
    child_owner: Option<(String, u32)>,
    live_fallback: Option<(String, u32)>,
    stored_owner: (String, u32),
) -> (String, u32) {
    child_owner.or(live_fallback).unwrap_or(stored_owner)
}

/// First-map floating placement replaces the transient tiled configure.
/// It either configures the resolved size or preserves an already matching
/// natural size. Maximize/fullscreen/pseudo-tile also configure themselves.
fn skips_first_tile_configure(rule: &crate::config::WindowRule, implicit_float: bool) -> bool {
    rule.maximize || rule.fullscreen || rule.pseudo_tile || rule.float || rule.pin || implicit_float
}

impl Tide {
    /// Finds a protocol-mapped toplevel even when its workspace is hidden
    /// and it is therefore absent from `Space`.
    pub(crate) fn mapped_toplevel_window(&self, surface: &WlSurface) -> Option<Window> {
        self.spatial
            .ocean
            .window(surface)
            .or_else(|| self.spatial.workspaces.layout.window_of(surface))
            .or_else(|| {
                self.spatial
                    .workspaces
                    .floating_workspace
                    .get(surface)
                    .map(|tag| tag.window.clone())
            })
            // A parked (inactive) window-group member is mapped from the
            // client's own point of view exactly like a hidden floating
            // window above -- just not in `Layouts` or `space.elements()`
            // either, since it isn't the tab currently occupying its
            // group's leaf. Same reasoning, same fix.
            .or_else(|| {
                self.group_of(surface).and_then(|idx| {
                    self.groups[idx]
                        .members
                        .iter()
                        .find(|m| &m.surface == surface)
                        .and_then(|m| m.parked_window.clone())
                })
            })
            // Classic Depth Deck entries are protocol-mapped but absent
            // from both Layouts and Space until recalled.
            .or_else(|| {
                self.spatial
                    .workspaces
                    .classic_depth
                    .entry(surface)
                    .map(|entry| entry.window.clone())
            })
            // Keep cleanup robust if older state or an interrupted
            // transition left a visible floating window without its tag.
            .or_else(|| {
                self.space
                    .elements()
                    .find(|window| {
                        window
                            .toplevel()
                            .is_some_and(|toplevel| toplevel.wl_surface() == surface)
                    })
                    .cloned()
            })
    }

    fn toplevel_window(&self, surface: &WlSurface) -> Option<Window> {
        self.unmapped_toplevels
            .get(surface)
            .cloned()
            .or_else(|| self.mapped_toplevel_window(surface))
    }

    /// The live toplevel `surface` is a dialog of, set by
    /// `xdg_toplevel.set_parent` or an imported xdg-foreign handle (Smithay
    /// stores both in the same role field). A parent whose surface is gone,
    /// such as an import of a destroyed window, is ignored.
    pub(crate) fn dialog_parent(&self, surface: &WlSurface) -> Option<WlSurface> {
        smithay::wayland::compositor::with_states(surface, |states| {
            states
                .data_map
                .get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>()?
                .lock()
                .ok()?
                .parent
                .clone()
        })
        .filter(|parent| parent.is_alive() && parent != surface)
    }

    /// `(app_id, title)` for a toplevel, straight from the xdg-shell role
    /// state a client sets via `set_app_id`/`set_title`. Shared by
    /// `map_toplevel`'s window-rule matching and `ipc.rs`'s `windows`
    /// query -- the one accessor pattern for both, rather than two
    /// `with_states` call sites drifting apart.
    pub(crate) fn toplevel_identity(
        &self,
        surface: &WlSurface,
    ) -> (Option<String>, Option<String>) {
        smithay::wayland::compositor::with_states(surface, |states| {
            let attrs = states
                .data_map
                .get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>()?
                .lock()
                .ok()?;
            Some((attrs.app_id.clone(), attrs.title.clone()))
        })
        .unwrap_or((None, None))
    }

    /// Tracks the map/unmap "flutter storm": a client that nulls its
    /// buffer and immediately maps again, over and over. A video player
    /// refusing a tiled size does exactly this -- every refusal re-realizes
    /// its surface, which retiles and sends the tiled configure again,
    /// which the player refuses again, with no bound. Each Map that follows
    /// an Unmap inside `FLUTTER_WINDOW` counts a flip; at
    /// `FLUTTER_FLOPS` the surface is marked `flutter_floated`, and the
    /// next `map_toplevel` floats it instead of tiling -- the one outcome
    /// that ends the storm (the window gets its natural size, nothing to
    /// refuse). One real minimize is a single flip and never trips this.
    fn note_toplevel_flutter(&mut self, surface: &WlSurface, mapping: bool) {
        let now = std::time::Instant::now();
        if mapping {
            let record = self.lifecycle_flutter.entry(surface.clone()).or_default();
            record.flips = match record.last_unmapped_at {
                Some(at) if now.saturating_duration_since(at) <= FLUTTER_WINDOW => record.flips + 1,
                _ => 0,
            };
            let flips = record.flips;
            if flips >= FLUTTER_FLOPS && self.flutter_floated.insert(surface.clone()) {
                let (app_id, title) = self.toplevel_identity(surface);
                tracing::info!(
                    ?app_id,
                    ?title,
                    flips,
                    "flutter storm detected, floating surface instead of tiling"
                );
            }
        } else {
            self.lifecycle_flutter
                .entry(surface.clone())
                .or_default()
                .last_unmapped_at = Some(now);
        }

        // Expired counters have no value until another unmap starts a new
        // window. A floated flag, however, belongs to the live XDG role and
        // must survive hidden workspaces, parked groups, and null-buffer
        // unmap/remap -- none of those are reliably represented in `Space`.
        // `toplevel_destroyed` is the authoritative lifetime boundary and
        // removes both collections explicitly.
        self.lifecycle_flutter.retain(|surface, record| {
            retain_flutter_record(record, self.flutter_floated.contains(surface), now)
        });
    }

    /// Ends flutter policy with the XDG toplevel role. Null-buffer unmap is
    /// deliberately not a cleanup point: its following remap is the event
    /// the storm detector needs to count.
    fn forget_toplevel_flutter(&mut self, surface: &WlSurface) {
        remove_flutter_tracking(
            &mut self.lifecycle_flutter,
            &mut self.flutter_floated,
            surface,
        );
    }

    /// Detects the other half of the tiling-averse-client class: a client
    /// that *stays mapped* (no map/unmap flip, so `note_toplevel_flutter`
    /// never fires) but commits its buffers at a size different from the
    /// tiled size it was configured with. A video player with a locked
    /// aspect is the canonical case -- it renders at its own aspect inside
    /// the tile slot, hanging half-empty and overlapping nothing cleanly,
    /// forever. Called on every toplevel commit after the map handshake.
    ///
    /// A couple of stale commits right after a retile are normal (the
    /// client is still catching up to the new configure), so a streak only
    /// counts consecutive mismatches that survive a full grace window.
    /// When it does trip, the window is floated immediately (not just on
    /// the next map) and remembered via `flutter_floated` so it is never
    /// tiled again -- the one outcome it has nothing left to refuse.
    fn note_tiled_size_refusal(&mut self, surface: &WlSurface) {
        const REFUSAL_LIMIT: u32 = 3;
        const REFUSAL_WINDOW: std::time::Duration = std::time::Duration::from_millis(500);
        const SIZE_TOLERANCE: i32 = 8;

        // Only tiled windows promise an expected size, and only ones
        // actually in the layout right now can be floated out of it.
        let Some(expected) = self.expected_tiled_size.get(surface).copied() else {
            return;
        };
        if !self.spatial.workspaces.layout.contains(surface)
            || self.fullscreen.contains_key(surface)
        {
            self.tiled_size_refusals.remove(surface);
            return;
        }
        // An active pointer grab (tile resize/drag, move) legitimately
        // lags commits behind the latest configure. Never count those.
        if self
            .seat
            .get_pointer()
            .is_some_and(|pointer| pointer.is_grabbed())
        {
            return;
        }
        let Some(window) = self.mapped_toplevel_window(surface) else {
            return;
        };
        let actual = window.geometry().size;
        let matches = (actual.w - expected.w).abs() <= SIZE_TOLERANCE
            && (actual.h - expected.h).abs() <= SIZE_TOLERANCE;
        if matches {
            self.tiled_size_refusals.remove(surface);
            return;
        }

        // A client may refuse a slot because the slot is smaller than its
        // own XDG minimum size. That is not a "tile-averse" client: it is a
        // real layout constraint, and Hyprland/niri keep such windows tiled.
        // Grow the nearest BSP split instead, and never trip the floating
        // fallback for this case. If the layout cannot grow (master/cascade,
        // a lone window, or an output smaller than the minimum), leave the
        // window tiled at its requested minimum rather than ejecting it.
        let min_size = smithay::wayland::compositor::with_states(surface, |states| {
            let mut guard = states
                .cached_state
                .get::<smithay::wayland::shell::xdg::SurfaceCachedState>();
            guard.current().min_size
        });
        let width_at_min =
            client_minimum_constrains_axis(actual.w, expected.w, min_size.w, SIZE_TOLERANCE);
        let height_at_min =
            client_minimum_constrains_axis(actual.h, expected.h, min_size.h, SIZE_TOLERANCE);
        if width_at_min || height_at_min {
            self.tiled_size_refusals.remove(surface);
            self.flutter_floated.remove(surface);
            let mut grew = false;
            let location = self
                .spatial
                .workspaces
                .layout
                .output_of(surface)
                .map(str::to_string)
                .zip(self.spatial.workspaces.layout.workspace_of(surface))
                .and_then(|(output, workspace)| {
                    let output = self.output_by_name(&output)?;
                    let area = self.output_tiling_area(&output)?;
                    Some((output.name(), workspace, area))
                });
            if let Some((output, workspace, area)) = location {
                if width_at_min {
                    grew |= self.spatial.workspaces.layout.resize_target_by(
                        &output,
                        workspace,
                        area,
                        surface,
                        crate::layout::Axis::Horizontal,
                        f64::from(actual.w - expected.w),
                    );
                }
                if height_at_min {
                    grew |= self.spatial.workspaces.layout.resize_target_by(
                        &output,
                        workspace,
                        area,
                        surface,
                        crate::layout::Axis::Vertical,
                        f64::from(actual.h - expected.h),
                    );
                }
            }
            if grew {
                self.retile();
            }
            tracing::debug!(
                expected = ?expected,
                actual = ?actual,
                min = ?min_size,
                grew,
                "tiled window constrained by client minimum; keeping tiled"
            );
            return;
        }

        let now = std::time::Instant::now();
        let record = self.tiled_size_refusals.entry(surface.clone()).or_default();
        if record.first_refusal_at.is_none() {
            record.first_refusal_at = Some(now);
        }
        record.refusals += 1;
        let streak_age = record
            .first_refusal_at
            .map(|at| now.saturating_duration_since(at))
            .unwrap_or_default();
        if record.refusals >= REFUSAL_LIMIT && streak_age >= REFUSAL_WINDOW {
            if self.flutter_floated.insert(surface.clone()) {
                let (app_id, title) = self.toplevel_identity(surface);
                tracing::info!(
                    ?app_id,
                    ?title,
                    expected = ?expected,
                    actual = ?actual,
                    "tiled size refused persistently, floating surface instead of tiling"
                );
            }
            self.tiled_size_refusals.remove(surface);
            self.toggle_floating(surface);
            self.request_redraw();
        }
    }

    fn map_toplevel(&mut self, surface: &WlSurface) {
        // Must run before `resolve_window_rules_for` below so a rule with
        // `initial_class`/`initial_title` sees this window's very first
        // identity, not a later one. A remap (flutter storm) hits this
        // `contains_key` guard and leaves the original spawn identity alone.
        if !self.initial_toplevel_identity.contains_key(surface) {
            let identity = self.toplevel_identity(surface);
            self.initial_toplevel_identity
                .insert(surface.clone(), identity);
        }
        let mut rule = self.resolve_window_rules_for(surface);
        // A rule matching this window may itself assign tags a *different*
        // rule keys off (`rule { tag = [...] }`) -- re-resolve once more so
        // that second rule's effects apply at this same first map, instead
        // of silently waiting for some later live re-resolve (urgency,
        // title change) that might never come. One extra pass, not a
        // fixed-point loop: a tag-keyed rule that itself sets `add_tag`
        // still won't feed a third rule in the same map, an acknowledged
        // ceiling rather than a silent one.
        if !rule.add_tag.is_empty() {
            self.window_tags
                .entry(surface.clone())
                .or_default()
                .extend(rule.add_tag.iter().cloned());
            rule = self.resolve_window_rules_for(surface);
        }
        // An X11 override-redirect window reaches TideWM as an ordinary
        // toplevel because satellite has no overlay role for it. The
        // observer remembers the rect the client asked for before satellite
        // moved the X11 window, and this native placement replaces the
        // centered-floating default. It is a placement decision, so it
        // overrides the config rule's one-shot placement fields (but not
        // live effects such as opacity).
        if let Some(overlay) = self.take_x11_overlay(surface) {
            self.x11_overlay.mark_surface(surface.clone());
            rule.float = true;
            rule.pin = false;
            rule.tile = false;
            rule.maximize = false;
            rule.fullscreen = false;
            rule.pseudo_tile = false;
            rule.no_focus = true;
            rule.workspace = None;
            rule.pin_output = None;
            rule.output = Some(overlay.output);
            rule.position = Some(overlay.position);
            rule.persistent_size = false;
            rule.size = None;
            rule.min_width = None;
            rule.max_width = None;
            rule.min_height = None;
            rule.max_height = None;
        }
        if let Some(opacity) = crate::config::WindowOpacity::from_rule(&rule) {
            self.render
                .windows
                .window_opacity
                .insert(surface.clone(), opacity);
        } else {
            self.render.windows.window_opacity.remove(surface);
        }
        if let Some(mode) = rule.glass {
            self.render
                .windows
                .window_glass_modes
                .insert(surface.clone(), mode);
        } else {
            self.render.windows.window_glass_modes.remove(surface);
        }
        if let Some(assignment) = &rule.shader {
            self.render
                .windows
                .window_shader_assignments
                .insert(surface.clone(), assignment.clone());
        } else {
            self.render
                .windows
                .window_shader_assignments
                .remove(surface);
        }

        let pending_fullscreen_output = self.pending_fullscreen.remove(surface);
        let output = pending_fullscreen_output
            .as_deref()
            .and_then(|name| self.output_by_name(name))
            .or_else(|| {
                self.fullscreen
                    .get(surface)
                    .and_then(|entry| self.output_by_name(&entry.output))
            })
            .or_else(|| {
                // A persistent pin is always a connector, never a dynamic
                // alias. An unavailable pin retains its existing fallback.
                if let Some(name) = rule.pin_output.as_deref() {
                    self.output_by_name(name)
                } else {
                    rule.output
                        .as_deref()
                        .and_then(|name| self.initial_rule_output(name))
                }
            })
            .or_else(|| {
                self.dialog_parent(surface)
                    .and_then(|parent| self.preferred_output_for_toplevel(&parent))
                    .and_then(|name| self.output_by_name(&name))
            })
            .or_else(|| self.primary_output());
        let Some(output) = output else {
            tracing::warn!("No output available for mapped toplevel, closing it");
            if let Some(window) = self.unmapped_toplevels.get(surface) {
                window.toplevel().unwrap().send_close();
            }
            return;
        };
        // A fullscreen request made before map takes the output over now,
        // before this window joins the layout: evicting the old owner
        // retiles, and that retile must not size this window as a tile
        // while its pending state already says fullscreen.
        if pending_fullscreen_output.is_some() {
            self.preempt_fullscreen_owner(surface, &output);
        }
        // Recorded independent of whether `pin_output`'s named output was
        // actually live above -- if it wasn't, this window just spawned on
        // the fallback, but the pin remembers where it belongs so
        // `recall_pinned_windows_to` can bring it home once that output
        // connects.
        if let Some(name) = &rule.pin_output {
            self.spatial
                .workspaces
                .output_pins
                .insert(surface.clone(), name.clone());
        }
        // Dialogs (a live parent from xdg_toplevel.set_parent or an imported
        // xdg-foreign handle, or an xdg-dialog modal), browser
        // Picture-in-Picture players and clients pinning either dimension
        // float unless an explicit tile rule overrides the heuristic.
        let implicit_float = !rule.tile
            && self.unmapped_toplevels.contains_key(surface)
            && (self.dialog_parent(surface).is_some()
                || smithay::wayland::compositor::with_states(surface, |states| {
                    let modal = states
                        .data_map
                        .get::<smithay::wayland::shell::xdg::XdgToplevelSurfaceData>()
                        .and_then(|data| data.lock().ok())
                        .is_some_and(|role| {
                            role.dialog_hint == ToplevelDialogHint::Modal
                                || is_picture_in_picture(
                                    role.app_id.as_deref(),
                                    role.title.as_deref(),
                                )
                        });
                    let mut guard = states
                        .cached_state
                        .get::<smithay::wayland::shell::xdg::SurfaceCachedState>();
                    let data = guard.current();
                    modal || is_dimension_pinned(data.min_size, data.max_size)
                }));
        // A surface caught in a map/unmap flutter storm is floated from now
        // on: tiling it is exactly what the client keeps refusing.
        let flutter_float = self.flutter_floated.contains(surface);

        let Some(window) = self.unmapped_toplevels.remove(surface) else {
            return;
        };
        self.render
            .windows
            .window_depths
            .insert(surface.clone(), crate::depth::WindowDepth::new());
        let focused = self.intended_window_surface();
        let ocean_engine =
            self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean;
        let workspace = rule.workspace.unwrap_or_else(|| {
            self.spatial
                .workspaces
                .layout
                .active_workspace(&output.name())
        });
        // A `LayoutAlgorithm::Floating` workspace floats every new window by
        // default, the same conversion path a parented dialog already takes
        // below -- `rule { tile = true }` still force-tiles a specific
        // window, same override `implicit_float` above already honors.
        let implicit_float = implicit_float
            || (!ocean_engine
                && !rule.tile
                && self
                    .spatial
                    .workspaces
                    .layout
                    .algorithm(&output.name(), workspace)
                    == crate::config::LayoutAlgorithm::Floating);
        // Insert beside a tiled swallower before detaching it so tree collapse
        // leaves the child in the same slot. Floating children do not swallow.
        let swallow_target =
            if ocean_engine || rule.float || rule.pin || implicit_float || flutter_float {
                None
            } else {
                self.swallow_candidate(surface, &output.name(), workspace)
            };
        if ocean_engine {
            let viewport = self
                .space
                .output_geometry(&output)
                .map(|geometry| geometry.size)
                .unwrap_or_else(|| Size::from((1, 1)));
            self.spatial
                .ocean
                .insert(&output.name(), viewport, window, focused.as_ref());
            // Record only initial map; reattachment also calls `insert`.
            self.spatial.ocean.record_app_opened(surface.clone());
        } else {
            // Like niri's per-workspace active column: open next to the last
            // window used on this output's workspace, even when keyboard focus
            // sits elsewhere (a launcher, the other monitor). Otherwise a new
            // Scroll column lands at the end of the strip.
            let name = output.name();
            let on_strip = |s: &WlSurface| {
                self.spatial.workspaces.layout.output_of(s) == Some(name.as_str())
                    && self.spatial.workspaces.layout.workspace_of(s) == Some(workspace)
            };
            let anchor = focused.clone().filter(|s| on_strip(s)).or_else(|| {
                self.input
                    .focus_history
                    .iter()
                    .find(|s| on_strip(s))
                    .cloned()
            });
            self.spatial.workspaces.layout.insert(
                &name,
                workspace,
                window,
                swallow_target.as_ref().or(anchor.as_ref()),
            );
        }
        // Retile maps the window into Space before rule conversions look it
        // up. Skip its tiled configure when an immediate conversion guarantees
        // a replacement configure, avoiding two client reflows before present.
        // A fullscreen request made before map is one: its pending state
        // already says fullscreen, so a tile-sized configure would pair that
        // state with the wrong size.
        if skips_first_tile_configure(&rule, implicit_float)
            || flutter_float
            || pending_fullscreen_output.is_some()
        {
            self.retile_skip_first_configure(surface);
        } else {
            self.retile();
        }

        if let Some(swallower) = swallow_target {
            if let Some(hidden) = self.detach_mapped_toplevel(&swallower) {
                self.swallowed.insert(
                    surface.clone(),
                    crate::state::SwallowedWindow {
                        surface: swallower,
                        window: hidden,
                        output: output.name(),
                        workspace,
                    },
                );
                self.retile();
            }
        }

        // Reuse interactive conversion paths before the first presented frame.
        // A rule targeting a hidden Classic workspace needs the Space-free
        // conversion: `toggle_floating` looks the window up in
        // `space.elements()` (never populated for a hidden tree) and tags
        // floats with the output's *active* workspace, so it would silently
        // no-op and leave the window tiled -- and `pin` below would then mark
        // a still-tiled window pinned.
        let hidden_classic_target = !ocean_engine
            && workspace
                != self
                    .spatial
                    .workspaces
                    .layout
                    .active_workspace(&output.name());
        if rule.float || rule.pin || rule.maximize || implicit_float || flutter_float {
            if hidden_classic_target {
                self.float_hidden_tiled_window(surface, &output.name(), workspace);
            } else {
                self.toggle_floating(surface);
            }
            if rule.pin {
                if ocean_engine {
                    self.spatial.ocean.pin_to_screen(surface, &output.name());
                } else {
                    self.spatial.workspaces.pinned.insert(surface.clone());
                    // Pinning promises visibility on every workspace, so a
                    // pinned window aimed at a hidden one maps immediately
                    // instead of waiting for a switch that exempts it.
                    if hidden_classic_target && !self.window_is_visible(surface) {
                        let bounds = self.output_tiling_area(&output);
                        if let Some(tag) =
                            self.spatial.workspaces.floating_workspace.get_mut(surface)
                        {
                            if let Some(bounds) = bounds {
                                tag.rect = clamp_rect_visible(tag.rect, bounds);
                            }
                            let window = tag.window.clone();
                            let loc = tag.rect.loc;
                            self.space.map_element(window, loc, false);
                        }
                    }
                }
            }
            // Explicit size wins over remembered size. The shared placement
            // path also constrains natural sizes against rules/client hints.
            let remembered_size = rule
                .persistent_size
                .then(|| self.toplevel_identity(surface).0)
                .flatten()
                .and_then(|app_id| {
                    self.remembered_floating_sizes
                        .get(remembered_floating_size_key(&app_id))
                        .copied()
                });
            let effective_size = rule.size.or(remembered_size).or_else(|| {
                self.mapped_toplevel_window(surface).map(|window| {
                    let size = window.geometry().size;
                    (size.w, size.h)
                })
            });
            self.place_initial_floating(surface, &output, workspace, &rule, effective_size);
            if rule.pin && ocean_engine {
                self.spatial
                    .ocean
                    .refresh_screen_pin(surface, &output.name());
            }
        } else if rule.pseudo_tile {
            self.toggle_pseudo_tile(surface);
        }

        if let Some(toplevel) = self
            .mapped_toplevel_window(surface)
            .and_then(|window| window.toplevel().cloned())
        {
            if rule.maximize {
                self.do_maximize_request(toplevel.clone());
            }
            if rule.fullscreen || pending_fullscreen_output.is_some() {
                self.do_fullscreen_request(toplevel, None);
            }
        }

        // First map may become the restore target even while an exclusive layer
        // owns the keyboard. `no_focus` leaves existing focus untouched.
        if !rule.no_focus {
            let focus_on_map = self
                .config
                .resolve_ripple_config(rule.ripple.as_ref(), crate::config::RippleTrigger::Focus)
                .focus_on_map
                .unwrap_or(false);
            // Map focus suppresses a duplicate focus cue unless configured.
            self.focus_window_on_map(
                Some(surface.clone()),
                SERIAL_COUNTER.next_serial(),
                focus_on_map,
            );
            // Ocean inserts beside the previously focused window, which may
            // sit outside the camera after a pan or minimap travel. Focus
            // alone does not move the camera; reveal the new window so a
            // spawn is visible where the user is looking.
            self.reveal_ocean_window(surface);
        }

        // Logical placement/focus above is already final. The open animation
        // only offsets/fades the first rendered frames toward that state.
        self.start_window_open_animation(surface);

        // Spawn after placement so the ripple uses the final window center.
        self.spawn_window_map_ripple(surface);

        // Mapping has no measured velocity, so use the configured physics
        // response with one synthetic downward impulse near the final center.
        const MAP_KICK_IMPULSE: f64 = 120.0;
        if let Some(center) = self.window_center_for_kick(surface) {
            if !self.is_x11_overlay(surface) {
                if let Some(window) = self.mapped_toplevel_window(surface) {
                    if let Some(output) = self.output_for_window(&window) {
                        self.float_physics_kick_near(&output, center, (0.0, MAP_KICK_IMPULSE));
                    }
                }
            }
        }

        self.physics.buoyancy_dirty = true;

        // The opacity/glass resolve above (right after `resolve_window_rules_for`)
        // ran before this window had a workspace: `rule { on_workspace }` needs
        // `Tide::workspace_of_surface`, which only finds it once it's
        // actually in `layout`/`floating_workspace`, both settled by now. Without
        // this, a window that spawns straight onto its matched workspace would
        // never pick up an `on_workspace`-keyed opacity/glass rule until some
        // later unrelated live re-resolve (identity change, urgency).
        self.refresh_window_opacity_and_glass_for(surface);

        self.announce_foreign_toplevel(surface);
        self.sync_depth_rest(surface);
    }

    /// Applies one authoritative xdg-toplevel identity change to live
    /// compositor state. Smithay calls this directly from `set_title` /
    /// `set_app_id`; neither request is double-buffered or requires a later
    /// `wl_surface.commit`.
    ///
    /// A foreign-toplevel entry is the protocol-mapped lifetime marker here,
    /// rather than presence in `Space`: hidden-workspace and parked group
    /// members must still update rules and bars. Before first map, or after
    /// unmap, `map_toplevel` reads the latest role state and initializes all
    /// of this from scratch.
    fn handle_toplevel_identity_changed(
        &mut self,
        surface: &WlSurface,
        change: ToplevelIdentityChange,
    ) {
        let Some(handle) = self.foreign_toplevels.get(surface).cloned() else {
            return;
        };

        // Spawn-only placement must not replay here. Size bounds and
        // visual caches follow live rule matches without replaying size or
        // position placement effects.
        self.refresh_window_opacity_and_glass_for(surface);
        if change.invalidates_title_ui() {
            self.invalidate_window_title_ui(surface);
        }

        let (app_id, title) = self.toplevel_identity(surface);
        let app_id = app_id.unwrap_or_default();
        let title = title.unwrap_or_default();
        match change {
            ToplevelIdentityChange::AppId => {
                if handle.app_id() != app_id {
                    handle.send_app_id(&app_id);
                    handle.send_done();
                }
                if let Some(wlr_handle) = self.wlr_foreign_toplevels.get(surface) {
                    wlr_handle.send_app_id(&app_id);
                }
            }
            ToplevelIdentityChange::Title => {
                if handle.title() != title {
                    handle.send_title(&title);
                    handle.send_done();
                }
                if let Some(wlr_handle) = self.wlr_foreign_toplevels.get(surface) {
                    wlr_handle.send_title(&title);
                }
            }
        }

        self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged {
            surface: surface.clone(),
        });
        // Identity requests do not imply a surface commit. Schedule the rule
        // and compositor-owned title pixels ourselves instead of waiting for
        // unrelated client damage.
        self.request_redraw();
    }

    /// Announces `surface` to both foreign-toplevel protocols (the newer
    /// read-only ext- list and the older bidirectional wlr- one). Split
    /// out of `map_toplevel` so a swallow restore -- which re-shows a
    /// window without going through the map path -- looks like a fresh
    /// map to bars, matching the handle retirement its hide did in
    /// `detach_mapped_toplevel`.
    fn announce_foreign_toplevel(&mut self, surface: &WlSurface) {
        let (app_id, title) = self.toplevel_identity(surface);
        let handle = self.foreign_toplevel_list_state.new_toplevel::<Self>(
            title.clone().unwrap_or_default(),
            app_id.clone().unwrap_or_default(),
        );
        self.foreign_toplevels.insert(surface.clone(), handle);
        let numeric_id = self.next_foreign_toplevel_numeric_id;
        self.next_foreign_toplevel_numeric_id =
            self.next_foreign_toplevel_numeric_id.saturating_add(1);
        self.foreign_toplevel_numeric_ids
            .insert(surface.clone(), numeric_id);

        // Mirror the lifecycle into the older wlr-foreign-toplevel-management-v1
        // protocol (waybar's `wlr/taskbar`, ags v1). Independent state machine
        // from the newer ext- protocol above; both can be bound simultaneously.
        if let Some(wlr_state) = self.wlr_foreign_toplevel_state.as_mut() {
            let wlr_handle = wlr_state.track(title.unwrap_or_default(), app_id.unwrap_or_default());
            self.wlr_foreign_toplevels
                .insert(surface.clone(), wlr_handle);
            // On a fresh map, `focus_window` already ran and, per this
            // codebase's established "role creation alone must never steal
            // focus, a real first buffer does" rule, a freshly-mapped
            // window is typically activated by this point -- but that
            // activation happened before this handle existed to receive
            // it, so `init_instance`'s empty initial `state` array is
            // stale from the moment it's sent. Push the real state now
            // that the handle is actually registered.
            self.refresh_wlr_toplevel_state(surface);
        }

        // WindowOpened fires here, the single announcement chokepoint, so
        // the swallow-restore path (which re-shows a window without going
        // through `map_toplevel`) looks like a fresh open to subscribers
        // too -- matching the bar-facing semantics of the foreign-toplevel
        // announcement that runs immediately above. The window's
        // numeric_id was just assigned, so the snapshot carries it.
        self.emit_ipc_event(crate::ipc::IpcEvent::WindowOpened {
            surface: surface.clone(),
        });
    }

    fn unmap_toplevel(&mut self, surface: &WlSurface) {
        self.start_window_close_animation(surface);
        self.restore_swallowed(surface);
        resize_grab::cancel(surface);
        self.pending_fullscreen.remove(surface);
        let preferred_output = self.preferred_output_for_toplevel(surface);
        let Some(window) = self.detach_mapped_toplevel(surface) else {
            self.render
                .motion
                .closing_window_animations
                .retain(|closing| closing.surface != *surface);
            return;
        };
        self.forget_window_focus(surface);

        // An xdg unmap starts a fresh role lifecycle. Do not leak runtime
        // state such as fullscreen/maximized/suspended into its next initial
        // configure unless the client requests it again.
        if let Some(toplevel) = window.toplevel() {
            toplevel.with_pending_state(|state| {
                state.states.unset(xdg_toplevel::State::Fullscreen);
                state.states.unset(xdg_toplevel::State::Maximized);
                state.states.unset(xdg_toplevel::State::Resizing);
                state.states.unset(xdg_toplevel::State::Activated);
                state.states.unset(xdg_toplevel::State::Suspended);
                state.size = None;
            });
        }
        self.unmapped_toplevels.insert(surface.clone(), window);
        self.retile();
        self.repair_keyboard_focus(preferred_output.as_deref(), SERIAL_COUNTER.next_serial());
    }

    /// Removes every piece of runtime mapped-state and returns the window
    /// handle so an xdg unmap can retain it for a later remap. This is also
    /// used by permanent role destruction, which simply drops the result.
    fn detach_mapped_toplevel(&mut self, surface: &WlSurface) -> Option<Window> {
        // Capture identity before any cleanup drains the per-window maps,
        // so the WindowClosed event carries a useful payload (window_id +
        // app_id + title) rather than None/None. The event itself is
        // emitted at the end of the function so the desktop is already
        // consistent by the time a subscriber receives it.
        let closed_window_id = self.foreign_toplevel_numeric_ids.get(surface).copied();
        let (closed_app_id, closed_title) = self.toplevel_identity(surface);
        // A swallower dying while hidden must be forgotten, or a later
        // child close would re-insert a dead window's handle. (At swallow
        // time this is a no-op: the entry is recorded only after this
        // function returns.)
        self.swallowed.retain(|_, entry| entry.surface != *surface);
        let window = self.mapped_toplevel_window(surface);
        if let Some(window) = &window {
            self.space.unmap_elem(window);
        }
        // Before the unconditional tree removal below: if `surface` is a
        // window-group's *active* member, this promotes the next tab into
        // its leaf (or dissolves the group) so the leaf doesn't collapse
        // the way an ordinary tile's close would. By the time
        // `self.spatial.workspaces.layout.remove(surface)` runs, `surface` no longer occupies
        // any leaf either way, making that call a no-op for it specifically
        // (find-nothing, same as any other surface that isn't tiled).
        self.leave_group_on_close(surface);
        if self
            .spatial
            .workspaces
            .classic_depth
            .remove(surface)
            .is_some()
        {
            self.depth_deck_overlay = None;
            self.spatial.workspaces.classic_depth.close();
        }
        // Remember this app's floating size before the maps below drop it,
        // for `rule { persistent_size = true }`. Checked here rather than
        // only at a genuine close: an unmap that turns out to be a remap
        // (flutter storm) still leaves the most recent size remembered,
        // which is the more useful behavior either way.
        if self.resolve_window_rules_for(surface).persistent_size {
            let size = self
                .spatial
                .workspaces
                .floating_workspace
                .get(surface)
                .map(|tag| tag.rect.size)
                .or_else(|| {
                    self.spatial
                        .ocean
                        .floating_rect(surface)
                        .map(|rect| rect.size)
                });
            if let (Some(app_id), Some(size)) = (&closed_app_id, size) {
                remember_floating_size(
                    &mut self.remembered_floating_sizes,
                    app_id,
                    (size.w, size.h),
                );
            }
        }
        self.spatial.workspaces.layout.remove(surface);
        self.spatial.ocean.remove(surface);
        self.fullscreen.remove(surface);
        self.windowed_fullscreen.remove(surface);
        self.maximized.remove(surface);
        self.spatial.workspaces.floating_workspace.remove(surface);
        self.spatial.workspaces.pinned.remove(surface);
        self.spatial.workspaces.pseudo_tiled.remove(surface);
        self.urgent.remove(surface);
        self.window_tags.remove(surface);
        self.spatial.workspaces.output_pins.remove(surface);
        self.render.windows.window_opacity.remove(surface);
        self.render.windows.window_glass_modes.remove(surface);
        self.x11_overlay.forget_surface(surface);
        self.render
            .windows
            .window_shader_assignments
            .remove(surface);
        self.render.gpu.custom_shader_instances.remove(surface);
        self.render.gpu.custom_shader_bypassed.remove(surface);
        self.render.motion.window_open_animations.remove(surface);
        self.render.motion.cascade_window_animations.remove(surface);
        self.render.motion.window_move_animations.remove(surface);
        self.physics.window_viscosity.remove(surface);
        self.physics.window_sway.remove(surface);
        self.physics.window_float_physics.remove(surface);
        self.physics.window_float_ambient.remove(surface);
        self.physics.window_float_bodies.remove(surface);
        self.physics.window_currents.remove(surface);
        self.input.floating_dragging.remove(surface);
        self.physics.window_buoyancy.remove(surface);
        self.physics.buoyancy_dirty = true;
        self.render.gpu.window_frame_snapshots.remove(surface);
        self.render.gpu.backdrop_textures.remove(surface);
        self.render.windows.glass_anim.remove(surface);
        self.render.windows.window_depths.remove(surface);
        self.render.windows.depth_captured.remove(surface);
        self.expected_tiled_size.remove(surface);
        self.tiled_size_refusals.remove(surface);
        self.input.focus_history.retain(|s| s != surface);
        self.input.focus_recent.retain(|s| s != surface);
        // Closing the foreign-toplevel handle here (rather than only on
        // role destruction) means an xdg unmap also retires it; a later
        // remap announces a fresh handle from `map_toplevel`, which is what
        // bars expect -- an unmapped window is gone from the list.
        if let Some(handle) = self.foreign_toplevels.remove(surface) {
            self.foreign_toplevel_list_state.remove_toplevel(&handle);
        }
        self.foreign_toplevel_numeric_ids.remove(surface);
        // Mirror into the older wlr- protocol.
        if let Some(handle) = self.wlr_foreign_toplevels.remove(surface) {
            if let Some(wlr_state) = self.wlr_foreign_toplevel_state.as_mut() {
                wlr_state.untrack(&handle);
            }
        }
        if window.is_some() {
            self.emit_ipc_event(crate::ipc::IpcEvent::WindowClosed {
                window_id: closed_window_id,
                app_id: closed_app_id,
                title: closed_title,
            });
        }
        window
    }

    /// If `surface` (a closing or unmapping window) swallowed another
    /// window, puts it back: re-inserted targeted at `surface`'s own slot
    /// while `surface` is still in the tree, so the teardown that follows
    /// collapses the split and leaves the restored window exactly where
    /// the pair sat. Must run before `detach_mapped_toplevel(surface)`;
    /// the caller's usual retile + focus repair then remaps it.
    fn restore_swallowed(&mut self, surface: &WlSurface) {
        let Some(entry) = self.swallowed.remove(surface) else {
            return;
        };
        let parent = entry.surface.clone();
        self.reattach_swallowed(surface, entry);
        // Hand focus back to the restored window if the closing child had
        // it, through the normal focus authority -- which requires the
        // window to be visible first, hence the retile (pure `Space`
        // bookkeeping; the caller's own later retile is idempotent).
        if self.focused_window_surface().as_ref() == Some(surface) {
            self.retile();
            self.focus_window(Some(parent), SERIAL_COUNTER.next_serial());
        }
    }

    /// Puts every swallowed parent back into the layout beside its child
    /// and forgets the swallow. Ocean has no swallowing, so entering it
    /// releases them first and the tree migration carries both windows;
    /// otherwise a parent stays hidden in a Classic tree Ocean never draws.
    pub(crate) fn release_swallowed_windows(&mut self) {
        let children: Vec<WlSurface> = self.swallowed.keys().cloned().collect();
        for child in children {
            if let Some(entry) = self.swallowed.remove(&child) {
                self.reattach_swallowed(&child, entry);
            }
        }
    }

    /// Reinserts a swallowed parent into the layout next to `surface` (the
    /// child that hid it) and restores the per-window state that hiding
    /// cleared. No retile or focus change.
    fn reattach_swallowed(&mut self, surface: &WlSurface, entry: crate::state::SwallowedWindow) {
        let child_owner = self
            .spatial
            .workspaces
            .layout
            .output_of(surface)
            .zip(self.spatial.workspaces.layout.workspace_of(surface))
            .map(|(output, workspace)| (output.to_string(), workspace));
        // If the child left its tile, prefer a live active workspace as
        // before. With zero outputs, restore to the retained original owner;
        // output adoption migrates that dormant tree when a connector returns.
        let live_fallback = self.primary_output().map(|output| {
            let output = output.name();
            let workspace = self.spatial.workspaces.layout.active_workspace(&output);
            (output, workspace)
        });
        let (output, workspace) = swallowed_restore_destination(
            child_owner,
            live_fallback,
            (entry.output, entry.workspace),
        );
        self.spatial
            .workspaces
            .layout
            .insert(&output, workspace, entry.window, Some(surface));
        // Re-apply identity-derived rule state and re-announce to bars --
        // `detach_mapped_toplevel` cleared both when the window was hidden.
        let rule = self.resolve_window_rules_for(&entry.surface);
        if let Some(opacity) = crate::config::WindowOpacity::from_rule(&rule) {
            self.render
                .windows
                .window_opacity
                .insert(entry.surface.clone(), opacity);
        }
        if let Some(mode) = rule.glass {
            self.render
                .windows
                .window_glass_modes
                .insert(entry.surface.clone(), mode);
        }
        if let Some(assignment) = &rule.shader {
            self.render
                .windows
                .window_shader_assignments
                .insert(entry.surface.clone(), assignment.clone());
        }
        self.render
            .windows
            .window_depths
            .insert(entry.surface.clone(), crate::depth::WindowDepth::new());
        self.sync_depth_rest(&entry.surface);
        self.announce_foreign_toplevel(&entry.surface);
    }

    /// The visible tiled window on (`output`, `workspace`) that `child`
    /// should swallow, if any: it must match a `swallow = true` window
    /// rule and its client process must be an ancestor of `child`'s (the
    /// terminal this app was launched from). Tiled windows only -- a
    /// floating terminal spawning a viewer keeps both visible.
    fn swallow_candidate(
        &self,
        child: &WlSurface,
        output: &str,
        workspace: u32,
    ) -> Option<WlSurface> {
        // Almost every config has no swallow rule; don't touch /proc then.
        if !self.config.window_rules.iter().any(|rule| rule.swallow) {
            return None;
        }
        let child_pid = self.client_pid(child)?;
        let ancestors = ancestor_pids(child_pid);
        self.spatial
            .workspaces
            .layout
            .windows_in(output, workspace)
            .into_iter()
            .find_map(|window| {
                let surface = window.toplevel()?.wl_surface().clone();
                if surface == *child {
                    return None;
                }
                let pid = self.client_pid(&surface)?;
                // Strict ancestor: a client opening a second window of its
                // own process (pid == child_pid) isn't a spawned child.
                if pid == child_pid || !ancestors.contains(&pid) {
                    return None;
                }
                self.resolve_window_rules_for(&surface)
                    .swallow
                    .then_some(surface)
            })
    }

    /// (fullscreen, maximized, windowed fullscreen) as IPC reports them.
    pub(crate) fn sizing_state(&self, surface: &WlSurface) -> (bool, bool, bool) {
        (
            self.fullscreen.contains_key(surface),
            self.maximized.contains_key(surface),
            self.windowed_fullscreen.contains(surface),
        )
    }

    /// A client asking for fullscreen or maximize itself (every game does)
    /// is a window change shells must hear about, exactly like the keybind.
    pub(crate) fn emit_sizing_change(&mut self, surface: &WlSurface, before: (bool, bool, bool)) {
        if surface.is_alive() && self.sizing_state(surface) != before {
            self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged {
                surface: surface.clone(),
            });
        }
    }

    /// The process ID on the other end of `surface`'s client socket
    /// (`SO_PEERCRED`), or `None` for a dead client.
    pub(crate) fn client_pid(&self, surface: &WlSurface) -> Option<i32> {
        surface
            .client()?
            .get_credentials(&self.display_handle)
            .ok()
            .map(|credentials| credentials.pid)
    }

    /// Whether `surface` belongs to `xwayland-satellite` rather than a
    /// native Wayland client -- every X11 application arrives at TideWM as
    /// one of satellite's own Wayland surfaces (see the `xwayland` module
    /// docs), so a matching client PID is the only way to tell. `false`
    /// whenever xwayland is disabled, satellite never started, or the
    /// surface's client is already gone.
    pub(crate) fn is_xwayland_surface(&self, surface: &WlSurface) -> bool {
        self.xwayland_satellite_pid.is_some()
            && self.client_pid(surface) == self.xwayland_satellite_pid
    }

    pub(crate) fn preferred_output_for_toplevel(&self, surface: &WlSurface) -> Option<String> {
        self.pointer_output_for_surface(surface)
            .or_else(|| self.rendered_output_for_surface(surface))
            .map(|output| output.name())
            .or_else(|| self.owned_output_for_toplevel(surface))
    }

    /// The output the ownership model gives `surface`, without asking where
    /// it is drawn or where the pointer is.
    pub(crate) fn owned_output_for_toplevel(&self, surface: &WlSurface) -> Option<String> {
        self.spatial
            .workspaces
            .layout
            .output_of(surface)
            .map(str::to_string)
            .or_else(|| {
                self.spatial
                    .workspaces
                    .floating_workspace
                    .get(surface)
                    .map(|tag| tag.output.clone())
            })
            .or_else(|| {
                self.spatial
                    .workspaces
                    .classic_depth
                    .entry(surface)
                    .map(|entry| entry.output.clone())
            })
            .or_else(|| self.spatial.ocean.entry_output(surface).map(str::to_string))
    }

    /// Root can be either a window's toplevel surface or a layer surface's
    /// own surface (wlr-layer-shell popups, e.g. a bar's dropdown menu, are
    /// still plain xdg_popups underneath, just parented to a layer instead
    /// of a toplevel) -- try both.
    pub(crate) fn unconstrain_popup(&self, popup: &PopupSurface) {
        let Ok(root) = find_popup_root_surface(&PopupKind::Xdg(popup.clone())) else {
            return;
        };

        // Resolve both the output the root actually lives on and its
        // geometry in the same pass: a window's output comes from where
        // it's mapped in `space`, a layer surface's from whichever
        // output's `LayerMap` actually holds it (there's no space-element
        // lookup for those).
        let (output, root_geo) = if let Some(window) = self
            .space
            .elements()
            .find(|w| w.toplevel().unwrap().wl_surface() == &root)
        {
            let Some(output) = self.output_for_window(window) else {
                return;
            };
            let Some(root_geo) = self.space.element_geometry(window) else {
                return;
            };
            (output, root_geo)
        } else {
            let found = self.space.outputs().find_map(|output| {
                let map = layer_map_for_output(output);
                let layer = map.layer_for_surface(&root, WindowSurfaceType::TOPLEVEL)?;
                let mut geo = map.layer_geometry(layer)?;
                // LayerMap geometry is output-local, while Space output and
                // window geometry are global. Normalize before computing the
                // positioner's parent-relative constraint box.
                geo.loc += self.space.output_geometry(output)?.loc;
                Some((output.clone(), geo))
            });
            let Some(found) = found else {
                return;
            };
            found
        };
        let Some(output_geo) = self.space.output_geometry(&output) else {
            return;
        };

        // The target geometry for the positioner should be relative to its parent's geometry, so
        // we will compute that here.
        let mut target = output_geo;
        target.loc -= get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
        target.loc -= root_geo.loc;

        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }

    /// Repositions reactive popups after their toplevel parent's geometry
    /// changes. This follows the xdg-positioner contract: a reactive popup
    /// tracks parent movement/resize without waiting for the client to issue
    /// an explicit reposition request.
    pub(crate) fn update_reactive_popups(&self, window: &Window) {
        let root = window.toplevel().unwrap().wl_surface();
        for (popup, _) in PopupManager::popups_for_surface(root) {
            let PopupKind::Xdg(popup) = popup else {
                continue;
            };
            if !popup.with_pending_state(|state| state.positioner.reactive) {
                continue;
            }

            self.unconstrain_popup(&popup);
            if let Err(err) = popup.send_pending_configure() {
                tracing::warn!(?err, "Failed to reconfigure reactive popup");
            }
        }
    }

    /// Clears `surface`'s fullscreen protocol state and bookkeeping. If it
    /// is currently floating, restores its exact pre-fullscreen rect; a
    /// still-tiled window needs no restore call here since it has an intact
    /// `Layouts` slot. `restore_rect` can intentionally remain populated
    /// while tiled so a floating -> tiled -> floating round trip during
    /// fullscreen does not forget the original floating rect. Shared by
    /// `unfullscreen_request` and `fullscreen_request`'s own pre-emption.
    pub(crate) fn do_unfullscreen(&mut self, surface: &ToplevelSurface) {
        let wl_surface = surface.wl_surface();
        let cancelled_intent = self.pending_fullscreen.remove(wl_surface).is_some();
        // A windowed (fake) fullscreen window never entered the real map.
        // Its exit is client-facing only: drop the state, reconfigure, done
        // -- nothing below (restore rect, retile, pin, focus reveal) applies
        // to a window that never left its tile or float. This also serves a
        // client's own `unset_fullscreen` request, so the client can leave
        // windowed mode itself.
        if !self.fullscreen.contains_key(wl_surface)
            && self.windowed_fullscreen.contains(wl_surface)
        {
            self.leave_windowed_fullscreen(surface);
            Self::send_forced_configure(surface);
            return;
        }
        let entry = self.fullscreen.remove(wl_surface);
        self.spatial
            .workspaces
            .layout
            .scroll
            .fullscreen_extents
            .remove(wl_surface);

        surface.with_pending_state(|state| {
            state.states.unset(xdg_toplevel::State::Fullscreen);
        });
        let Some(entry) = entry else {
            if cancelled_intent {
                // The pre-map request set the output size; the windowed
                // configure must not keep it. Map sizes the window anyway.
                surface.with_pending_state(|state| state.size = None);
            }
            Self::send_forced_configure(surface);
            return;
        };

        let restore_rect = entry
            .restore_rect
            .or_else(|| {
                self.spatial
                    .workspaces
                    .floating_workspace
                    .get(wl_surface)
                    .map(|tag| tag.rect)
            })
            .or_else(|| self.spatial.ocean.floating_rect(wl_surface))
            .map(|mut rect| {
                rect.size = self
                    .floating_size_constraints_for(wl_surface)
                    .clamp(rect.size);
                rect
            });
        let maximized_rect = self.maximized.get(wl_surface).and_then(|maximized| {
            let output = self.output_by_name(&maximized.output)?;
            let area = self.output_tiling_area(&output)?;
            let workspace = self
                .spatial
                .workspaces
                .layout
                .active_workspace(&maximized.output);
            Some(crate::layout::inset(
                area,
                self.gaps_for(&maximized.output, workspace),
            ))
        });
        let is_floating = !self.spatial.workspaces.layout.contains(wl_surface)
            && !self.spatial.ocean.is_tiled(wl_surface);
        if !is_floating {
            self.maximized.remove(wl_surface);
            // Layout reads client size hints via with_states, which takes the
            // same surface lock as with_pending_state. Resolve it first.
            let tiled_size = self
                .tiled_rect_for_surface(wl_surface)
                .map(|rect| rect.size);
            surface.with_pending_state(|state| {
                state.states.unset(xdg_toplevel::State::Maximized);
                state.size = tiled_size;
            });
        }
        if is_floating {
            surface.with_pending_state(|state| {
                if let Some(rect) = maximized_rect {
                    state.states.set(xdg_toplevel::State::Maximized);
                    state.size = Some(rect.size);
                } else {
                    state.states.unset(xdg_toplevel::State::Maximized);
                    state.size = restore_rect.map(|rect| rect.size);
                }
            });
            if let (Some(tag), Some(rect)) = (
                self.spatial
                    .workspaces
                    .floating_workspace
                    .get_mut(wl_surface),
                restore_rect,
            ) {
                tag.rect = rect;
            }
            if let Some(rect) = restore_rect {
                self.spatial.ocean.set_floating_rect(wl_surface, rect);
            }
        }

        Self::send_forced_configure(surface);

        if is_floating {
            let target_rect = maximized_rect.or(restore_rect);
            let visible_window = self
                .space
                .elements()
                .find(|w| w.toplevel().unwrap().wl_surface() == wl_surface)
                .cloned();
            let window = visible_window.or_else(|| {
                entry
                    .was_pinned
                    .then(|| {
                        self.spatial
                            .workspaces
                            .floating_workspace
                            .get(wl_surface)
                            .map(|tag| tag.window.clone())
                    })
                    .flatten()
            });
            if let (Some(window), Some(rect)) = (window, target_rect) {
                self.space.map_element(window, rect.loc, false);
            }
            if entry.was_pinned {
                match self.spatial.engine.ownership() {
                    crate::config::SpatialOwnership::Workspaces => {
                        self.spatial.workspaces.pinned.insert(wl_surface.clone());
                    }
                    crate::config::SpatialOwnership::Ocean => {
                        self.spatial.ocean.pin_to_screen(wl_surface, &entry.output);
                    }
                }
            }
        }

        self.retile();
        if self.focused_window_surface().as_ref() == Some(wl_surface) {
            self.reveal_scroll_window(wl_surface);
        }
        self.refresh_wlr_toplevel_state(wl_surface);
    }

    /// Broadcasts current activated/maximized/fullscreen state to every
    /// wlr-foreign-toplevel-management-v1 client tracking `surface`, if any
    /// is. `self.maximized`/`self.fullscreen` are read fresh here rather
    /// than threaded through as arguments, so this stays correct regardless
    /// of which internal branch of `do_maximize_request`/
    /// `do_fullscreen_request`/`do_unfullscreen` actually changed them --
    /// callers just call this once after the fact instead of reasoning
    /// about which of several early-return paths needs it.
    pub(crate) fn refresh_wlr_toplevel_state(&mut self, surface: &WlSurface) {
        let Some(handle) = self.wlr_foreign_toplevels.get(surface) else {
            return;
        };
        let activated = self.is_window_activated(surface);
        let fullscreen = self.fullscreen.contains_key(surface);
        // `self.maximized` is retained as restore-intent while fullscreen
        // is active (the documented invariant `assert_state_invariants`
        // checks in state.rs -- fullscreen and maximized are never both
        // reported, but a maximized entry can outlive its window going
        // fullscreen), so a bare `contains_key` would report both bits set
        // at once to every bound client -- mask it the same way ipc.rs's
        // `window_json` already does (`maximized && !fullscreen`).
        let maximized = self.maximized.contains_key(surface) && !fullscreen;
        handle.send_state(crate::handlers::wlr_foreign_toplevel::state_bytes(
            activated, maximized, fullscreen,
        ));
    }

    /// XDG state-change requests require a configure response even when the
    /// request is duplicate or denied. `send_pending_configure` intentionally
    /// emits nothing when state is unchanged, so force a plain configure in
    /// that case. Before the initial handshake, the pending state is folded
    /// into the one initial configure instead.
    fn send_forced_configure(surface: &ToplevelSurface) {
        if surface.is_initial_configure_sent() && surface.send_pending_configure().is_none() {
            surface.send_configure();
        }
    }

    /// `Super+F`: toggles fullscreen on the focused window, for apps that
    /// never request it themselves and for manually fullscreening anything.
    /// Drives the exact same path a client's own `xdg_toplevel` request
    /// would (`fullscreen_request`/`do_unfullscreen`), just triggered from a
    /// keybind instead of a protocol request.
    pub(crate) fn toggle_fullscreen(&mut self) {
        // Don't let a keybind escape an exclusive-interactivity layer (e.g.
        // a lock screen) while it's still mapped, same guard `cycle_focus`
        // already uses.
        if self.exclusive_layer().is_some() {
            return;
        }
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        let window = self
            .space
            .elements()
            .find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == &surface))
            .cloned();
        let Some(window) = window else { return };
        let Some(toplevel) = window.toplevel().cloned() else {
            return;
        };

        if self.fullscreen.contains_key(&surface) {
            self.do_unfullscreen(&toplevel);
        } else {
            self.fullscreen_request(toplevel, None);
        }
        self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
    }

    /// `toggle-windowed-fullscreen`: makes the focused client believe it is
    /// fullscreen (its toplevel state carries `Fullscreen`, so toolkits hide
    /// toolbars and enter presentation mode) while TideWM keeps it in its
    /// tile or floating rect and keeps every other window visible, niri's
    /// "windowed fullscreen". The presentation use case: share a fullscreen
    /// slide deck without taking the monitor.
    ///
    /// Client-facing state only: no `FullscreenEntry`, no size, no pin, no
    /// placement and no render-path change, so it behaves the same in all
    /// three engines. Real fullscreen always wins: a really fullscreen
    /// window first leaves real fullscreen here, and a window that later
    /// goes really fullscreen (by action or its own request) drops windowed
    /// mode on the way in. A maximize request while windowed keeps the
    /// maximize geometry but leaves the protocol state at Fullscreen (the
    /// Maximized state returns when windowed fullscreen ends).
    pub(crate) fn toggle_windowed_fullscreen(&mut self) {
        // Don't let a keybind escape an exclusive-interactivity layer (e.g.
        // a lock screen) while it's still mapped, same guard `toggle_fullscreen`
        // already uses.
        if self.exclusive_layer().is_some() {
            return;
        }
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        let window = self
            .space
            .elements()
            .find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == &surface))
            .cloned();
        let Some(window) = window else { return };
        let Some(toplevel) = window.toplevel().cloned() else {
            return;
        };

        // A really fullscreen window first leaves real fullscreen (niri does
        // the same), so the toggle always lands in windowed mode either way.
        if self.fullscreen.contains_key(&surface) {
            self.do_unfullscreen(&toplevel);
        }
        if self.windowed_fullscreen.contains(&surface) {
            self.leave_windowed_fullscreen(&toplevel);
        } else {
            self.windowed_fullscreen.insert(surface.clone());
            toplevel.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Fullscreen);
                state.states.unset(xdg_toplevel::State::Maximized);
            });
        }
        Self::send_forced_configure(&toplevel);
        self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
    }

    /// Drops the windowed (fake) fullscreen membership from `toplevel`'s
    /// surface and unsets the client-facing `Fullscreen` state, restoring
    /// `Maximized` iff TideWM still holds a maximize entry for it (the state
    /// was suppressed on windowed entry, same restore rule `do_unfullscreen`
    /// applies leaving real fullscreen). No configure is sent here; the
    /// callers reconfigure. Shared by `toggle_windowed_fullscreen`'s leave
    /// branch and `do_unfullscreen`'s windowed early return, so a client's
    /// own `unset_fullscreen` exits windowed mode exactly like the keybind.
    fn leave_windowed_fullscreen(&mut self, toplevel: &ToplevelSurface) {
        let wl_surface = toplevel.wl_surface();
        self.windowed_fullscreen.remove(wl_surface);
        let maximized = self.maximized.contains_key(wl_surface);
        toplevel.with_pending_state(|state| {
            state.states.unset(xdg_toplevel::State::Fullscreen);
            if maximized {
                state.states.set(xdg_toplevel::State::Maximized);
            }
        });
    }

    /// Keybind path to the same maximize/restore geometry a client's own
    /// xdg-shell request or a window rule already produces -- see
    /// `do_maximize_request`'s own doc comment for why it's a no-op for an
    /// already-tiled window. Meant for Ocean, where a floating window has
    /// no output bounds to snap back against otherwise.
    pub(crate) fn toggle_maximize(&mut self) {
        if self.exclusive_layer().is_some() {
            return;
        }
        let Some(surface) = self.focused_window_surface() else {
            return;
        };
        let window = self
            .space
            .elements()
            .find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == &surface))
            .cloned();
        let Some(window) = window else { return };
        let Some(toplevel) = window.toplevel().cloned() else {
            return;
        };

        if self.maximized.contains_key(&surface) {
            self.do_unmaximize_request(toplevel);
        } else {
            self.do_maximize_request(toplevel);
        }
        self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
    }
}

/// `pid`'s ancestor process chain (nearest first) from `/proc`, stopping
/// at init. Capped well past any realistic terminal -> shell -> app
/// nesting depth, in case of a PPid cycle in a racing/dying process tree.
pub(crate) fn ancestor_pids(pid: i32) -> Vec<i32> {
    let mut ancestors = Vec::new();
    let mut current = pid;
    for _ in 0..16 {
        let Some(ppid) = std::fs::read_to_string(format!("/proc/{current}/status"))
            .ok()
            .and_then(|status| {
                status
                    .lines()
                    .find_map(|line| line.strip_prefix("PPid:"))
                    .and_then(|value| value.trim().parse::<i32>().ok())
            })
        else {
            break;
        };
        if ppid <= 1 {
            break;
        }
        ancestors.push(ppid);
        current = ppid;
    }
    ancestors
}

/// True when a commit landed at a client minimum *because* the requested
/// tile was smaller than that minimum. Ordinary stale commits and mpv-style
/// tile-averse clients do not satisfy the second clause.
fn client_minimum_constrains_axis(
    actual: i32,
    expected: i32,
    minimum: i32,
    tolerance: i32,
) -> bool {
    minimum > 0
        && actual >= minimum
        && (actual - minimum).abs() <= tolerance
        && expected < minimum - tolerance
}

/// Whether a toplevel's min/max size pins at least one dimension, sway's
/// `wants_floating` rule: both min dimensions nonzero, and either the
/// width or the height range collapses to a single value. Such a window
/// cannot take an arbitrary BSP slot (which varies both dimensions), so
/// it is floated at map time. A fully unpinned window (both min
/// dimensions zero, the usual case for terminals and browsers) is false.
fn is_dimension_pinned(
    min_size: smithay::utils::Size<i32, smithay::utils::Logical>,
    max_size: smithay::utils::Size<i32, smithay::utils::Logical>,
) -> bool {
    min_size.w > 0 && min_size.h > 0 && (min_size.w == max_size.w || min_size.h == max_size.h)
}

/// Browser Picture-in-Picture players float by default, like niri's
/// default-config rule (`resources/default-config.kdl`: `app-id=r#"firefox$"#`
/// with `title="^Picture-in-Picture$"`, `open-floating true`). Chromium
/// titles the player "Picture in picture" on Linux
/// (`IDS_PICTURE_IN_PICTURE_TITLE_TEXT`). Pinning stays a user rule.
fn is_picture_in_picture(app_id: Option<&str>, title: Option<&str>) -> bool {
    let (Some(app_id), Some(title)) = (app_id, title) else {
        return false;
    };
    let app_id = app_id.to_ascii_lowercase();
    (app_id.ends_with("firefox") && title == "Picture-in-Picture")
        || ((app_id.contains("chromium") || app_id.contains("chrome"))
            && title == "Picture in picture")
}

impl smithay::wayland::xdg_foreign::XdgForeignHandler for Tide {
    fn xdg_foreign_state(&mut self) -> &mut smithay::wayland::xdg_foreign::XdgForeignState {
        &mut self.xdg_foreign_state
    }
}

/// The modal hint is read at first map; a placed window keeps its place.
impl smithay::wayland::shell::xdg::dialog::XdgDialogHandler for Tide {}

/// Maximum characters kept from a client-provided `xdg-toplevel-tag-v1` tag,
/// so one client cannot park an unbounded string in the compositor or in
/// every rule comparison.
const MAX_TOPLEVEL_TAG_CHARS: usize = 256;

fn bound_tag(tag: &str) -> String {
    tag.chars().take(MAX_TOPLEVEL_TAG_CHARS).collect()
}

/// The tag a client set through `xdg-toplevel-tag-v1`, if it ever set one.
/// Bounded at the client boundary; rules compare the returned string exactly
/// and case-sensitively.
pub(crate) fn toplevel_tag(surface: &WlSurface) -> Option<String> {
    smithay::wayland::compositor::with_states(surface, |states| {
        states
            .data_map
            .get::<smithay::wayland::xdg_toplevel_tag::XdgToplevelTagSurfaceData>()
            .and_then(|data| data.tag())
    })
    .map(|tag| bound_tag(&tag))
}

/// `xdg-toplevel-tag-v1`: Smithay keeps the tag and description in
/// `XdgToplevelTagSurfaceData`, which `toplevel_tag` reads from the surface
/// data map. No compositor-side state to update, and the tag text is
/// client-controlled, so it is never logged at info level.
impl smithay::wayland::xdg_toplevel_tag::XdgToplevelTagHandler for Tide {}

/// Maximum distinct `app_id`s kept in `remembered_floating_sizes`.
const MAX_REMEMBERED_FLOATING_SIZES: usize = 256;
/// Maximum byte length stored for one `app_id` key in `remembered_floating_sizes`.
const MAX_REMEMBERED_APP_ID_BYTES: usize = 128;

fn remembered_floating_size_key(app_id: &str) -> &str {
    if app_id.len() <= MAX_REMEMBERED_APP_ID_BYTES {
        return app_id;
    }
    let mut end = MAX_REMEMBERED_APP_ID_BYTES;
    while !app_id.is_char_boundary(end) {
        end -= 1;
    }
    &app_id[..end]
}

fn remember_floating_size(
    map: &mut std::collections::HashMap<String, (i32, i32)>,
    app_id: &str,
    size: (i32, i32),
) {
    let key = remembered_floating_size_key(app_id);
    if map.len() >= MAX_REMEMBERED_FLOATING_SIZES && !map.contains_key(key) {
        if let Some(evict) = map.keys().next().cloned() {
            map.remove(&evict);
        }
    }
    map.insert(key.to_string(), size);
}

#[cfg(test)]
mod tests {
    use super::{
        bound_tag, client_minimum_constrains_axis, is_dimension_pinned, is_picture_in_picture,
        lifecycle_transition, remember_floating_size, remembered_floating_size_key,
        remove_flutter_tracking, retain_flutter_record, skips_first_tile_configure,
        swallowed_restore_destination, ToplevelIdentityChange, ToplevelTracking,
        ToplevelTransition, FLUTTER_WINDOW, MAX_REMEMBERED_APP_ID_BYTES,
        MAX_REMEMBERED_FLOATING_SIZES,
    };
    use crate::state::LifecycleFlutter;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn picture_in_picture_matches_firefox_and_chromium_players_only() {
        for (app_id, title) in [
            ("firefox", "Picture-in-Picture"),
            ("org.mozilla.firefox", "Picture-in-Picture"),
            ("chromium", "Picture in picture"),
            ("google-chrome", "Picture in picture"),
            ("org.chromium.Chromium", "Picture in picture"),
        ] {
            assert!(is_picture_in_picture(Some(app_id), Some(title)));
        }
        assert!(!is_picture_in_picture(
            Some("firefox"),
            Some("Mozilla Firefox")
        ));
        assert!(!is_picture_in_picture(
            Some("kitty"),
            Some("Picture-in-Picture")
        ));
        assert!(!is_picture_in_picture(None, Some("Picture-in-Picture")));
    }

    #[test]
    fn client_minimum_only_suppresses_the_float_when_the_tile_is_too_small() {
        assert!(client_minimum_constrains_axis(800, 761, 800, 8));
        assert!(!client_minimum_constrains_axis(800, 800, 800, 8));
        assert!(client_minimum_constrains_axis(800, 790, 800, 8));
        // mpv-style: smaller than the tile with no minimum.
        assert!(!client_minimum_constrains_axis(531, 1016, 0, 8));
        // Bigger than the minimum for another reason: leave the guard alone.
        assert!(!client_minimum_constrains_axis(900, 761, 800, 8));
    }

    #[test]
    fn role_without_buffer_stays_unmapped() {
        assert_eq!(
            lifecycle_transition(ToplevelTracking::Unmapped, false),
            ToplevelTransition::None
        );
    }

    #[test]
    fn first_buffer_maps_and_repeated_buffer_does_not_map_twice() {
        assert_eq!(
            lifecycle_transition(ToplevelTracking::Unmapped, true),
            ToplevelTransition::Map
        );
        assert_eq!(
            lifecycle_transition(ToplevelTracking::Mapped, true),
            ToplevelTransition::None
        );
    }

    #[test]
    fn null_buffer_unmaps_and_a_later_buffer_remaps() {
        assert_eq!(
            lifecycle_transition(ToplevelTracking::Mapped, false),
            ToplevelTransition::Unmap
        );
        assert_eq!(
            lifecycle_transition(ToplevelTracking::Unmapped, false),
            ToplevelTransition::None
        );
        assert_eq!(
            lifecycle_transition(ToplevelTracking::Unmapped, true),
            ToplevelTransition::Map
        );
    }

    #[test]
    fn only_title_identity_changes_invalidate_title_rasters() {
        assert!(ToplevelIdentityChange::Title.invalidates_title_ui());
        assert!(!ToplevelIdentityChange::AppId.invalidates_title_ui());
    }

    #[test]
    fn recent_unmap_history_survives_for_a_remap() {
        let now = std::time::Instant::now();
        let record = LifecycleFlutter {
            last_unmapped_at: now.checked_sub(FLUTTER_WINDOW / 2),
            flips: 1,
        };

        assert!(retain_flutter_record(&record, false, now));
    }

    #[test]
    fn floated_role_survives_expiry_until_authoritative_destruction() {
        let now = std::time::Instant::now();
        let record = LifecycleFlutter {
            last_unmapped_at: now.checked_sub(FLUTTER_WINDOW + std::time::Duration::from_millis(1)),
            flips: 3,
        };

        assert!(retain_flutter_record(&record, true, now));
        assert!(!retain_flutter_record(&record, false, now));
    }

    #[test]
    fn role_destruction_clears_all_flutter_state() {
        let mut lifecycle = HashMap::from([(7_u32, LifecycleFlutter::default())]);
        let mut floated = HashSet::from([7_u32]);

        remove_flutter_tracking(&mut lifecycle, &mut floated, &7);

        assert!(!lifecycle.contains_key(&7));
        assert!(!floated.contains(&7));
    }

    #[test]
    fn swallowed_restore_keeps_dormant_owner_when_no_output_is_live() {
        let stored = ("remembered".to_string(), 23);
        assert_eq!(
            swallowed_restore_destination(None, None, stored.clone()),
            stored
        );
    }

    #[test]
    fn swallowed_restore_prefers_child_then_live_fallback() {
        let stored = ("remembered".to_string(), 23);
        let live = ("live".to_string(), 7);
        let child = ("child".to_string(), 11);
        assert_eq!(
            swallowed_restore_destination(Some(child.clone()), Some(live.clone()), stored.clone()),
            child
        );
        assert_eq!(
            swallowed_restore_destination(None, Some(live.clone()), stored),
            live
        );
    }

    #[test]
    fn first_map_float_conversion_replaces_the_tile_configure() {
        // Centered first-map placement now supplies the resolved floating
        // size instead of inheriting a transient Scroll tile configure.
        let mut rule = crate::config::WindowRule::default();
        assert!(!skips_first_tile_configure(&rule, false));
        rule.float = true;
        assert!(skips_first_tile_configure(&rule, false));
        rule.float = false;
        rule.pin = true;
        assert!(skips_first_tile_configure(&rule, false));
        rule.pin = false;
        assert!(skips_first_tile_configure(&rule, true)); // implicit_float alone
    }

    #[test]
    fn conversions_with_a_guaranteed_second_configure_skip_the_first() {
        use crate::config::WindowRule;

        let maximize = WindowRule {
            maximize: true,
            ..Default::default()
        };
        assert!(skips_first_tile_configure(&maximize, false));

        let fullscreen = WindowRule {
            fullscreen: true,
            ..Default::default()
        };
        assert!(skips_first_tile_configure(&fullscreen, false));

        let pseudo_tile = WindowRule {
            pseudo_tile: true,
            ..Default::default()
        };
        assert!(skips_first_tile_configure(&pseudo_tile, false));

        // Explicit geometry follows the same first-map placement path.
        let sized_float = WindowRule {
            float: true,
            size: Some((640, 480)),
            ..Default::default()
        };
        assert!(skips_first_tile_configure(&sized_float, false));

        let positioned_pin = WindowRule {
            pin: true,
            position: Some((0, 0)),
            ..Default::default()
        };
        assert!(skips_first_tile_configure(&positioned_pin, false));

        let positioned = WindowRule {
            position: Some((10, 10)),
            ..Default::default()
        };
        assert!(skips_first_tile_configure(&positioned, true)); // implicit_float + explicit position
    }

    #[test]
    fn pinned_dimension_matches_sways_wants_floating() {
        use smithay::utils::Size;

        // Fully unpinned: both min dims zero -- the normal case for a
        // terminal or browser, stays tiled.
        assert!(!is_dimension_pinned(Size::from((0, 0)), Size::from((0, 0))));
        // Resizable both ways (min smaller than max): stays tiled.
        assert!(!is_dimension_pinned(
            Size::from((200, 200)),
            Size::from((1600, 1200))
        ));
        // Fixed in one dimension only: floats (a small bootstrapper, an
        // OBS-style picker, a splash screen).
        assert!(is_dimension_pinned(
            Size::from((400, 300)),
            Size::from((400, 300))
        ));
        assert!(is_dimension_pinned(
            Size::from((400, 300)),
            Size::from((400, 800))
        ));
        assert!(is_dimension_pinned(
            Size::from((400, 300)),
            Size::from((900, 300))
        ));
        // Zero min in one dimension: sway requires both min dims nonzero,
        // so a "fixed width, unbounded height" hint without a height min
        // does not float.
        assert!(!is_dimension_pinned(
            Size::from((400, 0)),
            Size::from((400, 800))
        ));
    }

    #[test]
    fn ancestor_pids_walks_up_without_including_self() {
        // The test process really has ancestors (the cargo test runner at
        // minimum), and the walk must never report the process itself.
        let own_pid = std::process::id() as i32;
        let ancestors = super::ancestor_pids(own_pid);
        assert!(!ancestors.is_empty());
        assert!(!ancestors.contains(&own_pid));
        // A PID that can't exist yields an empty chain, not a panic.
        assert!(super::ancestor_pids(-1).is_empty());
    }

    #[test]
    fn unrelated_surface_never_enters_toplevel_lifecycle() {
        assert_eq!(
            lifecycle_transition(ToplevelTracking::Unknown, false),
            ToplevelTransition::None
        );
        assert_eq!(
            lifecycle_transition(ToplevelTracking::Unknown, true),
            ToplevelTransition::None
        );
    }

    #[test]
    fn remembered_floating_size_caps_entries_and_key_length() {
        let mut map = HashMap::new();
        for i in 0..1000 {
            remember_floating_size(&mut map, &format!("app-{i}"), (400 + i, 300));
        }
        assert!(map.len() <= MAX_REMEMBERED_FLOATING_SIZES);

        let huge_id = "x".repeat(10 * 1024);
        remember_floating_size(&mut map, &huge_id, (640, 480));
        let stored_key = remembered_floating_size_key(&huge_id);
        assert!(stored_key.len() <= MAX_REMEMBERED_APP_ID_BYTES);
        assert_eq!(map.get(stored_key), Some(&(640, 480)));
        assert!(map.keys().all(|k| k.len() <= MAX_REMEMBERED_APP_ID_BYTES));

        // Updating an existing key keeps the map bounded and overwrites in place.
        remember_floating_size(&mut map, &huge_id, (800, 600));
        assert_eq!(map.get(stored_key), Some(&(800, 600)));
        assert!(map.len() <= MAX_REMEMBERED_FLOATING_SIZES);

        // Multibyte UTF-8 truncates cleanly on a char boundary without panicking.
        let multibyte = "\u{1F600}".repeat(40);
        remember_floating_size(&mut map, &multibyte, (500, 400));
        let mb_key = remembered_floating_size_key(&multibyte);
        assert!(mb_key.len() <= MAX_REMEMBERED_APP_ID_BYTES);
        assert_eq!(map.get(mb_key), Some(&(500, 400)));
    }

    #[test]
    fn toplevel_tags_are_bounded_to_256_characters() {
        assert_eq!(bound_tag("main-window"), "main-window");
        assert_eq!(bound_tag(&"x".repeat(300)).chars().count(), 256);

        // Multibyte input is cut on a character boundary, not a byte one.
        let multibyte = "\u{1F600}".repeat(300);
        let bounded = bound_tag(&multibyte);
        assert_eq!(bounded.chars().count(), 256);
        assert!(bounded.chars().all(|c| c == '\u{1F600}'));
    }
}

#[cfg(test)]
#[path = "floating_placement_test.rs"]
mod floating_placement_test;

#[cfg(test)]
#[path = "engine_transition_test.rs"]
mod engine_transition_test;

#[cfg(test)]
#[path = "dialog_float_test.rs"]
mod dialog_float_test;

#[cfg(test)]
#[path = "ripple_position_test.rs"]
mod ripple_position_test;

#[cfg(test)]
#[path = "scratchpad_focus_test.rs"]
mod scratchpad_focus_test;

#[cfg(test)]
#[path = "track_layout_state_test.rs"]
mod track_layout_state_test;
