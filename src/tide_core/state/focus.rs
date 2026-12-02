use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use smithay::{
    backend::input::TouchSlot,
    desktop::{
        self, layer_map_for_output, utils::under_from_surface_tree, PopupUngrabStrategy, Window,
        WindowSurfaceType,
    },
    input::{
        keyboard::{Keysym, Layout},
        pointer::{CursorImageStatus, MotionEvent, PointerHandle},
        Seat,
    },
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{protocol::wl_surface::WlSurface, Resource},
    },
    utils::{Logical, Point, Rectangle, Size, SERIAL_COUNTER},
    wayland::{
        compositor::{get_parent, with_states},
        fractional_scale::with_fractional_scale,
        pointer_constraints::with_pointer_constraint,
        shell::wlr_layer::{KeyboardInteractivity, Layer as WlrLayer},
    },
};

use crate::config::{Direction, TrackLayout};

use super::{
    client_scale_for_view_scale, directional_score, is_window, surface_origin,
    surface_origin_for_view, ClientState, CompositorGesture, FocusOrigin, KeyboardFocusTarget,
    PopupGrabState, SessionLock, Tide,
};

/// What the pointer focus last heard, recorded by `send_pointer_motion`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PointerContents {
    surface: smithay::reexports::wayland_server::Weak<WlSurface>,
    /// Surface-local position.
    local: Point<f64, Logical>,
    /// The Ocean camera scale the position was converted with.
    view_scale: f64,
    /// The surface's `wp_fractional_scale` preferred scale. xwayland-satellite
    /// copies it onto the pointer on enter and scales every later motion by
    /// that copy, so a change while the pointer is inside needs a new enter.
    preferred_scale: Option<f64>,
    /// The window's size and fullscreen/maximized state, for a surface with
    /// a preferred scale. A windowed/fullscreen toggle fixes a stale
    /// satellite pointer scale only by entering again, so a change here
    /// re-enters as well.
    toplevel: Option<PointerToplevel>,
    /// Smithay's enter serial after the send. Another one means something
    /// else entered the client since (a grab restoring focus), so the record
    /// no longer describes what the client knows.
    enter: Option<smithay::utils::Serial>,
}

/// Size, fullscreen and maximized of the window under the pointer.
type PointerToplevel = (Size<i32, Logical>, bool, bool);

/// The origin and scale a window is drawn at, for mapping a point into it.
type ViewTransform = (Point<f64, Logical>, f64);

/// Marks an xwayland-satellite surface that bound `wp_fractional_scale`.
/// Smithay keeps that private, and placement pre-fills a preferred scale on
/// every window, so without the mark the first scale satellite hears looks
/// like no change.
struct FractionalScaleBound;

/// Focus authority, key and bind state, pointer grabs and gestures, cursor
/// and input devices (plan step 8e). `reconcile_keyboard_focus` stays the
/// only writer of seat keyboard focus.
pub(crate) struct InputState {
    /// The window Tide intends to focus when no higher-priority layer owns
    /// the keyboard. Kept separately from actual seat focus so an Exclusive
    /// layer can preempt temporarily and then restore the exact window.
    pub(super) window_focus: Option<WlSurface>,
    /// Explicit/first-map OnDemand layer focus. Unlike Exclusive layers it
    /// is not globally preemptive; a later window/empty click clears it.
    pub(super) on_demand_layer_focus: Option<WlSurface>,
    /// Last target applied to both wl_keyboard focus and XDG Activated.
    /// Every mutation goes through `reconcile_keyboard_focus`.
    pub(super) keyboard_focus: KeyboardFocusTarget,
    /// Most-recently-focused-first order of every window that has ever
    /// held keyboard focus, updated from `reconcile_keyboard_focus`'s own
    /// activation-change block (except while `cycling_focus` is set, see
    /// that field) and pruned in `detach_mapped_toplevel`. Drives
    /// `cycle_focus`'s Alt-Tab ordering; a window not yet in this list
    /// (freshly mapped but never focused) falls back to `Space`'s own
    /// order, appended after every known entry.
    pub(crate) focus_history: Vec<WlSurface>,
    /// Actual order in which windows took keyboard focus, most recent
    /// first. Unlike `focus_history` it also records the handoffs of
    /// `cycle_focus` and `toggle_tag`, so `focus-window-previous` returns
    /// to the window focus really came from. Pruned with `focus_history`.
    pub(crate) focus_recent: Vec<WlSurface>,
    /// Set for the duration of `cycle_focus`'s own `focus_window` call, so
    /// `reconcile_keyboard_focus` skips its normal `focus_history` reorder.
    /// Without this, cycling itself would move whatever it just focused to
    /// the front of the MRU list, which the *next* press then reads back as
    /// "current" -- degenerating into an A/B two-window oscillation instead
    /// of a real cycle, since the third-oldest window's position keeps
    /// getting pushed out from under the walk before it's ever reached.
    /// Found by manual trace, not observed live -- `cargo test` cannot
    /// catch this class of bug (needs a real multi-press keybind sequence).
    pub(super) cycling_focus: bool,
    /// Active xdg-popup pointer/keyboard grab and the root shell surface it
    /// belongs to. The focus authority treats a live popup keyboard grab as
    /// the root retaining logical focus even while wl_keyboard targets a
    /// descendant popup surface.
    pub(crate) popup_grab: Option<PopupGrabState>,
    /// `Some(name)` while a `mode <name> { }` keybind table is active
    /// (`Action::EnterMode`/`ExitMode`, `input.rs`'s keybind-matching
    /// closure). `None` means the base top-level bind table is in effect.
    /// Not tied to focus or any other implicit event -- only an explicit
    /// `exit-mode` bind clears it, matching sway/Hyprland's own "mode"
    /// behavior.
    pub active_mode: Option<String>,
    /// Emergency table is separate from Waves and starts only after the
    /// deliberate Ctrl+Alt+Escape rescue chord. A successful config reload
    /// clears it. Ordinary non-XKB helper keys held for arbitrary chords are
    /// tracked here so their press/release never leaks into clients.
    pub(crate) rescue_keybinds_active: bool,
    pub(crate) helper_keys_down: HashSet<Keysym>,
    /// Last XKB layout group + layout names announced over IPC, so
    /// `layout-changed` fires only on an actual change (the `grp:` xkb
    /// option changes the group inside `keyboard.input`, where no action
    /// runs). `None` until the first check.
    pub(crate) keyboard_layout_state: Option<(u32, Vec<String>)>,
    /// A virtual keyboard's keymap currently on the seat keyboard, if any.
    pub(crate) virtual_keyboard_keymap:
        Option<crate::handlers::virtual_keyboard::VirtualKeyboardKeymap>,
    /// The configured keymap, saved while a virtual keyboard's replaces it.
    pub(crate) configured_keymap: Option<smithay::input::keyboard::KeymapFile>,
    /// Whether `config.minimap`'s trigger keysym is currently physically
    /// held down. Tracked separately from XKB modifier state because the
    /// trigger is an ordinary key, not a modifier -- mirrors
    /// `helper_keys_down`'s own press/release bookkeeping shape.
    pub(crate) minimap_trigger_down: bool,
    /// Active compositor-consumed touchpad gesture. `None` means gesture
    /// events continue through the ordinary client protocol path.
    pub(crate) compositor_gesture: Option<CompositorGesture>,
    /// Mouse presses consumed by compositor-owned modal UI whose matching
    /// release must not be delivered to a client after that UI closes and
    /// pointer focus is restored. Entries are button codes, not device-
    /// specific assumptions; a fresh press clears a stale entry if a
    /// release was lost across a backend/session transition.
    pub(crate) suppressed_pointer_buttons: HashSet<u32>,
    /// Touch slots currently down, with their last location. Smithay keeps
    /// each slot bound to the surface it went down on and its own cancel
    /// only reaches slots with unframed events, so ending every sequence
    /// on lock or modal entry needs to know which slots are live.
    pub(crate) touch_slots: HashMap<TouchSlot, Point<f64, Logical>>,
    pub(crate) classic_tile_drag: Option<WlSurface>,
    /// Floating move grabs currently under direct manipulation. Kept
    /// separately from viscosity because viscosity may be disabled or may
    /// keep settling briefly after the physical grab ends.
    pub(crate) floating_dragging: HashSet<WlSurface>,
    /// Coalesces strip hit-test refreshes outside pointer-grab callbacks.
    pub(super) scroll_pointer_refresh_pending: bool,
    /// Timestamp of the last real pointer motion (absolute or relative),
    /// updated from `Tide::note_pointer_motion`. Drives
    /// `config.cursor_hide_after_ms`'s auto-hide check at render time
    /// (`backend/udev.rs`) -- authoritative regardless of why a given
    /// render happened to run.
    pub(crate) last_pointer_motion: Instant,
    /// Whether a `cursor_hide_after_ms` wake-up timer is currently pending.
    /// `note_pointer_motion` only arms a new timer when this is `false`,
    /// rather than spawning a fresh calloop source on every single motion
    /// event (a real mouse can fire hundreds of those a second) -- the one
    /// live timer re-reads `last_pointer_motion` when it fires and
    /// reschedules itself further out if motion happened more recently
    /// than expected, the same self-extending `TimeoutAction::ToDuration`
    /// idiom `winit.rs`'s own redraw timer already uses.
    pub(super) cursor_idle_timer_armed: bool,
    /// Timestamp of the last real input activity (any keyboard/pointer/
    /// touch event reaching `process_input_event`). Drives the caustics
    /// idle-decay tiers: after `caustics.idle_after_ms[i]` of no input, the
    /// effective frame rate drops to `caustics.idle_fps[i]`, so an idle
    /// desktop's always-on overlay winds down over minutes instead of
    /// burning frames at full rate forever. Pointer motion alone is not
    /// enough -- keys and touch must reset it too.
    pub(crate) last_activity: Instant,
    /// What the pointer focus last heard in a `wl_pointer.motion`, recorded
    /// by `send_pointer_motion`. `refresh_pointer_focus` compares against it
    /// so it never repeats a position the client already has.
    pub(crate) pointer_contents: Option<PointerContents>,
    /// Only read by the udev backend (see `cursor.rs`, `backend/udev.rs`).
    /// Under winit the host compositor draws the real cursor, so this is
    /// tracked but never rendered from.
    pub cursor_status: CursorImageStatus,
    /// Icon surface of the active client drag'n'drop, drawn at the pointer.
    pub dnd_icon: Option<WlSurface>,
    /// Loaded xcursor theme for `CursorImageStatus::Named`, only populated
    /// by the udev backend (`backend/udev.rs`, same pattern as `session`/
    /// `udev_gpu` above). `None` under winit, and also under udev if no
    /// theme could be loaded -- `cursor::fallback_glyph_element` covers that
    /// case, see `cursor.rs`.
    pub cursor_theme: Option<crate::cursor::Theme>,
    /// Every libinput device currently attached to the udev seat. Keeping
    /// the ref-counted handles lets config reload re-apply touchpad and
    /// per-device calibration settings without waiting for another hotplug.
    /// Always empty under winit.
    pub known_input_devices: Vec<smithay::reexports::input::Device>,
    /// `toggle-touchpad` state, reapplied to touchpads on hotplug and reload.
    pub touchpads_disabled: bool,
    /// Resolved libinput-device to live-output bindings. Rebuilt on device
    /// topology, output topology, and config changes so input events only do
    /// a hash lookup and clone an `Output` handle, with no per-event strings
    /// or geometry search.
    pub(crate) input_device_outputs:
        HashMap<smithay::reexports::input::Device, smithay::output::Output>,
    /// Laptop lid closed right now, per libinput's `Switch::Lid`
    /// (`SwitchState::On` = closed). Tracked separately from the
    /// configured `lid_close`/`lid_open` actions so an event whose state
    /// matches what we already have is a no-op -- libinput sometimes
    /// re-emits the current state after a suspend/resume cycle, and
    /// without this dedup that would re-fire the action every wake.
    /// Defaults to `false` (open); libinput does not report initial switch
    /// state at seat-assign time, so a lid already closed when TideWM
    /// starts won't be reflected here until the first real toggle. Same
    /// shape as `is_tablet_mode` below.
    pub is_lid_closed: bool,
    /// Device is in tablet mode right now, per libinput's
    /// `Switch::TabletMode` (`SwitchState::On` = tablet mode). Same
    /// dedup-vs-libinput-resume rationale as `is_lid_closed`.
    pub is_tablet_mode: bool,
}

impl Tide {
    /// Finds the topmost surface under `pos`, checking the same manually
    /// interleaved order used by `desktop_render_elements`: fullscreen,
    /// Overlay/Top, regular windows, then Bottom/Background.
    /// Walk up through `surface`'s parent chain and return the first
    /// ancestor (including `surface` itself) that has a pointer constraint
    /// registered for `pointer`. Constraints are typically created on the
    /// xdg-toplevel's main surface, but `surface_under` may return a
    /// subsurface of that toplevel (a popup, a sub-surface the client uses
    /// for its own cursor, etc.) -- this resolves the disconnect.
    ///
    /// Returns `None` if no constraint is found anywhere in the chain.
    pub(crate) fn root_with_constraint(
        &self,
        surface: &WlSurface,
        pointer: &PointerHandle<Tide>,
    ) -> Option<WlSurface> {
        let mut current = Some(surface.clone());
        while let Some(s) = current.clone() {
            let mut found: Option<WlSurface> = None;
            with_pointer_constraint(&s, pointer, |c| {
                if c.is_some() {
                    found = Some(s.clone());
                }
            });
            if let Some(root) = found {
                return Some(root);
            }
            current = get_parent(&s);
        }
        None
    }

    /// Walk up through `surface`'s parent chain and return its root
    /// (the topmost ancestor with no parent). Used to compare two surfaces
    /// for "same window" without caring whether either is a subsurface.
    pub(crate) fn surface_root(&self, surface: &WlSurface) -> Option<WlSurface> {
        let mut current = surface.clone();
        loop {
            match get_parent(&current) {
                Some(p) => current = p,
                None => return Some(current),
            }
        }
    }

    pub fn surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let output = self.output_for_point(pos)?;
        let output_geo = self.space.output_geometry(&output)?;

        // While locked, only the lock surface is hit-testable -- never the
        // windows/layers underneath, even if there is no lock surface yet
        // for this output (in which case there's simply nothing here).
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            let lock_surface = self.lock_surfaces.get(&output)?;
            let output_local = pos - output_geo.loc.to_f64();
            return under_from_surface_tree(
                lock_surface.wl_surface(),
                output_local,
                (0, 0),
                WindowSurfaceType::ALL,
            )
            .map(|(s, p)| (s, p.to_f64() + output_geo.loc.to_f64()));
        }

        self.fullscreen_surface_under(&output, pos)
            .or_else(|| {
                self.layer_surface_under(
                    &output,
                    output_geo,
                    pos,
                    &[WlrLayer::Overlay, WlrLayer::Top],
                )
            })
            .or_else(|| {
                if !self.spatial.hit_tests_through_space() {
                    self.render_placements(&output).and_then(|placements| {
                        placements
                            .into_iter()
                            .find_map(|placement| self.surface_under_placement(&placement, pos))
                    })
                } else {
                    // `Space::element_under` already returns the surface
                    // render location (`map location - geometry().loc`), so
                    // this branch needs no geometry correction.
                    self.space
                        .element_under(pos)
                        .and_then(|(window, location)| {
                            window
                                .surface_under(pos - location.to_f64(), WindowSurfaceType::ALL)
                                .map(|(s, p)| (s, (p + location).to_f64()))
                        })
                }
            })
            .or_else(|| {
                self.layer_surface_under(
                    &output,
                    output_geo,
                    pos,
                    &[WlrLayer::Bottom, WlrLayer::Background],
                )
            })
    }

    /// Topmost ordinary window and its current presentation location. Ocean
    /// resolves this through the same camera placement used by rendering;
    /// Classic keeps Smithay Space as the direct source.
    pub(crate) fn window_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(Window, Point<i32, Logical>)> {
        if self.spatial.hit_tests_through_space() {
            return self
                .space
                .element_under(pos)
                .map(|(window, location)| (window.clone(), location));
        }
        let output = self.output_for_point(pos)?;
        self.render_placements(&output)?
            .into_iter()
            .find_map(|placement| {
                let rect = self.placement_input_rect(&placement);
                let local = pos - rect.loc.to_f64();
                (local.x >= 0.0
                    && local.y >= 0.0
                    && local.x < rect.size.w as f64
                    && local.y < rect.size.h as f64)
                    .then(|| {
                        (
                            placement.window.clone(),
                            surface_origin(&placement.window, rect.loc),
                        )
                    })
            })
    }

    /// Where `pos` lands on `placement`'s window, in its root surface's
    /// coordinates, with the origin and scale the window is drawn at
    /// (`None` while a Scroll resize stretches it). `None` when `pos` misses
    /// the window and its popups.
    pub(super) fn placement_local_point(
        &self,
        placement: &crate::placement::PlacedWindow,
        pos: Point<f64, Logical>,
    ) -> Option<(Point<f64, Logical>, Option<ViewTransform>)> {
        let rect = self.placement_input_rect(placement);
        let scrolling =
            self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll);
        let (local, view_scale) = if scrolling {
            let geometry = placement.window.geometry();
            let scale_x = if geometry.size.w > 0 && rect.size.w > 0 {
                f64::from(rect.size.w) / f64::from(geometry.size.w)
            } else {
                1.0
            };
            let scale_y = if geometry.size.h > 0 && rect.size.h > 0 {
                f64::from(rect.size.h) / f64::from(geometry.size.h)
            } else {
                1.0
            };
            let resize_active = (scale_x - 1.0).abs() > 0.0001 || (scale_y - 1.0).abs() > 0.0001;
            if resize_active {
                let local = Point::from((
                    (pos.x - f64::from(rect.loc.x)) / scale_x + f64::from(geometry.loc.x),
                    (pos.y - f64::from(rect.loc.y)) / scale_y + f64::from(geometry.loc.y),
                ));
                (local, None)
            } else {
                let origin = surface_origin(&placement.window, rect.loc).to_f64();
                (pos - origin, Some((origin, 1.0)))
            }
        } else {
            let scale = placement.view_scale.max(0.05);
            let origin = surface_origin_for_view(&placement.window, rect.loc, scale);
            let local = Point::from(((pos.x - origin.x) / scale, (pos.y - origin.y) / scale));
            (local, Some((origin, scale)))
        };

        let bbox = placement.window.bbox_with_popups().to_f64();
        if local.x < bbox.loc.x
            || local.y < bbox.loc.y
            || local.x >= bbox.loc.x + bbox.size.w
            || local.y >= bbox.loc.y + bbox.size.h
        {
            return None;
        }
        Some((local, view_scale))
    }

    fn surface_under_placement(
        &self,
        placement: &crate::placement::PlacedWindow,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let (local, view_scale) = self.placement_local_point(placement, pos)?;
        let fallback_origin = view_scale.map(|(origin, _)| origin).unwrap_or(pos - local);
        placement
            .window
            .surface_under(local, WindowSurfaceType::ALL)
            .map(|(surface, point)| {
                let focus_origin = match view_scale {
                    Some((origin, scale)) => {
                        let dx = f64::from(point.x) * scale;
                        let dy = f64::from(point.y) * scale;
                        origin + Point::from((dx, dy))
                    }
                    None => pos - (local - point.to_f64()),
                };
                (surface, focus_origin)
            })
            // FitPlacement and resize animations can temporarily draw a
            // committed client buffer at a different compositor-owned size.
            // The visual rect is still authoritative for stacking: if the
            // client's stale surface tree misses here, focus the topmost root
            // instead of clicking through into a window underneath.
            .or_else(|| {
                placement
                    .window
                    .toplevel()
                    .map(|toplevel| (toplevel.wl_surface().clone(), fallback_origin))
            })
    }

    fn fullscreen_surface_under(
        &self,
        output: &Output,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        if !self.spatial.hit_tests_through_space() {
            return self.render_placements(output).and_then(|placements| {
                placements
                    .into_iter()
                    .filter(crate::placement::PlacedWindow::is_fullscreen)
                    .find_map(|placement| self.surface_under_placement(&placement, pos))
            });
        }
        self.space
            .elements_for_output(output)
            .rev()
            .filter(|window| {
                window
                    .toplevel()
                    .is_some_and(|toplevel| self.fullscreen.contains_key(toplevel.wl_surface()))
            })
            .find_map(|window| {
                let location = self.space.element_location(window)?;
                let origin = surface_origin(window, location);
                window
                    .surface_under(pos - origin.to_f64(), WindowSurfaceType::ALL)
                    .map(|(surface, point)| (surface, origin.to_f64() + point.to_f64()))
            })
    }

    fn layer_surface_under(
        &self,
        output: &Output,
        output_geo: Rectangle<i32, Logical>,
        pos: Point<f64, Logical>,
        layers: &[WlrLayer],
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let output_local = pos - output_geo.loc.to_f64();
        let map = layer_map_for_output(output);
        for kind in layers {
            for layer in map.layers_on(*kind).rev() {
                if self.unmapped_layer_surfaces.contains(layer.wl_surface()) {
                    continue;
                }
                let Some(layer_geo) = map.layer_geometry(layer) else {
                    continue;
                };
                if let Some((s, p)) = layer.surface_under(
                    output_local - layer_geo.loc.to_f64(),
                    WindowSurfaceType::ALL,
                ) {
                    return Some((
                        s,
                        p.to_f64() + layer_geo.loc.to_f64() + output_geo.loc.to_f64(),
                    ));
                }
            }
        }
        None
    }

    /// The layer surface (if any) whose bounds -- including its popups --
    /// contain `pos` at the frontmost rendered position. Resolving through
    /// `surface_under` is important: Bottom/Background layers must not steal
    /// input from a window rendered above them.
    pub(crate) fn layer_under_pointer(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<desktop::LayerSurface> {
        let output = self.output_for_point(pos)?;
        let (surface, _) = self.surface_under(pos)?;
        let map = layer_map_for_output(&output);
        map.layer_for_surface(&surface, WindowSurfaceType::ALL)
            .filter(|layer| !self.unmapped_layer_surfaces.contains(layer.wl_surface()))
            .cloned()
    }

    /// Prefer the output where the pointer is interacting with this exact
    /// toplevel (including one of its subsurfaces). This is intentionally
    /// stricter than merely using the pointer's output: click-to-focus users
    /// may leave the pointer on an unrelated monitor after focusing a window.
    pub(crate) fn pointer_output_for_surface(&self, surface: &WlSurface) -> Option<Output> {
        let pointer = self.seat.get_pointer()?;
        let focus = pointer.current_focus()?;
        if self.surface_root(&focus)? != self.surface_root(surface)? {
            return None;
        }
        let output = self.output_for_point(pointer.current_location())?;
        let geometry = self.space.output_geometry(&output)?;
        self.render_placements(&output)?
            .into_iter()
            .any(|placement| {
                placement
                    .surface()
                    .is_some_and(|candidate| candidate == surface)
                    && self.placement_input_rect(&placement).overlaps(geometry)
            })
            .then_some(output)
    }

    /// Retained window/camera focus, independent of focus-follows-mouse's
    /// preference for an unrelated pointer output. Also used by first-map
    /// `output = focused` rules while a launcher owns keyboard focus.
    pub(crate) fn focused_output(&self) -> Option<Output> {
        let intended_output = self.input.window_focus.as_ref().and_then(|surface| {
            self.pointer_output_for_surface(surface)
                .or_else(|| self.rendered_output_for_surface(surface))
                .or_else(|| {
                    self.spatial
                        .workspaces
                        .layout
                        .output_of(surface)
                        .and_then(|name| self.output_by_name(name))
                })
                .or_else(|| {
                    self.mapped_toplevel_window(surface)
                        .and_then(|window| self.output_for_window(&window))
                })
                .or_else(|| {
                    self.spatial
                        .workspaces
                        .floating_workspace
                        .get(surface)
                        .and_then(|tag| self.output_by_name(&tag.output))
                })
                .or_else(|| {
                    self.spatial
                        .ocean
                        .entry_output(surface)
                        .and_then(|name| self.output_by_name(name))
                })
        });
        let focused_output = self
            .seat
            .get_keyboard()
            .and_then(|k| k.current_focus())
            .and_then(|surface| {
                let root = self.surface_root(&surface)?;
                self.rendered_output_for_surface(&root)
            });
        intended_output.or(focused_output)
    }

    /// Requests ordinary window focus. The request becomes the retained
    /// window intent, while `reconcile_keyboard_focus` may temporarily give
    /// actual keyboard focus to a mapped Exclusive layer instead.
    pub(crate) fn focus_window(
        &mut self,
        surface: Option<WlSurface>,
        serial: smithay::utils::Serial,
    ) {
        self.focus_window_with_ripple(surface, serial, true, FocusOrigin::Navigation);
    }

    /// Focus caused by the pointer itself: hover (`focus_follows_mouse`), a
    /// press, a touch contact or a tablet tip. Scroll keeps its viewport
    /// still for these -- moving the strip out from under the pointer (or
    /// recentering it because `center_focused` is on) is not a navigation
    /// request, and a monitor change must not scroll the monitor just
    /// because the cursor crossed a neighbor's peek. Keyboard navigation,
    /// IPC activation and notifications still reveal through `focus_window`.
    pub(crate) fn focus_window_from_pointer(
        &mut self,
        surface: Option<WlSurface>,
        serial: smithay::utils::Serial,
    ) {
        self.focus_window_with_ripple(surface, serial, true, FocusOrigin::Pointer);
    }

    /// Gives a freshly mapped window focus without also treating that
    /// lifecycle step as a user-visible focus handoff. The map ripple is the
    /// single visual cue for this transaction; later pointer/keyboard focus
    /// changes continue through `focus_window` and animate normally.
    pub(crate) fn focus_window_on_map(
        &mut self,
        surface: Option<WlSurface>,
        serial: smithay::utils::Serial,
        animate_handoff: bool,
    ) {
        if let Some(surface) = surface.as_ref() {
            self.spatial.workspaces.layout.scroll.expect_open(surface);
        }
        self.focus_window_with_ripple(surface, serial, animate_handoff, FocusOrigin::Navigation);
    }

    /// Requests focus for an OnDemand/Exclusive layer selected by first map
    /// or click. Exclusive priority itself is derived globally; only an
    /// OnDemand target must be remembered as explicit intent.
    pub(crate) fn focus_layer(&mut self, surface: WlSurface, serial: smithay::utils::Serial) {
        if self.layer_keyboard_interactivity(&surface) == Some(KeyboardInteractivity::OnDemand) {
            self.input.on_demand_layer_focus = Some(surface);
        }
        self.reconcile_keyboard_focus(serial);
    }

    /// Recomputes actual seat focus from mapped state and applies XDG
    /// Activated in the same transaction. Priority is mapped Exclusive
    /// layer, valid OnDemand intent, valid visible window intent, then none.
    pub(crate) fn reconcile_keyboard_focus(&mut self, serial: smithay::utils::Serial) {
        if self
            .input
            .window_focus
            .as_ref()
            .is_some_and(|surface| !self.window_is_visible(surface))
        {
            self.input.window_focus = None;
        }
        if self
            .input
            .on_demand_layer_focus
            .as_ref()
            .is_some_and(|surface| {
                self.layer_keyboard_interactivity(surface) != Some(KeyboardInteractivity::OnDemand)
            })
        {
            self.input.on_demand_layer_focus = None;
        }

        // Locked takes absolute priority over everything else -- no window
        // or layer may hold keyboard focus while the session is locked,
        // even if none of them changed their own state. `None` here (no
        // lock surface registered yet) intentionally clears keyboard focus
        // entirely rather than falling through to the normal chain below.
        let resolved = if !matches!(self.session_lock, SessionLock::Unlocked) {
            self.lock_focus_target()
                .map(KeyboardFocusTarget::Lock)
                .unwrap_or(KeyboardFocusTarget::None)
        } else {
            self.exclusive_layer()
                .map(|layer| KeyboardFocusTarget::Layer(layer.wl_surface().clone()))
                .or_else(|| {
                    self.input
                        .on_demand_layer_focus
                        .clone()
                        .map(KeyboardFocusTarget::Layer)
                })
                .or_else(|| {
                    self.input
                        .window_focus
                        .clone()
                        .map(KeyboardFocusTarget::Window)
                })
                .unwrap_or(KeyboardFocusTarget::None)
        };

        self.release_popup_grab_if_focus_leaves(&resolved);

        let popup_keyboard_focus = self.input.popup_grab.as_ref().and_then(|popup| {
            let owns_keyboard = popup.has_keyboard_grab
                && !popup.grab.has_ended()
                && resolved.surface() == Some(&popup.root);
            owns_keyboard.then(|| popup.grab.current_grab()).flatten()
        });
        let seat_target = popup_keyboard_focus.or_else(|| resolved.surface().cloned());

        let seat_surface = self
            .seat
            .get_keyboard()
            .and_then(|keyboard| keyboard.current_focus());
        let focus_changed =
            resolved != self.input.keyboard_focus || seat_surface.as_ref() != seat_target.as_ref();

        let old_window = match &self.input.keyboard_focus {
            KeyboardFocusTarget::Window(surface) => Some(surface.clone()),
            _ => None,
        };
        let new_window = match &resolved {
            KeyboardFocusTarget::Window(surface) => Some(surface.clone()),
            _ => None,
        };

        // Commit the target before mirroring activation to wlr-toplevel state.
        self.input.keyboard_focus = resolved;

        let mut activation_changed = false;
        if old_window != new_window {
            // Capture the focus target for the IPC event before the
            // `if let Some(surface) = new_window` block below moves it.
            let new_window_for_event = new_window.clone();
            // Per-window keyboard layout (`input { track_layout = window }`):
            // the window losing focus remembers the active layout group and
            // the window gaining focus restores its own (the first layout
            // when it never saved one). Applied with keyboard focus cleared
            // and before the `keyboard.set_focus` below -- the ordering niri
            // uses -- so the leaving client never receives a modifiers event
            // for the new group, and the entering one gets Enter with
            // modifiers already matching its restored layout.
            if self.config.input.track_layout == TrackLayout::Window {
                if let Some(target) =
                    self.window_layout_transition(&old_window, new_window.as_ref())
                {
                    if let Some(keyboard) = self.seat.get_keyboard() {
                        keyboard.set_focus(self, None, serial);
                        keyboard.with_xkb_state(self, |mut context| {
                            context.set_layout(Layout(target));
                        });
                        self.notify_keyboard_layout_changed();
                    }
                }
            }
            if let Some(surface) = old_window {
                activation_changed |= self.set_window_activated(&surface, false);
                self.refresh_wlr_toplevel_state(&surface);
            }
            if let Some(surface) = new_window {
                activation_changed |= self.set_window_activated(&surface, true);
                self.refresh_wlr_toplevel_state(&surface);
                self.note_depth_attention(&surface);
                if self.urgent.remove(&surface) {
                    if let Some(depth) = self.render.windows.window_depths.get_mut(&surface) {
                        depth.visual_changed();
                    }
                    // Mirrors `mark_urgent`'s own refresh on the way in --
                    // a rule keyed on `urgent = true` must stop applying
                    // the moment urgency clears, not linger until reload.
                    self.refresh_window_opacity_and_glass_for(&surface);
                    self.emit_ipc_event(crate::ipc::IpcEvent::UrgentChanged {
                        surface: surface.clone(),
                        urgent: false,
                    });
                }
                self.input.focus_recent.retain(|s| s != &surface);
                self.input.focus_recent.insert(0, surface.clone());
                if !self.input.cycling_focus {
                    self.input.focus_history.retain(|s| s != &surface);
                    self.input.focus_history.insert(0, surface);
                }
            }
            // Focus handoff between two real windows (or window -> none).
            // `reconcile_keyboard_focus` is called from many paths -- focus
            // authority, popup grab release, layer-surface interactivity
            // changes, workspace switches, window map -- all of which are
            // exactly the transitions a bar widget wants to know about.
            self.emit_ipc_event(crate::ipc::IpcEvent::FocusChanged {
                surface: new_window_for_event,
            });
            self.physics.buoyancy_dirty = true;
        }

        if let Some(keyboard) = self.seat.get_keyboard() {
            if keyboard.current_focus() != seat_target {
                keyboard.set_focus(self, seat_target, serial);
            }
        }
        if focus_changed || activation_changed {
            self.request_redraw();
        }
    }

    /// Reads and updates the per-window saved layouts for one focus
    /// transition under `input { track_layout = window }`: stores the
    /// active group for `old_window` (whenever a window loses focus, to a
    /// window, a layer surface or empty focus alike), then returns the
    /// group to restore for `new_window`. `None` when there is nothing to
    /// apply: no window is gaining focus (going to a layer or to nothing
    /// keeps the current layout), or the new window's group -- saved, or
    /// the first layout for a first focus -- is already active.
    fn window_layout_transition(
        &mut self,
        old_window: &Option<WlSurface>,
        new_window: Option<&WlSurface>,
    ) -> Option<u32> {
        let keyboard = self.seat.get_keyboard()?;
        let (current, num_layouts) = keyboard.with_xkb_state(self, |context| {
            let xkb = context.xkb().lock().unwrap();
            (xkb.active_layout().0, xkb.layouts().count() as u32)
        });
        if let Some(surface) = old_window {
            with_states(surface, |data| {
                let cell = data
                    .data_map
                    .get_or_insert::<SavedLayout, _>(Default::default);
                cell.0.set(current);
            });
        }
        // No window gaining focus (a layer surface, the lock screen or empty
        // focus): keep whatever layout is active.
        let new_window = new_window?;
        let saved = with_states(new_window, |data| {
            data.data_map.get::<SavedLayout>().map(|cell| cell.0.get())
        });
        layout_to_apply(saved, current, num_layouts)
    }

    /// Ends a popup grab when logical focus moves away from its root. The
    /// pointer grab is released from a calloop idle so this remains safe if a
    /// future focus path originates inside a pointer-grab callback.
    fn release_popup_grab_if_focus_leaves(&mut self, target: &KeyboardFocusTarget) {
        let leaving =
            self.input.popup_grab.as_ref().is_some_and(|popup| {
                popup.has_keyboard_grab && target.surface() != Some(&popup.root)
            });
        if !leaving {
            return;
        }

        self.release_popup_grab();
    }

    pub(super) fn release_popup_grab(&mut self) {
        let Some(mut popup) = self.input.popup_grab.take() else {
            return;
        };
        let grab_serial = popup.grab.serial();
        let previous_serial = popup.grab.previous_serial();
        popup.grab.ungrab(PopupUngrabStrategy::All);

        if let Some(keyboard) = self.seat.get_keyboard() {
            let owns_grab = keyboard.has_grab(grab_serial)
                || previous_serial.is_some_and(|serial| keyboard.has_grab(serial));
            if owns_grab {
                keyboard.unset_grab(self);
            }
        }

        let serial = SERIAL_COUNTER.next_serial();
        let time = smithay::backend::input::InputTime::now();
        self.loop_handle.insert_idle(move |state| {
            let Some(pointer) = state.seat.get_pointer() else {
                return;
            };
            let owns_grab = pointer.has_grab(grab_serial)
                || previous_serial.is_some_and(|serial| pointer.has_grab(serial));
            if owns_grab {
                state.dispatch_ending_pointer_grab(&pointer, |state| {
                    pointer.unset_grab(state, serial, time);
                });
            }
        });
    }

    fn release_popup_grab_for_root(&mut self, root: &WlSurface) {
        if self
            .input
            .popup_grab
            .as_ref()
            .is_some_and(|popup| &popup.root == root)
        {
            self.release_popup_grab();
        }
    }

    /// Removes a bufferless popup from the active grab without discarding a
    /// still-mapped parent menu. A null-buffer commit keeps the xdg_popup
    /// role alive, so Smithay's resource-lifetime cleanup cannot perform this
    /// transition for us. Only the topmost popup can be removed from a valid
    /// nested grab; if a client unmaps a non-topmost ancestor, dismiss the
    /// whole chain rather than retain focus on an invisible hierarchy.
    pub(crate) fn unmap_popup_grab(&mut self, surface: &WlSurface, root: Option<&WlSurface>) {
        if root.is_none()
            || self
                .input
                .popup_grab
                .as_ref()
                .is_none_or(|popup| Some(&popup.root) != root)
        {
            return;
        }
        let Some(mut popup) = self.input.popup_grab.take() else {
            return;
        };
        let topmost = popup.grab.current_grab();
        let strategy = if topmost.as_ref() == Some(surface) {
            PopupUngrabStrategy::Topmost
        } else {
            PopupUngrabStrategy::All
        };
        popup.grab.ungrab(strategy);
        self.input.popup_grab = Some(popup);
        self.refresh_popup_grab();
        self.reconcile_keyboard_focus(SERIAL_COUNTER.next_serial());
    }

    /// Drops completed popup-grab bookkeeping after `PopupManager::cleanup`
    /// and restores both input devices to the centralized root focus.
    pub(crate) fn refresh_popup_grab(&mut self) {
        let ended = self
            .input
            .popup_grab
            .as_ref()
            .is_some_and(|popup| popup.grab.has_ended());
        if !ended {
            return;
        }

        let popup = self.input.popup_grab.take().unwrap();
        let grab_serial = popup.grab.serial();
        let previous_serial = popup.grab.previous_serial();
        let serial = SERIAL_COUNTER.next_serial();
        let time = smithay::backend::input::InputTime::now();
        if let Some(pointer) = self.seat.get_pointer() {
            let owns_grab = pointer.has_grab(grab_serial)
                || previous_serial.is_some_and(|candidate| pointer.has_grab(candidate));
            if owns_grab {
                self.dispatch_ending_pointer_grab(&pointer, |state| {
                    pointer.unset_grab(state, serial, time);
                });
            }
        }
        self.reconcile_keyboard_focus(serial);
    }

    /// Returns whether a popup rooted at `root` may grab and, if so, whether
    /// it should install a keyboard grab in addition to the pointer grab.
    /// Ordinary windows and keyboard-interactive layers must already own
    /// logical focus; a mapped `KeyboardInteractivity::None` layer is allowed
    /// a pointer-only menu grab.
    pub(crate) fn popup_grab_policy(&self, root: &WlSurface) -> Option<bool> {
        if self.mapped_toplevel_window(root).is_some() {
            return matches!(&self.input.keyboard_focus, KeyboardFocusTarget::Window(surface) if surface == root)
                .then_some(true);
        }

        match self.layer_keyboard_interactivity(root)? {
            KeyboardInteractivity::None => Some(false),
            KeyboardInteractivity::OnDemand | KeyboardInteractivity::Exclusive => {
                matches!(&self.input.keyboard_focus, KeyboardFocusTarget::Layer(surface) if surface == root)
                    .then_some(true)
            }
        }
    }

    /// The ordinary window that owns logical WM focus. During an xdg-popup
    /// keyboard grab the real seat focus is a descendant popup surface, but
    /// compositor actions and IPC must continue to address its root window.
    pub(crate) fn focused_window_surface(&self) -> Option<WlSurface> {
        match &self.input.keyboard_focus {
            KeyboardFocusTarget::Window(surface) => Some(surface.clone()),
            KeyboardFocusTarget::None
            | KeyboardFocusTarget::Layer(_)
            | KeyboardFocusTarget::Lock(_) => None,
        }
    }

    /// The surface actually holding keyboard focus right now, whatever its
    /// role (window, layer, lock surface). `input.rs`'s shortcuts-inhibit
    /// gate needs the real focused surface -- an inhibitor registered by a
    /// VM client sits on its toplevel, and `focused_window_surface`'s
    /// window-only view would miss the layer case -- but can't match on
    /// the private `KeyboardFocusTarget` itself.
    pub(crate) fn keyboard_focused_surface(&self) -> Option<&WlSurface> {
        match &self.input.keyboard_focus {
            KeyboardFocusTarget::Window(surface)
            | KeyboardFocusTarget::Layer(surface)
            | KeyboardFocusTarget::Lock(surface) => Some(surface),
            KeyboardFocusTarget::None => None,
        }
    }

    /// Smithay's `WlPointer` converts a logical pointer location into client
    /// coordinates with the client's `client_scale`. Ocean's camera zoom is a
    /// compositor-side scale, so a one-unit logical motion over a window at
    /// zoom 2 must arrive as 0.5 client units. Use the inverse camera zoom as
    /// a temporary client scale while delivering the event; surface commits
    /// run after this event handler returns, so the scale cannot leak into
    /// rendering or damage bookkeeping.
    fn pointer_client_scale_for_surface(&self, surface: &WlSurface) -> Option<f64> {
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
            return None;
        }
        let root = self.surface_root(surface)?;
        let output = self.rendered_output_for_surface(&root)?;
        if self.fullscreen.contains_key(&root) || self.maximized.contains_key(&root) {
            return Some(1.0);
        }
        if let Some(scale) = self.spatial.ocean.screen_pin_view_scale(&root) {
            return Some(scale);
        }
        Some(self.spatial.ocean.camera(&output.name()).zoom.max(0.05))
    }

    fn set_pointer_client_scale(&self, surface: &WlSurface, scale: f64) -> Option<f64> {
        let client = self.display_handle.get_client(surface.id()).ok()?;
        let state = client.get_data::<ClientState>()?;
        let previous = state.compositor_state.client_scale();
        state.compositor_state.set_client_scale(scale);
        Some(previous)
    }

    /// The camera scale used for pointer coordinates on `surface`, or 1.0
    /// outside Ocean. Constraint regions live in client coordinates and need
    /// the same inverse transform as pointer motion.
    pub(crate) fn pointer_view_scale_for_surface(&self, surface: &WlSurface) -> f64 {
        self.pointer_client_scale_for_surface(surface)
            .unwrap_or(1.0)
    }

    /// Temporarily apply Ocean's inverse camera scale to the client that owns
    /// `surface`. Returns the previous client scale for restoration. `None`
    /// means the client already needs no transform (Classic/Scroll, fullscreen,
    /// or an unscaled placement).
    pub(crate) fn apply_pointer_client_scale(&self, surface: &WlSurface) -> Option<f64> {
        let view_scale = self.pointer_client_scale_for_surface(surface)?;
        let client_scale = client_scale_for_view_scale(view_scale)?;
        self.set_pointer_client_scale(surface, client_scale)
    }

    pub(crate) fn restore_pointer_client_scale(&self, surface: &WlSurface, previous: f64) {
        let Ok(client) = self.display_handle.get_client(surface.id()) else {
            return;
        };
        let Some(state) = client.get_data::<ClientState>() else {
            return;
        };
        state.compositor_state.set_client_scale(previous);
    }

    /// Queue a pointer-target refresh after a camera change. The refresh
    /// reads the pointer handle, so it must run outside a grab callback.
    pub(crate) fn queue_pointer_focus_refresh(&self) {
        self.loop_handle.insert_idle(|state| {
            state.refresh_pointer_focus();
        });
    }

    /// Re-resolves enter/leave at the current pointer location after the
    /// surface stack changes without physical motion. Also clamps that
    /// location into the live output union first: an output-management
    /// change or a disconnect can shrink, move, or remove the output the
    /// pointer was last over, and nothing else re-validates its stored
    /// position outside of a real subsequent motion event.
    pub(crate) fn refresh_pointer_focus(&mut self) {
        if self
            .seat
            .get_pointer()
            .is_none_or(|pointer| pointer.is_grabbed())
        {
            return;
        }
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let pos = self.clamp_to_outputs(pointer.current_location());
        let under = self
            .surface_under(pos)
            .filter(|(surface, _)| !self.depth_blocks_pointer(surface));
        // A locked pointer (wp_pointer_constraints) tells its client that only
        // relative motion follows until the lock ends. While the locked
        // surface is still under the pointer, re-sending the frozen lock
        // position would arrive as a warp, and games turn the distance from
        // where they assume the cursor is into a camera jump. Refresh only
        // when something else is now under the pointer; that leave ends the
        // lock as the protocol requires.
        if self.pointer_is_locked() {
            let locked_root = pointer
                .current_focus()
                .and_then(|focus| self.surface_root(&focus));
            let under_root = under
                .as_ref()
                .and_then(|(surface, _)| self.surface_root(surface));
            if locked_root.is_some() && locked_root == under_root {
                return;
            }
        }
        // Skip a position the client already has. Xwayland posts a frame
        // holding only an absolute motion on a different X device than the
        // wheel, and Chromium-based X11 clients (Steam, Electron) drop the
        // next scroll step after each device switch. Smithay's focus must
        // still be that surface: a grab that sent the client a leave, or a
        // click grab that kept another surface, has changed what it knows.
        // A clamped position must still reach Smithay, even when the client
        // would hear the same surface-local position (the window moved by
        // the same offset).
        if let Some(hit) = under.as_ref() {
            if pos == pointer.current_location()
                && pointer.current_focus().as_ref() == Some(&hit.0)
                && self.input.pointer_contents
                    == Some(self.pointer_contents(pos, hit, pointer.last_enter()))
            {
                return;
            }
        }
        self.send_pointer_motion(
            &pointer,
            under,
            pos,
            smithay::backend::input::InputTime::now(),
        );
        pointer.frame(self);
    }

    /// The preferred scale last sent to an xwayland-satellite `surface`
    /// through `wp_fractional_scale`, if satellite bound it. Native Wayland
    /// clients do not cache scale on enter, so they always get `None`.
    fn preferred_fractional_scale(&self, surface: &WlSurface) -> Option<f64> {
        if !self.is_xwayland_surface(surface) {
            return None;
        }
        smithay::wayland::compositor::with_states(surface, |states| {
            states.data_map.get::<FractionalScaleBound>()?;
            with_fractional_scale(states, |fractional| fractional.preferred_scale())
        })
    }

    /// What a `wl_pointer.motion` at `location` tells the client of the
    /// surface hit by `under`.
    fn pointer_contents(
        &self,
        location: Point<f64, Logical>,
        (surface, origin): &(WlSurface, Point<f64, Logical>),
        enter: Option<smithay::utils::Serial>,
    ) -> PointerContents {
        PointerContents {
            surface: surface.downgrade(),
            local: location - *origin,
            view_scale: self.pointer_view_scale_for_surface(surface),
            preferred_scale: self.preferred_fractional_scale(surface),
            toplevel: self.pointer_toplevel(surface),
            enter,
        }
    }

    /// `PointerContents::toplevel` for `surface`: only xwayland-satellite
    /// surfaces with `wp_fractional_scale` need the re-enter, so native
    /// clients get `None`.
    fn pointer_toplevel(&self, surface: &WlSurface) -> Option<PointerToplevel> {
        self.preferred_fractional_scale(surface)?;
        let window = self.mapped_toplevel_window(&self.surface_root(surface)?)?;
        let (fullscreen, maximized) = window.toplevel()?.with_committed_state(|state| {
            state.map_or((false, false), |state| {
                (
                    state.states.contains(xdg_toplevel::State::Fullscreen),
                    state.states.contains(xdg_toplevel::State::Maximized),
                )
            })
        });
        Some((window.geometry().size, fullscreen, maximized))
    }

    /// The toplevel `root` committed. If the pointer is on an
    /// xwayland-satellite window whose size or fullscreen/maximized state
    /// changed since the enter, queue one refresh so `send_pointer_motion`
    /// enters it again. Like niri's `maybe_update_pointer_focus`, this
    /// re-resolves only after a real change; a grab or a pointer lock waits
    /// for real motion instead.
    pub(crate) fn queue_pointer_reenter_on_toplevel_change(&self, root: &WlSurface) {
        if !self.is_xwayland_surface(root) {
            return;
        }
        let Some(contents) = self.input.pointer_contents.as_ref() else {
            return;
        };
        let Some(entered) = contents.toplevel else {
            return;
        };
        let Ok(surface) = contents.surface.upgrade() else {
            return;
        };
        if self.surface_root(&surface).as_ref() != Some(root)
            || self.pointer_toplevel(&surface) == Some(entered)
            || self
                .seat
                .get_pointer()
                .is_none_or(|pointer| pointer.is_grabbed())
            || self.pointer_is_locked()
        {
            return;
        }
        self.queue_pointer_focus_refresh();
    }

    /// Sends `wl_pointer.motion` (no frame) to whatever is `under`
    /// `location`, in that client's coordinates, and records what it told
    /// the client so `refresh_pointer_focus` does not repeat it. Every
    /// motion that carries a focus goes through here.
    pub(crate) fn send_pointer_motion(
        &mut self,
        pointer: &PointerHandle<Self>,
        under: Option<(WlSurface, Point<f64, Logical>)>,
        location: Point<f64, Logical>,
        time: smithay::backend::input::InputTime,
    ) {
        let under = under.filter(|(surface, _)| !self.depth_blocks_pointer(surface));
        let grabbed = pointer.is_grabbed();
        // xwayland-satellite entered this surface at another preferred scale
        // (it changed while the pointer stayed inside, or arrived only after
        // the enter), or its window has since resized or changed fullscreen or
        // maximized state. Leave first so the motion below is a fresh enter
        // that carries the current scale; xwayland-satellite only reads it
        // there.
        if let (false, Some((surface, _)), Some(previous)) = (
            grabbed,
            under.as_ref(),
            self.input.pointer_contents.as_ref(),
        ) {
            if pointer.current_focus().as_ref() == Some(surface)
                && previous.surface == surface.downgrade()
                && previous.enter == pointer.last_enter()
                && self.is_xwayland_surface(surface)
                && (previous.preferred_scale != self.preferred_fractional_scale(surface)
                    || previous.toplevel != self.pointer_toplevel(surface))
            {
                pointer.motion(
                    self,
                    None,
                    &MotionEvent {
                        location,
                        serial: SERIAL_COUNTER.next_serial(),
                        time,
                    },
                );
                pointer.frame(self);
            }
        }
        let focus_surface = under.as_ref().map(|(surface, _)| surface.clone());
        // A grab decides what the client hears (a click grab keeps the
        // pressed surface and its origin from the press), so record nothing.
        let record = under.clone().filter(|_| !grabbed);
        let previous = focus_surface
            .as_ref()
            .and_then(|surface| self.apply_pointer_client_scale(surface));
        pointer.motion(
            self,
            under,
            &MotionEvent {
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        if let (Some(surface), Some(previous)) = (focus_surface.as_ref(), previous) {
            self.restore_pointer_client_scale(surface, previous);
        }
        let enter = pointer.last_enter();
        self.input.pointer_contents =
            record.map(|hit| self.pointer_contents(location, &hit, enter));
    }

    /// Runs `dispatch`, which may end a pointer grab. Smithay then restores
    /// the pointer focus and sends that surface the pointer position itself,
    /// outside `send_pointer_motion`, so Ocean's camera scale is applied
    /// around the dispatch in the same way. If the client last heard this
    /// position (nothing moved during the grab), the restore told it the
    /// same thing again and the record stays true under the new enter
    /// serial. Otherwise the record is dropped and the next refresh resends.
    pub(crate) fn dispatch_ending_pointer_grab<R>(
        &mut self,
        pointer: &PointerHandle<Self>,
        dispatch: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if !pointer.is_grabbed() {
            return dispatch(self);
        }
        let recorded = self
            .input
            .pointer_contents
            .as_ref()
            .and_then(|contents| contents.surface.upgrade().ok());
        // Smithay restores the focus of the last motion: the recorded
        // surface when nothing moved, otherwise whatever is under the
        // pointer now.
        let target = recorded.clone().or_else(|| {
            self.surface_under(pointer.current_location())
                .filter(|(surface, _)| !self.depth_blocks_pointer(surface))
                .map(|(surface, _)| surface)
        });
        let previous = target
            .as_ref()
            .and_then(|surface| self.apply_pointer_client_scale(surface));
        let result = dispatch(self);
        if let (Some(surface), Some(previous)) = (target.as_ref(), previous) {
            self.restore_pointer_client_scale(surface, previous);
        }
        if !pointer.is_grabbed() {
            let still_true = recorded.as_ref().is_some_and(|surface| {
                pointer.current_focus().as_ref() == Some(surface)
                    && self
                        .input
                        .pointer_contents
                        .as_ref()
                        .is_some_and(|contents| {
                            contents.view_scale == self.pointer_view_scale_for_surface(surface)
                        })
            });
            if still_true {
                if let Some(contents) = self.input.pointer_contents.as_mut() {
                    contents.enter = pointer.last_enter();
                }
            } else {
                self.input.pointer_contents = None;
            }
        }
        result
    }

    /// The retained visible window underneath any layer focus. Used only for
    /// placement policy, not user actions against the currently focused
    /// client.
    pub(crate) fn intended_window_surface(&self) -> Option<WlSurface> {
        self.input.window_focus.clone()
    }

    /// Applies XDG Activated to one tracked role. Looking through the
    /// layout/floating registries (via `mapped_toplevel_window`) keeps this
    /// correct for a protocol-mapped window on an inactive workspace without
    /// turning every animated layer commit into an O(window-count) sweep.
    fn set_window_activated(&mut self, surface: &WlSurface, activated: bool) -> bool {
        let mapped = !self.unmapped_toplevels.contains_key(surface);
        let window = self
            .unmapped_toplevels
            .get(surface)
            .cloned()
            .or_else(|| self.mapped_toplevel_window(surface));
        let Some(window) = window else { return false };
        let Some(toplevel) = window.toplevel() else {
            return false;
        };
        let changed = window.set_activated(activated && mapped);
        if changed && mapped && toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
        changed
    }

    /// Whether `surface` currently holds keyboard focus. `KeyboardFocusTarget`
    /// is private to this module, so this is the query surface for callers
    /// elsewhere (`handlers/xdg_shell.rs`'s wlr-foreign-toplevel state
    /// mirroring) that need it without exposing the enum itself.
    pub(crate) fn is_window_activated(&self, surface: &WlSurface) -> bool {
        matches!(&self.input.keyboard_focus, KeyboardFocusTarget::Window(s) if s == surface)
    }

    pub(crate) fn window_is_visible(&self, surface: &WlSurface) -> bool {
        self.space
            .elements()
            .any(|window| is_window(window, surface))
    }

    fn layer_keyboard_interactivity(&self, surface: &WlSurface) -> Option<KeyboardInteractivity> {
        if self.unmapped_layer_surfaces.contains(surface) {
            return None;
        }
        self.space.outputs().find_map(|output| {
            let map = layer_map_for_output(output);
            map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                .map(|layer| layer.cached_state().keyboard_interactivity)
        })
    }

    /// The output under the pointer.
    pub(crate) fn pointer_output(&self) -> Option<Output> {
        self.seat
            .get_pointer()
            .and_then(|pointer| self.output_for_point(pointer.current_location()))
    }

    /// Selects a deterministic ordinary-window fallback after the current
    /// focus owner disappears. Pointer intent wins when focus-follows-mouse
    /// is enabled; then the topmost visible window on the preferred output,
    /// then the topmost visible window anywhere.
    pub(crate) fn repair_keyboard_focus(
        &mut self,
        preferred_output: Option<&str>,
        serial: smithay::utils::Serial,
    ) {
        if self
            .input
            .window_focus
            .as_ref()
            .is_some_and(|surface| !self.window_is_visible(surface))
        {
            self.input.window_focus = None;
        }
        if self
            .input
            .on_demand_layer_focus
            .as_ref()
            .is_some_and(|surface| {
                self.layer_keyboard_interactivity(surface) != Some(KeyboardInteractivity::OnDemand)
            })
        {
            self.input.on_demand_layer_focus = None;
        }

        if self.input.window_focus.is_none() && self.config.input.focus_follows_mouse {
            if let Some(pos) = self
                .seat
                .get_pointer()
                .map(|pointer| pointer.current_location())
            {
                if self.layer_under_pointer(pos).is_none() {
                    if let Some(surface) = self.window_at_layout_position(pos) {
                        self.input.window_focus = Some(surface);
                    }
                }
            }
        }

        if self.input.window_focus.is_none() {
            if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
                self.input.window_focus = self.topmost_ocean_surface(preferred_output);
            } else {
                self.refresh_space();
                // Like niri's activate-previous-column on removal: return to
                // the most recently used window on that output before falling
                // back to stacking order.
                let recent = preferred_output.and_then(|output_name| {
                    self.input
                        .focus_history
                        .iter()
                        .find(|surface| {
                            self.window_is_visible(surface)
                                && self
                                    .rendered_output_for_surface(surface)
                                    .is_some_and(|output| output.name() == output_name)
                        })
                        .cloned()
                });
                self.input.window_focus = recent.or_else(|| {
                    preferred_output
                        .and_then(|output_name| {
                            self.space
                                .elements()
                                .rev()
                                .find(|window| {
                                    self.output_for_window(window)
                                        .is_some_and(|output| output.name() == output_name)
                                })
                                .and_then(|window| {
                                    window
                                        .toplevel()
                                        .map(|toplevel| toplevel.wl_surface().clone())
                                })
                        })
                        .or_else(|| {
                            self.space.elements().rev().find_map(|window| {
                                window
                                    .toplevel()
                                    .map(|toplevel| toplevel.wl_surface().clone())
                            })
                        })
                });
            }
        }
        self.reconcile_keyboard_focus(serial);
    }

    /// Repairs Ocean focus after an output disappears. `Space` retains every
    /// Ocean window as a world/input cache, including windows that no
    /// surviving camera can see, so ordinary mapped-state checks are not
    /// sufficient here.
    pub(crate) fn repair_keyboard_focus_after_output_change(
        &mut self,
        preferred_output: Option<&str>,
        serial: smithay::utils::Serial,
    ) {
        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
            && self
                .input
                .window_focus
                .as_ref()
                .is_some_and(|surface| self.rendered_output_for_surface(surface).is_none())
        {
            self.input.window_focus = None;
        }
        self.repair_keyboard_focus(preferred_output, serial);
    }

    /// Drops a destroyed/unmapped window from retained focus intent before
    /// choosing a fallback. If an Exclusive layer currently owns the seat,
    /// this still repairs the window that should be restored underneath it.
    pub(crate) fn forget_window_focus(&mut self, surface: &WlSurface) {
        self.spatial.workspaces.layout.scroll.forget(surface);
        self.spatial
            .workspaces
            .layout
            .scroll
            .prune(&self.spatial.workspaces.layout.populated_workspaces());
        self.release_popup_grab_for_root(surface);
        if self.input.window_focus.as_ref() == Some(surface) {
            self.input.window_focus = None;
        }
    }

    /// Drops an unmapped/destroyed OnDemand layer from retained focus
    /// intent. Exclusive focus is derived from mapped layer state and needs
    /// no separate bookkeeping here.
    pub(crate) fn forget_layer_focus(&mut self, surface: &WlSurface) {
        self.release_popup_grab_for_root(surface);
        if self.input.on_demand_layer_focus.as_ref() == Some(surface) {
            self.input.on_demand_layer_focus = None;
        }
    }

    /// Pushes `output`'s fractional scale to every surface in `window`'s
    /// tree that bound wp_fractional_scale. Cheap to call from placement
    /// paths: Smithay only emits the protocol event when the value
    /// actually changes.
    pub(crate) fn set_window_fractional_scale(&self, window: &Window, output: &Output) {
        let scale = output.current_scale().fractional_scale();
        let mut changed = false;
        window.with_surfaces(|_, states| {
            with_fractional_scale(states, |fractional| {
                changed |= fractional.preferred_scale() != Some(scale);
                fractional.set_preferred_scale(scale);
            });
        });
        // xwayland-satellite under a still pointer must be entered again to
        // see the new scale (see `PointerContents::preferred_scale`).
        if changed
            && window
                .toplevel()
                .is_some_and(|toplevel| self.is_xwayland_surface(toplevel.wl_surface()))
        {
            self.queue_pointer_focus_refresh();
        }
    }

    /// `surface`, under `root`, bound `wp_fractional_scale` and got its first
    /// preferred scale. A pointer already on `root` entered while
    /// xwayland-satellite still had its default scale, so enter it again.
    pub(crate) fn fractional_scale_bound(&self, surface: &WlSurface, root: &WlSurface) {
        if !self.is_xwayland_surface(surface) {
            return;
        }
        smithay::wayland::compositor::with_states(surface, |states| {
            states.data_map.insert_if_missing(|| FractionalScaleBound);
        });
        let pointer_root = self
            .seat
            .get_pointer()
            .and_then(|pointer| pointer.current_focus())
            .and_then(|focus| self.surface_root(&focus));
        if pointer_root.as_ref() == Some(root) {
            self.queue_pointer_focus_refresh();
        }
    }

    /// Same as `set_window_fractional_scale` for a layer-shell surface.
    pub(crate) fn set_layer_fractional_scale(
        &self,
        layer: &desktop::LayerSurface,
        output: &Output,
    ) {
        let scale = output.current_scale().fractional_scale();
        layer.with_surfaces(|_, states| {
            with_fractional_scale(states, |fractional| {
                fractional.set_preferred_scale(scale);
            });
        });
    }

    /// Refreshes mapped layer surfaces after their output's live scale changes.
    pub(crate) fn refresh_layer_fractional_scales(&self, output: &Output) {
        for layer in layer_map_for_output(output).layers() {
            self.set_layer_fractional_scale(layer, output);
        }
    }

    /// Reassigns keyboard focus to the first mapped window on `output_name`,
    /// or clears focus if there is none -- `unmap_elem` never touches
    /// keyboard focus itself, so without this a window that was just hidden
    /// (workspace switch, or moved to another workspace) would stay
    /// "focused" while mapped nowhere. Shared by `switch_workspace` and
    /// `move_to_workspace`, whose "leaving the visible workspace" cases are
    /// otherwise identical.
    pub(super) fn refocus_after_hide(&mut self, output_name: &str) {
        // `Space::outputs_for_element` (which `output_for_window` below
        // uses) reads a per-element cache that's normally kept fresh by
        // each backend's render loop calling `space.refresh()` once a
        // frame -- but that hasn't run yet since whatever `map_element`/
        // `unmap_elem` calls preceded this, so without an explicit refresh
        // here it would see stale cache data. Cheap and idempotent to call
        // an extra time (it no-ops unless something actually changed).
        self.refresh_space();

        // Scroll leaves the outgoing workspace's windows mapped, so a window
        // can be in `Space` on this output and still be hidden.
        let on_output = |w: &Window| {
            self.output_for_window(w)
                .is_some_and(|o| o.name() == output_name)
                && !w
                    .toplevel()
                    .is_some_and(|t| self.on_hidden_workspace(t.wl_surface()))
        };
        // The last window the user focused here wins. Stacking order is only
        // a fallback: Scroll re-maps columns in strip order, so the topmost
        // element is the last column, not the one the user was on.
        let remembered = self.input.focus_history.iter().find(|surface| {
            self.space
                .elements()
                .find(|w| w.toplevel().is_some_and(|t| t.wl_surface() == *surface))
                .is_some_and(on_output)
        });
        let next_focus = remembered.cloned().or_else(|| {
            self.space
                .elements()
                .rev()
                .find(|w| on_output(w))
                .and_then(|w| w.toplevel())
                .map(|t| t.wl_surface().clone())
        });
        self.focus_window(next_focus, SERIAL_COUNTER.next_serial());
    }

    /// Current XKB layout group and every layout name in the keymap, for
    /// `tidectl keyboard-layouts` (also niri's `keyboard-layouts` shape:
    /// `current_idx` is zero-based).
    pub fn keyboard_layouts(&mut self) -> Option<(u32, Vec<String>)> {
        let keyboard = self.seat.get_keyboard()?;
        Some(keyboard.with_xkb_state(self, |context| {
            let xkb = context.xkb().lock().unwrap();
            (
                xkb.active_layout().0,
                xkb.layouts()
                    .map(|layout| xkb.layout_name(layout).to_string())
                    .collect(),
            )
        }))
    }

    /// The configured `xkb_layout` codes (`us,ru,es` -> `[us, ru, es]`),
    /// positionally matching `keyboard_layouts()`'s names.
    pub fn keyboard_layout_codes(&self) -> Vec<String> {
        self.config
            .input
            .xkb_layout
            .split(',')
            .map(|code| code.trim().to_string())
            .filter(|code| !code.is_empty())
            .collect()
    }

    /// Broadcasts `layout-changed` when the active group (or the layout
    /// list) differs from the last announced one. Called after keyboard
    /// input and after `switch-layout`, so both a `grp:` xkb key and an
    /// IPC/bind action reach subscribers without polling.
    pub fn notify_keyboard_layout_changed(&mut self) {
        let Some((group, names)) = self.keyboard_layouts() else {
            return;
        };
        if self.input.keyboard_layout_state.as_ref() == Some(&(group, names.clone())) {
            return;
        }
        self.input.keyboard_layout_state = Some((group, names.clone()));
        self.emit_ipc_event(crate::ipc::IpcEvent::LayoutChanged {
            group,
            names,
            codes: self.keyboard_layout_codes(),
        });
    }

    /// Records real pointer motion and, if `cursor_hide_after_ms` is
    /// configured, makes sure a wake-up timer is running -- damage-gated
    /// rendering means nothing else would naturally trigger a redraw at the
    /// moment the idle threshold passes on an otherwise-static desktop, so
    /// the auto-hide needs its own explicit prod. Only arms a new timer if
    /// one isn't already pending (`cursor_idle_timer_armed`); a real mouse
    /// fires this on every motion event, so spawning a fresh calloop timer
    /// source each time would mean hundreds per second. The one live timer
    /// re-reads `last_pointer_motion` when it fires and reschedules itself
    /// further out (`TimeoutAction::ToDuration`, the same self-extending
    /// idiom `winit.rs`'s own redraw timer uses) if motion happened more
    /// recently than expected, rather than a fresh source per motion event.
    /// The timer only requests a redraw; the actual hide/show decision is
    /// re-derived fresh from `last_pointer_motion` at render time
    /// (`backend/udev.rs`), so a slightly-early/late fire can't itself
    /// cause an incorrect result. No-op under winit (`udev_gpu` is
    /// `None` there) -- only the udev backend composites its own cursor at
    /// all.
    pub(crate) fn note_pointer_motion(&mut self) {
        self.input.last_pointer_motion = Instant::now();
        if self.config.cursor_hide_after_ms <= 0 || self.udev_gpu.is_none() {
            return;
        }
        if self.input.cursor_idle_timer_armed {
            return;
        }
        self.input.cursor_idle_timer_armed = true;
        let delay = Duration::from_millis(self.config.cursor_hide_after_ms as u64);
        let result = self.loop_handle.insert_source(
            Timer::from_duration(delay),
            move |_, _, state: &mut Tide| {
                let configured =
                    Duration::from_millis(state.config.cursor_hide_after_ms.max(0) as u64);
                let elapsed = state.input.last_pointer_motion.elapsed();
                if elapsed >= configured {
                    state.input.cursor_idle_timer_armed = false;
                    state.request_redraw();
                    TimeoutAction::Drop
                } else {
                    TimeoutAction::ToDuration(configured - elapsed)
                }
            },
        );
        if let Err(err) = result {
            self.input.cursor_idle_timer_armed = false;
            tracing::warn!(%err, "Failed to register cursor idle timer");
        }
    }

    /// Raises `surface` to the top of the floating stack. No-op on a tiled
    /// window -- tiled windows never overlap by construction, so raising
    /// one has no meaning (same restriction `toggle_pseudo_tile` applies in
    /// reverse). Floating windows are already always rendered above the
    /// tiled layer (see the Z-order invariant `retile()` enforces); this
    /// only changes relative order *within* the floating stack.
    pub fn raise_window(&mut self, surface: &WlSurface) {
        if !self
            .spatial
            .workspaces
            .floating_workspace
            .contains_key(surface)
        {
            return;
        }
        if let Some(window) = self.mapped_toplevel_window(surface) {
            self.space.raise_element(&window, false);
            self.request_redraw();
        }
    }

    /// Sends `surface` to the bottom of the floating stack, still above
    /// every tiled window. `Space` has no direct "lower" primitive, so this
    /// raises every *other* floating window instead, preserving their
    /// relative order -- the same trick `retile()` already uses to restore
    /// the floating-above-tiled invariant after a tiling pass, just with
    /// `surface` deliberately left out of the re-raise.
    pub fn lower_window(&mut self, surface: &WlSurface) {
        if !self
            .spatial
            .workspaces
            .floating_workspace
            .contains_key(surface)
        {
            return;
        }
        let others: Vec<Window> = self
            .space
            .elements()
            .filter(|w| {
                w.toplevel().is_some_and(|t| {
                    let s = t.wl_surface();
                    s != surface && self.spatial.workspaces.floating_workspace.contains_key(s)
                })
            })
            .cloned()
            .collect();
        if others.is_empty() {
            return;
        }
        for window in others {
            self.space.raise_element(&window, false);
        }
        self.request_redraw();
    }

    /// Whether an xdg-activation token carries a fresh serial from our seat.
    /// Serial-less tokens remain mintable for compatibility, but this returns
    /// false so consumption takes the urgency path instead of granting focus.
    pub(crate) fn activation_serial_is_fresh(
        &self,
        serial: &Option<(
            smithay::utils::Serial,
            smithay::reexports::wayland_server::protocol::wl_seat::WlSeat,
        )>,
    ) -> bool {
        let Some((serial, seat)) = serial else {
            return false;
        };
        if Seat::from_resource(seat).as_ref() != Some(&self.seat) {
            return false;
        }
        let keyboard_fresh = self
            .seat
            .get_keyboard()
            .and_then(|keyboard| keyboard.last_enter())
            .is_some_and(|last_enter| serial.is_no_older_than(&last_enter));
        let pointer_fresh = self
            .seat
            .get_pointer()
            .and_then(|pointer| pointer.last_enter())
            .is_some_and(|last_enter| serial.is_no_older_than(&last_enter));
        keyboard_fresh || pointer_fresh
    }

    pub(crate) fn app_activation_target(&self, app_id: &str) -> Option<WlSurface> {
        let matches = |surface: &WlSurface| {
            self.mapped_toplevel_window(surface).is_some()
                && self.toplevel_identity(surface).0.as_deref() == Some(app_id)
        };
        self.input
            .focus_history
            .iter()
            .find(|surface| matches(surface))
            .cloned()
            .or_else(|| {
                self.foreign_toplevel_numeric_ids
                    .iter()
                    .filter(|(surface, _)| matches(surface))
                    .min_by_key(|(_, id)| **id)
                    .map(|(surface, _)| surface.clone())
            })
    }

    /// The output and workspace that own `surface` under workspace
    /// ownership (Classic and Scroll); `None` in Ocean or for an unowned
    /// surface. A parked group member isn't in any tree under its own
    /// surface, so the group's slot answers for it.
    fn workspace_owner(&self, surface: &WlSurface) -> Option<(String, u32)> {
        if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Workspaces {
            return None;
        }
        self.group_of(surface)
            .map(|idx| (self.groups[idx].output.clone(), self.groups[idx].workspace))
            .or_else(|| {
                let name = self.spatial.workspaces.layout.output_of(surface)?;
                let workspace = self.spatial.workspaces.layout.workspace_of(surface)?;
                Some((name.to_string(), workspace))
            })
            .or_else(|| {
                self.spatial
                    .workspaces
                    .floating_workspace
                    .get(surface)
                    .map(|tag| (tag.output.clone(), tag.workspace))
            })
    }

    /// Whether `surface` belongs to a workspace its output is not showing.
    /// Pinned windows follow the view and are never hidden. Scroll keeps
    /// windows of other workspaces mapped in `Space`, so being mapped does
    /// not mean being visible.
    fn on_hidden_workspace(&self, surface: &WlSurface) -> bool {
        self.workspace_owner(surface)
            .is_some_and(|(output_name, workspace)| {
                self.spatial
                    .workspaces
                    .layout
                    .active_workspace(&output_name)
                    != workspace
            })
            && !self.spatial.workspaces.pinned.contains(surface)
    }

    /// Grants an xdg-activation request for `surface`: focus its window,
    /// switching to its workspace first if that workspace is hidden,
    /// promoting it to its group's active tab if it's a parked member, and
    /// raising it if it's floating. No-op while an Exclusive layer surface
    /// (e.g. a lock screen) is mapped -- the same guard every other
    /// focus-moving action uses, so a background client can't activate its
    /// way past one.
    pub(crate) fn activate_toplevel(&mut self, surface: &WlSurface) {
        if self.exclusive_layer().is_some() || !matches!(self.session_lock, SessionLock::Unlocked) {
            return;
        }
        if self.mapped_toplevel_window(surface).is_none() {
            return;
        }

        if let Some(entry) = self.spatial.workspaces.classic_depth.remove(surface) {
            self.spatial.workspaces.layout.insert(
                &entry.output,
                entry.workspace,
                entry.window,
                None,
            );
            self.retile();
        }

        if let Some((output_name, workspace)) = self.workspace_owner(surface) {
            if self.on_hidden_workspace(surface) {
                if let Some(output) = self.output_by_name(&output_name) {
                    self.switch_workspace_immediate(&output, workspace);
                }
            }
        }

        if let Some(idx) = self.group_of(surface) {
            if let Some(tab) = self.groups[idx]
                .members
                .iter()
                .position(|m| &m.surface == surface)
            {
                self.group_activate_tab(idx, tab);
            }
        }

        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            let target = self
                .group_of(surface)
                .and_then(|idx| self.groups[idx].members.get(self.groups[idx].active))
                .map(|member| member.surface.clone())
                .unwrap_or_else(|| surface.clone());
            let output = self
                .spatial
                .ocean
                .entry_output(&target)
                .and_then(|name| self.output_by_name(name))
                .or_else(|| self.primary_output());
            if let Some(output) = output {
                if let (Some(viewport), Some(rect)) = (
                    self.space.output_geometry(&output).map(|geo| geo.size),
                    self.spatial.ocean.world_rect(
                        &target,
                        self.config.gaps,
                        self.config.bsp_split_bias,
                    ),
                ) {
                    if !self.spatial.ocean.is_screen_pinned(&target) {
                        self.spatial.ocean.center_on_rect(
                            &output.name(),
                            viewport,
                            rect,
                            Duration::from_millis(self.config.ocean.camera_animation_ms),
                            self.config.ocean.camera_sway,
                        );
                    }
                }
            }
            self.retile_with_viscosity(false, None);
        }

        // Raise only a floating window: raising a tiled one would lift the
        // whole tiled layer above any overlapping floating window, breaking
        // the z-order invariant -- tiled windows never overlap each other,
        // so they never need raising at all.
        if self
            .spatial
            .workspaces
            .floating_workspace
            .contains_key(surface)
        {
            if let Some(window) = self.mapped_toplevel_window(surface) {
                self.space.raise_element(&window, false);
            }
        }

        self.focus_window(Some(surface.clone()), SERIAL_COUNTER.next_serial());
        self.request_redraw();
    }

    /// Focuses the window under `pos` without raising it. Layer surfaces and
    /// exclusive-interactivity states are excluded.
    /// `under` is the surface the same motion event already hit-tested, so
    /// the layer check does not walk every placement a second time.
    /// Depth also hooks in here: `wake = hover` wakes a sleeping window on
    /// contact (even with focus-follows-mouse off), and `wake = click`
    /// keeps hover focus off sleeping windows so only a click wakes them.
    pub fn focus_follows_mouse(&mut self, pos: Point<f64, Logical>, under: Option<&WlSurface>) {
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            return;
        }
        let follows = self.config.input.focus_follows_mouse;
        let hover_wake =
            self.depth_active() && self.config.depth.wake == crate::config::DepthWake::Hover;
        if !follows && !hover_wake {
            return;
        }
        if self
            .seat
            .get_pointer()
            .is_some_and(|pointer| pointer.is_grabbed())
        {
            return;
        }
        if self.exclusive_layer().is_some() {
            return;
        }
        let over_layer = under.is_some_and(|surface| {
            self.output_for_point(pos).is_some_and(|output| {
                layer_map_for_output(&output)
                    .layer_for_surface(surface, WindowSurfaceType::ALL)
                    .is_some_and(|layer| !self.unmapped_layer_surfaces.contains(layer.wl_surface()))
            })
        });
        if over_layer {
            return;
        }
        let surface = self
            .window_under(pos)
            .and_then(|(window, _)| window.toplevel().map(|t| t.wl_surface().clone()));
        let Some(surface) = surface else {
            if follows
                && self.config.input.unfocus_on_empty
                && self.focused_window_surface().is_some()
            {
                self.focus_window_from_pointer(None, SERIAL_COUNTER.next_serial());
            }
            return;
        };
        if self.depth_pointer_over(&surface) || !follows {
            return;
        }
        let current = self.focused_window_surface();
        if current.as_ref() == Some(&surface) {
            return;
        }
        self.focus_window_from_pointer(Some(surface), SERIAL_COUNTER.next_serial());
    }

    /// `focus-window-previous`: focus the window that had focus before the
    /// current one, even when it lives on another workspace and even when
    /// focus got here by `cycle-focus`. `activate_toplevel` reveals a hidden
    /// workspace, and the focus change puts the target at the front of
    /// `focus_recent`, so pressing it again goes back.
    pub(crate) fn focus_previous_window(&mut self) {
        if self.activation_blocked() {
            return;
        }
        let recent = self.input.focus_recent.clone();
        let focused = self.focused_window_surface();
        let previous = previous_in_history(&recent, focused.as_ref(), |surface| {
            surface.is_alive() && self.mapped_toplevel_window(surface).is_some()
        });
        let Some(surface) = previous else {
            return;
        };
        self.activate_toplevel(&surface);
    }

    /// Cycles keyboard focus to the next mapped window (tiled or floating)
    /// and raises it to the top of the stack if it floats. This is the only
    /// way to reach a window that's fully covered by another one, since you
    /// can't click something you can't see. A tiled window is focused where
    /// it is: raising it would lift it above every floating window and break
    /// the floating-above-tiled z-order until the next retile.
    pub fn cycle_focus(&mut self) {
        // Don't let a keybind tab focus away from an exclusive-interactivity
        // layer (e.g. a lock screen) while it's still mapped.
        if self.exclusive_layer().is_some() {
            return;
        }
        let windows: Vec<Window> = self.space.elements().cloned().collect();
        if windows.is_empty() {
            return;
        }
        let surface_of = |w: &Window| w.toplevel().map(|t| t.wl_surface().clone());

        // MRU windows first, then never-focused visible windows in Space order.
        let mut ordered: Vec<WlSurface> = self
            .input
            .focus_history
            .iter()
            .filter(|s| windows.iter().any(|w| surface_of(w).as_ref() == Some(*s)))
            .cloned()
            .collect();
        for window in &windows {
            if let Some(surface) = surface_of(window) {
                if !ordered.contains(&surface) {
                    ordered.push(surface);
                }
            }
        }
        if ordered.is_empty() {
            return;
        }

        let current = self.focused_window_surface();
        let current_index = current
            .as_ref()
            .and_then(|s| ordered.iter().position(|o| o == s));
        let next_index = match current_index {
            Some(i) => (i + 1) % ordered.len(),
            None => 0,
        };
        let next_surface = ordered[next_index].clone();
        let Some(next) = windows
            .iter()
            .find(|w| surface_of(w).as_ref() == Some(&next_surface))
        else {
            return;
        };

        if !self.spatial_is_tiled(&next_surface) {
            self.space.raise_element(next, false);
        }
        self.input.cycling_focus = true;
        self.focus_window(Some(next_surface), SERIAL_COUNTER.next_serial());
        self.input.cycling_focus = false;
    }

    /// Like niri's output_left/right/up/down_of: the perpendicular spans
    /// must overlap, then the nearest center on that side wins. Use i64
    /// doubled centers so full-range output positions cannot overflow.
    pub(crate) fn monitor_in_direction(&self, direction: Direction) -> Option<Output> {
        let current = self.primary_output()?;
        self.monitor_in_direction_from(&current, direction)
    }

    pub(crate) fn monitor_in_direction_from(
        &self,
        current: &Output,
        direction: Direction,
    ) -> Option<Output> {
        let from = self.space.output_geometry(current)?;
        let horizontal = matches!(direction, Direction::Left | Direction::Right);
        let axes = |rect: Rectangle<i32, Logical>| {
            let (start, size, cross, cross_size) = if horizontal {
                (rect.loc.x, rect.size.w, rect.loc.y, rect.size.h)
            } else {
                (rect.loc.y, rect.size.h, rect.loc.x, rect.size.w)
            };
            (
                i64::from(start) * 2 + i64::from(size),
                i64::from(cross),
                i64::from(cross) + i64::from(cross_size),
            )
        };
        let (center, start, end) = axes(from);
        // Directional moves stay on visible monitors; virtual outputs are
        // reached by name.
        self.physical_outputs()
            .filter(|output| *output != current)
            .filter_map(|output| {
                let (other_center, other_start, other_end) =
                    axes(self.space.output_geometry(output)?);
                let distance = if matches!(direction, Direction::Left | Direction::Up) {
                    center - other_center
                } else {
                    other_center - center
                };
                (distance > 0 && start < other_end && other_start < end)
                    .then(|| (distance, output.name(), output.clone()))
            })
            .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
            .map(|(_, _, output)| output)
    }

    /// Restore this monitor's most recent mapped window and move the
    /// pointer onto it. An empty monitor clears
    /// window focus; its pointer location still routes subsequent actions.
    pub(crate) fn focus_monitor(&mut self, output: &Output) {
        if self.monitor_action_blocked() {
            return;
        }
        let Some(geometry) = self.space.output_geometry(output) else {
            return;
        };
        // A shared Ocean window can be visible through several cameras;
        // its largest rendered share need not be on this monitor.
        let ocean_windows = (self.spatial.engine.ownership()
            == crate::config::SpatialOwnership::Ocean)
            .then(|| {
                self.render_placements(output)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|placement| self.placement_input_rect(placement).overlaps(geometry))
                    .filter_map(|placement| placement.surface().cloned())
                    .collect::<HashSet<_>>()
            });
        let matches = |surface: &WlSurface| {
            self.window_is_visible(surface)
                && ocean_windows.as_ref().map_or_else(
                    || self.rendered_output_for_surface(surface).as_ref() == Some(output),
                    |windows| windows.contains(surface),
                )
        };
        let target = self
            .input
            .focus_history
            .iter()
            .find(|surface| matches(surface))
            .cloned()
            .or_else(|| {
                self.space
                    .elements()
                    .rev()
                    .filter_map(|window| window.toplevel().map(|t| t.wl_surface().clone()))
                    .find(matches)
            });
        if let Some(surface) = target {
            if !self.spatial_is_tiled(&surface) {
                if let Some(window) = self.mapped_toplevel_window(&surface) {
                    self.space.raise_element(&window, false);
                }
            }
            self.focus_window(Some(surface), SERIAL_COUNTER.next_serial());
        } else {
            self.focus_window(None, SERIAL_COUNTER.next_serial());
        }
        self.warp_pointer_to_monitor(output);
    }

    pub(super) fn monitor_action_blocked(&self) -> bool {
        self.activation_blocked()
            || self.input.classic_tile_drag.is_some()
            || self.input.compositor_gesture.is_some()
            || self
                .seat
                .get_pointer()
                .is_some_and(|pointer| pointer.is_grabbed())
    }

    /// Shared by monitor focus and explicit window transfers. The caller
    /// has already checked lock/grab policy and selected window focus.
    pub(super) fn warp_pointer_to_monitor(&mut self, output: &Output) {
        if self.is_virtual_output(output) {
            // Nobody can see a virtual output; keep the cursor where it is.
            return;
        }
        let Some(geometry) = self.space.output_geometry(output) else {
            return;
        };
        if let Some(pointer) = self.seat.get_pointer() {
            // Land on the restored window when it is visible. Besides
            // avoiding an immediate hover handoff, this lets shared Ocean
            // resolve the intended camera even with click-to-focus.
            let pointer_rect = self
                .focused_window_surface()
                .and_then(|surface| {
                    self.render_placements(output)?
                        .into_iter()
                        .find(|placement| placement.surface() == Some(&surface))
                        .and_then(|placement| {
                            let rect = self.placement_input_rect(&placement);
                            // A growing tile may not have committed its new
                            // buffer yet. Stay inside both the destination
                            // slot and the currently hit-testable content.
                            let size = placement.window.geometry().size;
                            let content = Rectangle::new(
                                rect.loc,
                                (
                                    (f64::from(size.w) * placement.view_scale).round().max(1.0)
                                        as i32,
                                    (f64::from(size.h) * placement.view_scale).round().max(1.0)
                                        as i32,
                                )
                                    .into(),
                            );
                            rect.intersection(content)?.intersection(geometry)
                        })
                })
                .unwrap_or(geometry);
            let pos = Point::from((
                f64::from(pointer_rect.loc.x) + f64::from(pointer_rect.size.w) / 2.0,
                f64::from(pointer_rect.loc.y) + f64::from(pointer_rect.size.h) / 2.0,
            ));
            let under = self.surface_under(pos);
            self.send_pointer_motion(
                &pointer,
                under,
                pos,
                smithay::backend::input::InputTime::now(),
            );
            pointer.frame(self);
            self.note_pointer_motion();
        }
        self.request_redraw();
    }

    /// Moves keyboard focus to the nearest window in `direction`. Classic
    /// uses mapped screen geometry. Ocean uses camera-projected world geometry
    /// and travels the action output's camera only when the selected window is
    /// outside its current view; screen pins use viewport geometry and never
    /// their dormant world rectangle.
    pub fn focus_direction(&mut self, direction: Direction) {
        let Some(focused) = self.focused_window_surface() else {
            return;
        };

        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
            let Some(output) = self.primary_output() else {
                return;
            };
            let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
                return;
            };
            let Some((next, target_rect, already_visible)) =
                self.ocean_focus_target(&focused, &output, direction)
            else {
                return;
            };
            let Some(next_surface) = next.toplevel().map(|t| t.wl_surface().clone()) else {
                return;
            };

            if !already_visible {
                self.spatial.ocean.center_on_rect(
                    &output.name(),
                    viewport,
                    target_rect,
                    Duration::from_millis(self.config.ocean.camera_animation_ms),
                    self.config.ocean.camera_sway,
                );
                self.request_redraw();
            }
            if !self.spatial_is_tiled(&next_surface) {
                self.space.raise_element(&next, false);
            }
            self.focus_window(Some(next_surface), SERIAL_COUNTER.next_serial());
            return;
        }

        if self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll)
            && self.spatial.workspaces.layout.contains(&focused)
        {
            if let Some(next) = self.scroll_focus_target(&focused, direction) {
                self.activate_toplevel(&next);
            }
            return;
        }

        let Some(current) = self
            .space
            .elements()
            .find(|w| is_window(w, &focused))
            .cloned()
        else {
            return;
        };
        let Some(next) = self.neighbor_in_direction(&current, direction) else {
            return;
        };
        let Some(next_surface) = next.toplevel().map(|t| t.wl_surface().clone()) else {
            return;
        };

        if !self.spatial_is_tiled(&next_surface) {
            self.space.raise_element(&next, false);
        }
        self.focus_window(Some(next_surface), SERIAL_COUNTER.next_serial());
    }

    /// `focus-column-or-monitor-*` / `focus-window-or-monitor-*`: ordinary
    /// directional focus, or the monitor on that side when focus did not
    /// move (strip end, no neighbor, empty workspace). The side is taken
    /// from the focused window's own monitor, falling back to the pointer
    /// output. When Classic/Scroll directional focus itself crosses to
    /// another monitor, the pointer follows as for `focus-monitor`.
    pub(crate) fn focus_direction_or_monitor(&mut self, direction: Direction) {
        if self.monitor_action_blocked() {
            return;
        }
        let before = self.focused_window_surface();
        let from = before
            .as_ref()
            .and_then(|surface| self.window_monitor(surface))
            .or_else(|| self.primary_output());
        if before.is_some() {
            self.focus_direction(direction);
            let after = self.focused_window_surface();
            if after != before {
                // Ocean's directional focus already travels the action
                // output's camera to the target, so only workspace
                // ownership can land on another monitor.
                let landed = (self.spatial.engine.ownership()
                    == crate::config::SpatialOwnership::Workspaces)
                    .then(|| {
                        after
                            .as_ref()
                            .and_then(|surface| self.window_monitor(surface))
                    })
                    .flatten();
                if let Some(landed) = landed.filter(|landed| Some(landed) != from.as_ref()) {
                    self.warp_pointer_to_monitor(&landed);
                }
                return;
            }
        }
        if let Some(to) = from.and_then(|from| self.monitor_in_direction_from(&from, direction)) {
            self.focus_monitor(&to);
        }
    }

    /// Swaps the currently focused *tiled* window with its neighbor in
    /// `direction`, keeping focus on the same window (which moves to the
    /// neighbor's former slot). Floating windows aren't part of the tiling
    /// tree, so this only applies to tiled ones -- swapping a floating
    /// window's screen position doesn't mean anything the way it does for
    /// two tiled slots.
    pub fn swap_direction(&mut self, direction: Direction) {
        let Some(focused) = self.focused_window_surface() else {
            return;
        };
        if !self.spatial.workspaces.layout.contains(&focused) {
            return;
        }
        if self.spatial.engine.projection() == Some(crate::config::WorkspaceProjection::Scroll) {
            let moved = match self.scroll_axis_step(direction) {
                // A page's windows sit along the strip; nothing to swap across.
                (true, step) if self.config.scroll.pages => self
                    .spatial
                    .workspaces
                    .layout
                    .scroll_page_move(&focused, step),
                (false, _) if self.config.scroll.pages => false,
                (true, step) => self
                    .spatial
                    .workspaces
                    .layout
                    .scroll_move_column(&focused, step, false),
                (false, step) => self
                    .spatial
                    .workspaces
                    .layout
                    .scroll_move_in_column(&focused, step),
            };
            if moved {
                self.scroll_columns_changed(&focused);
            }
            return;
        }
        let Some(current) = self
            .space
            .elements()
            .find(|w| is_window(w, &focused))
            .cloned()
        else {
            return;
        };
        let Some(neighbor) = self.neighbor_in_direction(&current, direction) else {
            return;
        };
        let Some(neighbor_surface) = neighbor.toplevel().map(|t| t.wl_surface().clone()) else {
            return;
        };
        if !self.spatial.workspaces.layout.contains(&neighbor_surface) {
            // Only swap within the tiling tree; a floating window nearest
            // in that direction isn't a valid swap target.
            return;
        }

        self.spatial
            .workspaces
            .layout
            .swap(&focused, &neighbor_surface);
        self.retile();
    }

    /// Finds the mapped window whose center lies nearest `from`'s center in
    /// `direction`. "Nearest" ranks candidates by distance along that
    /// direction's axis, with a penalty for how far off-axis they sit, so a
    /// neighbor roughly level with `from` wins over one that's technically
    /// closer in raw distance but well off to the side.
    pub(super) fn neighbor_in_direction(
        &self,
        from: &Window,
        direction: Direction,
    ) -> Option<Window> {
        let from_rect = self.space.element_geometry(from)?;

        self.space
            .elements()
            .filter(|w| *w != from)
            .filter_map(|w| {
                let score =
                    directional_score(from_rect, self.space.element_geometry(w)?, direction)?;
                Some((w.clone(), score))
            })
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(w, _)| w)
    }
}

/// Picks the first still-alive entry in `history` after the focused one.
/// Index 0 is skipped only when it is the current focus: when focus already
/// sits further back, the front is the window focus came from.
pub(crate) fn previous_in_history<T: PartialEq + Clone>(
    history: &[T],
    focused: Option<&T>,
    alive: impl Fn(&T) -> bool,
) -> Option<T> {
    let skip = usize::from(history.first().is_some_and(|first| focused == Some(first)));
    history[skip..].iter().find(|entry| alive(entry)).cloned()
}

/// Per-surface saved XKB layout group for `input { track_layout = window }`.
/// A newtype around `Cell<u32>` rather than a bare `Cell<u32>` so it cannot
/// collide with another `Cell<u32>` user of a surface's data map (niri
/// stores a `Cell<KeyboardLayout>` the same way).
#[derive(Default)]
struct SavedLayout(std::cell::Cell<u32>);

/// The layout group to apply on a focus change under
/// `input { track_layout = window }`: the newly focused window's saved
/// group, or the first layout when it never saved one, and `None` when
/// that group is already active. A keymap with one layout has nothing to
/// switch, and a saved group beyond the keymap's layouts (a config reload
/// shrank `xkb_layout`) falls back to the first layout.
fn layout_to_apply(saved: Option<u32>, current: u32, num_layouts: u32) -> Option<u32> {
    if num_layouts <= 1 {
        return None;
    }
    let target = saved.filter(|&group| group < num_layouts).unwrap_or(0);
    (target != current).then_some(target)
}

#[cfg(test)]
mod tests {
    use super::layout_to_apply;

    #[test]
    fn layout_to_apply_switches_only_when_the_saved_group_differs() {
        // No saved group yet: a first focus starts at the first layout.
        assert_eq!(layout_to_apply(None, 0, 4), None);
        assert_eq!(layout_to_apply(None, 2, 4), Some(0));
        // A saved group applies only when it differs from the active one.
        assert_eq!(layout_to_apply(Some(1), 1, 4), None);
        assert_eq!(layout_to_apply(Some(1), 0, 4), Some(1));
        assert_eq!(layout_to_apply(Some(3), 2, 4), Some(3));
    }

    #[test]
    fn layout_to_apply_ignores_single_layout_and_stale_saved_groups() {
        // One layout: nothing to switch, even with a stale saved group.
        assert_eq!(layout_to_apply(Some(1), 0, 1), None);
        assert_eq!(layout_to_apply(None, 0, 0), None);
        // Saved group past a shrunken keymap falls back to the first layout.
        assert_eq!(layout_to_apply(Some(2), 1, 2), Some(0));
        assert_eq!(layout_to_apply(Some(2), 0, 2), None);
    }
}
