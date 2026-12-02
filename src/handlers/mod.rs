pub(crate) mod alpha_modifier;
mod capture;
pub(crate) mod commit_timing;
mod compositor;
mod explicit_sync;
pub(crate) mod ext_workspace;
pub(crate) mod fifo;
mod hyprland_toplevel_export;
mod layer_shell;
pub(crate) mod pointer_warp;
mod screencopy;
pub(crate) mod tearing_control;
pub(crate) mod virtual_keyboard;
mod virtual_pointer;
pub(crate) mod wlr_foreign_toplevel;
pub(crate) mod wlr_gamma_control;
pub(crate) mod wlr_output_management;
pub(crate) mod wlr_output_power_management;
mod xdg_shell;
pub(crate) use xdg_shell::{ancestor_pids, toplevel_tag};

use crate::Tide;

//
// Wl Seat
//

use smithay::desktop::utils::surface_primary_scanout_output;
use smithay::desktop::{PopupKind, PopupManager};
use smithay::input::dnd::{DnDGrab, DndGrabHandler, DndTarget, GrabType, Source};
use smithay::input::{
    pointer::{Focus, PointerHandle},
    Seat, SeatHandler, SeatState,
};
use smithay::output::Output;
use smithay::reexports::wayland_server::protocol::wl_output::WlOutput;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::Resource;
use smithay::utils::{Logical, Point, Rectangle, Serial};
use smithay::wayland::compositor::{get_parent, with_states};
use smithay::wayland::dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier};
use smithay::wayland::foreign_toplevel_list::{
    ForeignToplevelListHandler, ForeignToplevelListState,
};
use smithay::wayland::fractional_scale::{with_fractional_scale, FractionalScaleHandler};
use smithay::wayland::idle_inhibit::IdleInhibitHandler;
use smithay::wayland::idle_notify::{IdleNotifierHandler, IdleNotifierState};
use smithay::wayland::input_method::{InputMethodHandler, PopupSurface};
use smithay::wayland::keyboard_shortcuts_inhibit::{
    KeyboardShortcutsInhibitHandler, KeyboardShortcutsInhibitState, KeyboardShortcutsInhibitor,
};
use smithay::wayland::output::OutputHandler;
use smithay::wayland::pointer_constraints::{with_pointer_constraint, PointerConstraintsHandler};
use smithay::wayland::security_context::{
    SecurityContext, SecurityContextHandler, SecurityContextListenerSource,
};
use smithay::wayland::selection::data_device::{
    set_data_device_focus, DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler,
};
use smithay::wayland::selection::ext_data_control::{
    DataControlHandler as ExtDataControlHandler, DataControlState as ExtDataControlState,
};
use smithay::wayland::selection::primary_selection::{
    set_primary_focus, PrimarySelectionHandler, PrimarySelectionState,
};
use smithay::wayland::selection::wlr_data_control::{DataControlHandler, DataControlState};
use smithay::wayland::selection::SelectionHandler;
use smithay::wayland::session_lock::{
    LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker,
};
use smithay::wayland::shell::kde::decoration::{KdeDecorationHandler, KdeDecorationState};
use smithay::wayland::shell::xdg::decoration::XdgDecorationHandler;
use smithay::wayland::shell::xdg::ToplevelSurface;
use smithay::wayland::xdg_activation::{
    XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
};
use smithay::wayland::xdg_system_bell::XdgSystemBellHandler;
use smithay::wayland::xdg_toplevel_icon::XdgToplevelIconHandler;
smithay::delegate_dispatch2!(Tide);

use smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1;
use smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::{
    Mode, OrgKdeKwinServerDecoration,
};
use smithay::reexports::wayland_server::WEnum;

impl SeatHandler for Tide {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Tide> {
        &mut self.seat_state
    }

    fn cursor_image(
        &mut self,
        _seat: &Seat<Self>,
        image: smithay::input::pointer::CursorImageStatus,
    ) {
        self.input.cursor_status = image;
        self.request_redraw();
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let dh = &self.display_handle;
        let client = focused.and_then(|s| dh.get_client(s.id()).ok());
        set_data_device_focus(dh, seat, client.clone());
        set_primary_focus(dh, seat, client);
    }
}

// `wp_cursor_shape_manager_v1`'s `Dispatch` impl requires `TabletSeatHandler`
// alongside `SeatHandler` (a `wp_cursor_shape_device_v1` can also be created
// for a `zwp_tablet_tool_v2`) -- this used to be an empty stub since TideWM
// had no tablet-manager global to ever hand a client a real tool object.
// Now that `zwp-tablet-v2` is wired up (`tide_core/input.rs`), a tablet
// tool's own custom-cursor request routes into the same `cursor_status`
// the mouse pointer uses -- matches anvil's own precedent (single on-screen
// cursor, one `TODO: tablet tools should have their own cursors` note left
// for whenever that's worth the complexity; not scoped here).
impl smithay::input::tablet::TabletSeatHandler for Tide {
    type ToolFocus = WlSurface;

    fn tablet_tool_image(
        &mut self,
        _tool: &smithay::backend::input::TabletToolDescriptor,
        image: smithay::input::pointer::CursorImageStatus,
    ) {
        self.input.cursor_status = image;
        self.request_redraw();
    }
}

//
// Wl Data Device
//

impl SelectionHandler for Tide {
    type SelectionUserData = ();
}

impl DataDeviceHandler for Tide {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.data_device_state
    }
}

// Client-initiated drag'n'drop (files out of Dolphin, Firefox tabs, text).
// Smithay's default `dnd_requested` cancels the source immediately, which is
// why every drag used to die on the spot and Firefox detached dragged tabs.
impl WaylandDndGrabHandler for Tide {
    fn dnd_requested<S: Source>(
        &mut self,
        source: S,
        icon: Option<WlSurface>,
        seat: Seat<Self>,
        serial: Serial,
        type_: GrabType,
    ) {
        match type_ {
            GrabType::Pointer => {
                let Some(pointer) = seat.get_pointer() else {
                    source.cancel();
                    return;
                };
                let Some(start_data) = pointer.grab_start_data() else {
                    source.cancel();
                    return;
                };
                self.input.dnd_icon = icon;
                let grab = DnDGrab::new_pointer(&self.display_handle, start_data, source, seat);
                pointer.set_grab(self, grab, serial, Focus::Keep);
            }
            GrabType::Touch => {
                let Some(touch) = seat.get_touch() else {
                    source.cancel();
                    return;
                };
                let Some(start_data) = touch.grab_start_data() else {
                    source.cancel();
                    return;
                };
                self.input.dnd_icon = icon;
                let grab = DnDGrab::new_touch(&self.display_handle, start_data, source, seat);
                touch.set_grab(self, grab, serial);
            }
        }
    }
}

impl DndGrabHandler for Tide {
    fn dropped(
        &mut self,
        _target: Option<DndTarget<'_, Self>>,
        _validated: bool,
        _seat: Seat<Self>,
        _location: Point<f64, Logical>,
    ) {
        self.input.dnd_icon = None;
    }

    fn cancelled(&mut self, _seat: Seat<Self>, _location: Point<f64, Logical>) {
        self.input.dnd_icon = None;
    }
}

//
// wp-primary-selection-unstable-v1 (select-to-copy / middle-click paste)
//

impl PrimarySelectionHandler for Tide {
    fn primary_selection_state(&mut self) -> &mut PrimarySelectionState {
        &mut self.primary_selection_state
    }
}

//
// wlr-data-control-unstable-v1 (clipboard-manager hooks)
//
// Lets a client that's never focused (cliphist, clipman, wl-clip-persist)
// read and write the clipboard via wl_data_device's protocol shape, which
// TideWM already implements above -- this just exposes it to a client that
// wouldn't otherwise get a wl_data_device at all. No handler logic of its
// own beyond the state getter; Smithay's convenience module covers the
// rest.
//

impl DataControlHandler for Tide {
    fn data_control_state(&mut self) -> &mut DataControlState {
        &mut self.data_control_state
    }
}

//
// ext-data-control-v1
//
// The newer clipboard-manager protocol, served next to the wlr variant
// above through the same `SelectionHandler` impl and primary-selection
// state. Newer wl-clip-persist and cliphist builds prefer it, while older
// managers keep using `zwlr_data_control`, so both stay advertised.
//

impl ExtDataControlHandler for Tide {
    fn data_control_state(&mut self) -> &mut ExtDataControlState {
        &mut self.ext_data_control_state
    }
}

//
// Wl Output & Xdg Output
//

impl OutputHandler for Tide {}

//
// Linux DMA-BUF
//
// Only relevant on the udev backend (see backend/udev.rs), the only place
// that creates the global and populates `udev_gpu`. No global means
// no client ever binds it, so `dmabuf_imported` never fires under winit.
//

impl DmabufHandler for Tide {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf_state
    }

    fn dmabuf_imported(
        &mut self,
        _global: &DmabufGlobal,
        dmabuf: smithay::backend::allocator::dmabuf::Dmabuf,
        notifier: ImportNotifier,
    ) {
        let Some(gpu) = &self.udev_gpu else {
            notifier.failed();
            return;
        };
        if gpu.import_dmabuf(&dmabuf) {
            let _ = notifier.successful::<Tide>();
        } else {
            notifier.failed();
        }
    }
}

//
// wp_viewporter
//
// No handler logic needed: `on_commit_buffer_handler` (handlers/compositor.rs)
// already validates viewport state on every commit. Exists so the global is
// present at all -- `xwayland-satellite` (src/xwayland.rs) requires it and
// panics on startup otherwise.
//

//
// Idle inhibit + idle notify
//
// zwp_idle_inhibit_manager_v1 lets a client (video player, presentation app)
// block the session from being considered idle while its surface is
// inhibiting. ext-idle-notify lets an external tool (a swayidle-style
// daemon) watch idle/resume transitions and act on them (screen off, lock,
// suspend). TideWM has no idle/DPMS/lock behavior of its own, so
// idle-inhibit only has an effect by feeding idle-notify's
// `set_is_inhibited`. `notify_activity` is called from every real input
// event in `input.rs`.
//

impl IdleInhibitHandler for Tide {
    fn inhibit(&mut self, surface: WlSurface) {
        let was_empty = self.idle_inhibitors.is_empty();
        *self.idle_inhibitors.entry(surface).or_insert(0) += 1;
        if was_empty {
            self.idle_notifier_state.set_is_inhibited(true);
        }
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        if let Some(count) = self.idle_inhibitors.get_mut(&surface) {
            *count -= 1;
            if *count == 0 {
                self.idle_inhibitors.remove(&surface);
            }
        }
        if self.idle_inhibitors.is_empty() {
            self.idle_notifier_state.set_is_inhibited(false);
        }
    }
}

impl IdleNotifierHandler for Tide {
    fn idle_notifier_state(&mut self) -> &mut IdleNotifierState<Self> {
        &mut self.idle_notifier_state
    }
}

//
// xdg-system-bell-v1
//
// A client (usually a terminal receiving `\a`) asks for the system bell.
// TideWM has no bell of its own: the ring becomes a `system-bell` IPC event
// so a shell decides whether to flash, play a sound or ignore it. Rings
// closer together than `BELL_MIN_INTERVAL` are dropped, so a client ringing
// in a loop cannot flood subscribers or Wave handlers.
//

/// Minimum gap between accepted system-bell rings.
const BELL_MIN_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

fn bell_allowed(last: Option<std::time::Instant>, now: std::time::Instant) -> bool {
    last.is_none_or(|last| now.duration_since(last) >= BELL_MIN_INTERVAL)
}

impl XdgSystemBellHandler for Tide {
    fn ring(&mut self, surface: Option<WlSurface>) {
        let now = std::time::Instant::now();
        if !bell_allowed(self.last_bell, now) {
            return;
        }
        self.last_bell = Some(now);
        self.emit_ipc_event(crate::ipc::IpcEvent::SystemBell { surface });
    }
}

//
// ext-session-lock-v1
//
// Lets a privileged client (swaylock, a hyprlock-style daemon) take over
// every output and gate all window/layer input until it decides to unlock.
// The actual state machine (grab/focus teardown, per-output locked-frame
// confirmation, render substitution) lives on `Tide` in state.rs
// (`lock_session`/`unlock_session`/`register_lock_surface`/
// `mark_output_locked_frame`) -- this impl just adapts Smithay's handler
// shape to it.
//
// A dead lock client is detected through ClientData's disconnect callback.
// Recovery is fail-closed: TideWM terminates the compositor session and lets
// the login manager create a fresh one. It never clears the lock in place,
// and therefore killing the locker cannot reveal the protected desktop.
//

impl SessionLockHandler for Tide {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.session_lock_state
    }

    fn lock(&mut self, confirmation: SessionLocker) {
        self.lock_session(confirmation);
    }

    fn unlock(&mut self) {
        self.unlock_session();
    }

    fn new_surface(&mut self, surface: LockSurface, wl_output: WlOutput) {
        let Some(output) = Output::from_resource(&wl_output) else {
            return;
        };
        self.register_lock_surface(output, surface);
    }
}

// xdg-toplevel-icon-v1 stores the committed icon name/buffers in Smithay's
// ToplevelIconCachedState. TideWM does not draw a dock, but publishing the
// protocol lets launchers, overview/task-switcher work, and future internal
// consumers obtain the client-provided icon without another protocol change.
impl XdgToplevelIconHandler for Tide {
    fn set_icon(
        &mut self,
        _toplevel: smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::XdgToplevel,
        _wl_surface: WlSurface,
    ) {
        self.request_redraw();
    }
}

//
// xdg-decoration + KDE server-decoration
//
// Two competing protocols for the same thing: letting a client (GTK, Qt)
// ask the compositor whether the client should draw its own title bar.
// TideWM enforces server-side on both, which (since TideWM itself draws
// no decorations) means no decorations at all -- the sway/Hyprland tiling
// convention. A client-drawn header bar wastes vertical space in a tiling
// layout, and floating windows focus/move/resize through Super-modifier
// actions rather than a title-bar hit-test.
//
// `request_mode`/`unset_mode` deliberately do not honor a client's ask for
// client-side: the protocol explicitly allows the compositor to disagree
// (the client is "requesting", not "telling"). This is the same enforcement
// shape sway uses; anvil honors client requests because anvil actually
// implements SSD drawing, which TideWM does not.
//
// The mode is advertised once -- in the initial configure, or by
// `new_decoration` for an object created after it -- and a request for the
// mode already carried by the state is not answered with another configure.
// That silence is what ends the negotiation: a client only switches mode when
// a configure confirms it, so it stays on its last advertised server-side,
// while answering every request is a feedback loop with clients that
// re-request on each configure they receive (GTK/Firefox:
// set_mode(client_side) -> configure(server_side) -> set_mode(client_side)).
// Measured in the field at ~60k 12-byte round trips per second, ~30% of a
// core with two outputs and a Firefox window open.
//

/// Whether a decoration request needs another configure, given the mode the
/// toplevel's state already carries.
///
/// TideWM never draws decorations, so the only mode it can advertise is
/// server-side; the open question is whether advertising it again would say
/// anything new. It would not, once `advertised` already is server-side --
/// and repeating it is a loop with clients that answer each configure with a
/// fresh `set_mode` (see the module comment). Silence is protocol-legal: the
/// compositor may simply not answer a request it disagrees with.
fn decoration_configure_needed(advertised: Option<zxdg_toplevel_decoration_v1::Mode>) -> bool {
    advertised != Some(zxdg_toplevel_decoration_v1::Mode::ServerSide)
}

impl XdgDecorationHandler for Tide {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        // Advertisement path, and the only place that ever configures for
        // decoration: this object is new, so the client has to learn the
        // mode -- either from a configure of its own (object created after
        // the initial one) or from the initial configure still to come.
        // `request_mode` deliberately never answers a request with a
        // configure; see there.
        let mut needed = false;
        toplevel.with_pending_state(|state| {
            needed = decoration_configure_needed(state.decoration_mode);
            state.decoration_mode = Some(zxdg_toplevel_decoration_v1::Mode::ServerSide);
        });
        if needed && toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, mode: zxdg_toplevel_decoration_v1::Mode) {
        // Record server-side and stay silent. A configure here is what makes
        // GTK clients loop: they answer every configure they receive with a
        // fresh set_mode(client_side), so answering each request is a
        // feedback loop (~60k 12-byte round trips/s, ~30% of a core, measured
        // in the field). The protocol lets the compositor ignore the request,
        // and a client only switches mode when a configure confirms it, so
        // silence leaves it on the mode it was already told -- which
        // `new_decoration` advertised as server-side.
        let _ = mode;
        toplevel.with_pending_state(|state| {
            state.decoration_mode = Some(zxdg_toplevel_decoration_v1::Mode::ServerSide);
        });
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        // The client is dropping its decoration object; keep the state
        // server-side for whatever configure comes next, but there is nothing
        // to announce to a client that is tearing the object down.
        toplevel.with_pending_state(|state| {
            state.decoration_mode = Some(zxdg_toplevel_decoration_v1::Mode::ServerSide);
        });
    }

    fn decoration_destroyed(&mut self, _toplevel: ToplevelSurface) {
        // The destroy has been committed and Smithay has already reset the
        // toplevel's decoration mode to `None`: the client is back on its own
        // decorations by protocol. TideWM keeps no per-window SSD state to
        // update, and a later decoration object goes through `new_decoration`,
        // which advertises server-side again because the mode is no longer
        // server-side.
    }
}

#[cfg(test)]
#[path = "depth_sleep_test.rs"]
mod depth_sleep_test;

#[cfg(test)]
#[path = "idle_redraw_test.rs"]
mod idle_redraw_test;

#[cfg(test)]
#[path = "input_sequence_test.rs"]
mod input_sequence_test;

#[cfg(test)]
#[path = "input_config_test.rs"]
mod input_config_test;

#[cfg(test)]
#[path = "kde_decoration_test.rs"]
mod kde_decoration_test;

#[cfg(test)]
#[path = "pick_color_test.rs"]
mod pick_color_test;

#[cfg(test)]
#[path = "output_management_test.rs"]
mod output_management_test;

#[cfg(test)]
#[path = "output_description_test.rs"]
mod output_description_test;

#[cfg(test)]
#[path = "output_pacing_test.rs"]
mod output_pacing_test;

#[cfg(test)]
#[path = "actions_small_test.rs"]
mod actions_small_test;

#[cfg(test)]
#[path = "ipc_action_errors_test.rs"]
mod ipc_action_errors_test;

#[cfg(test)]
#[path = "pointer_fixture.rs"]
mod pointer_fixture;

#[cfg(test)]
#[path = "pointer_lock_test.rs"]
mod pointer_lock_test;

#[cfg(test)]
#[path = "pointer_refresh_test.rs"]
mod pointer_refresh_test;

#[cfg(test)]
#[path = "pointer_wheel_test.rs"]
mod pointer_wheel_test;

#[cfg(test)]
#[path = "pointer_scale_test.rs"]
mod pointer_scale_test;

#[cfg(test)]
#[path = "protocol_gaps_test.rs"]
mod protocol_gaps_test;

#[cfg(test)]
#[path = "virtual_output_test.rs"]
mod virtual_output_test;

#[cfg(test)]
#[path = "windowed_fullscreen_test.rs"]
mod windowed_fullscreen_test;

#[cfg(test)]
mod decoration_tests {
    use super::decoration_configure_needed;
    use smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode;

    #[test]
    fn a_request_already_answered_by_the_state_is_not_configured_again() {
        assert!(!decoration_configure_needed(Some(Mode::ServerSide)));
    }

    #[test]
    fn the_first_request_and_a_stale_client_side_state_are_answered() {
        assert!(decoration_configure_needed(None));
        assert!(decoration_configure_needed(Some(Mode::ClientSide)));
    }
}

impl KdeDecorationHandler for Tide {
    fn kde_decoration_state(&self) -> &KdeDecorationState {
        &self.kde_decoration_state
    }

    fn new_decoration(&mut self, _surface: &WlSurface, decoration: &OrgKdeKwinServerDecoration) {
        // The protocol says the per-decoration `mode` event is emitted
        // directly after the decoration is created. Announce TideWM's one
        // policy -- server-side -- once here. `request_mode` must not repeat
        // it: clients are free to answer every `mode` with another request,
        // and the protocol explicitly makes loop prevention the compositor's
        // responsibility (Smithay's KDE decoration docs say the same).
        decoration.mode(Mode::Server);
    }

    fn request_mode(
        &mut self,
        _surface: &WlSurface,
        _decoration: &OrgKdeKwinServerDecoration,
        mode: WEnum<Mode>,
    ) {
        // Deliberately silent. The initial `mode(Server)` from
        // `new_decoration` already told the client the policy; echoing it here
        // is the feedback loop measured with Firefox/GTK (about 16k 12-byte
        // round trips per second). A client only changes mode when a `mode`
        // event confirms it, so silence leaves it on the advertised
        // server-side mode. `mode` is read only to consume the WEnum.
        let _ = mode;
    }
}

//
// xdg-activation-v1
//
// Focus handoff on request: a client presents a token (its own, or one a
// launcher/notification daemon passed to it) and asks for one of its
// surfaces to be activated. xwayland-satellite also binds this global --
// it warned "could not bind xdg activation (NotPresent)" at startup
// before this existed.
//
// Token policy follows niri's shape: a token carrying a seat serial is
// valid only if the serial is no older than the last keyboard or pointer
// enter on our seat. Serial-less tokens are still minted for XWayland and
// notification compatibility, but consumption requests attention rather
// than granting an untrusted client focus.
//

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActivationDisposition {
    Focus,
    Urgent,
    IgnoreExpired,
}

fn activation_disposition(
    expired: bool,
    has_serial: bool,
    serial_is_fresh: bool,
) -> ActivationDisposition {
    if expired {
        ActivationDisposition::IgnoreExpired
    } else if has_serial && serial_is_fresh {
        ActivationDisposition::Focus
    } else {
        ActivationDisposition::Urgent
    }
}

impl XdgActivationHandler for Tide {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.xdg_activation_state
    }

    fn token_created(&mut self, _token: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        // Only refuses to mint a token at all for a serial that names a
        // foreign seat -- a present-but-*stale* serial still mints the
        // token (unlike this used to work): `request_activation` re-checks
        // freshness once the token is actually consumed. A missing serial
        // is also minted so XWayland/notification flows keep an attention
        // request, but it is urgency-only and cannot grant focus.
        match &data.serial {
            None => true,
            Some((_, seat)) => Seat::from_resource(seat).as_ref() == Some(&self.seat),
        }
    }

    fn request_activation(
        &mut self,
        token: XdgActivationToken,
        token_data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        // Tokens are single-use here. Dropping it whether or not the
        // request is granted also keeps `known_tokens` from growing
        // without bound.
        self.xdg_activation_state.remove_token(&token);

        // Same 10s freshness window anvil and niri both use.
        match activation_disposition(
            token_data.timestamp.elapsed().as_secs() >= 10,
            token_data.serial.is_some(),
            self.activation_serial_is_fresh(&token_data.serial),
        ) {
            ActivationDisposition::Focus => self.activate_toplevel(&surface),
            ActivationDisposition::Urgent => self.mark_urgent(&surface),
            ActivationDisposition::IgnoreExpired => {}
        }
    }
}

#[cfg(test)]
mod activation_tests {
    use super::{activation_disposition, ActivationDisposition};

    #[test]
    fn activation_focus_requires_a_fresh_present_serial() {
        assert_eq!(
            activation_disposition(false, true, true),
            ActivationDisposition::Focus
        );
        assert_eq!(
            activation_disposition(false, false, true),
            ActivationDisposition::Urgent
        );
        assert_eq!(
            activation_disposition(false, true, false),
            ActivationDisposition::Urgent
        );
    }

    #[test]
    fn expired_activation_is_ignored_regardless_of_serial() {
        assert_eq!(
            activation_disposition(true, true, true),
            ActivationDisposition::IgnoreExpired
        );
        assert_eq!(
            activation_disposition(true, false, false),
            ActivationDisposition::IgnoreExpired
        );
    }
}

//
// wp-single-pixel-buffer-v1
//
// Pure global advertisement: there is no handler trait to implement, and
// Smithay's `WaylandSurfaceRenderElement` resolves these buffers itself
// during rendering.
//

//
// wp-presentation-time
//
// No handler trait here either: the global dispatch is fully covered by
// Smithay's PresentationState. The compositor-side work is collecting and
// presenting feedback per frame, which lives in
// `Tide::take_presentation_feedback` and each backend's render loop.
//

//
// wp-fractional-scale-v1
//
// The `output { scale }` config knob has always accepted fractions, but
// without this global clients only ever saw the integer wl_output scale
// and rendered blurry at 1.25x/1.5x. `new_fractional_scale` resolves the
// surface's output the same way anvil does (primary scan-out output,
// then the root surface's, then the window's own output, finally the
// first output in the space) and seeds the preferred scale; afterwards
// `set_window_fractional_scale`/`set_layer_fractional_scale` (state.rs)
// refresh it from the actual placement paths (retile, floating drags,
// layer map).
//

impl FractionalScaleHandler for Tide {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }

        let scanout = |surface: &WlSurface| {
            with_states(surface, |states| {
                surface_primary_scanout_output(surface, states)
            })
        };
        let output = scanout(&surface)
            .or_else(|| (root != surface).then(|| scanout(&root)).flatten())
            .or_else(|| {
                self.mapped_toplevel_window(&root)
                    .and_then(|window| self.output_for_window(&window))
            })
            // An unmapped window will map on the primary output (see the
            // first-map path in xdg_shell). Guessing another output's scale
            // here means a second preferred-scale event right after mapping.
            .or_else(|| self.primary_output())
            .or_else(|| self.physical_outputs().next().cloned())
            .or_else(|| self.space.outputs().next().cloned());
        let Some(output) = output else {
            return;
        };

        let scale = output.current_scale().fractional_scale();
        with_states(&surface, |states| {
            with_fractional_scale(states, |fractional| {
                fractional.set_preferred_scale(scale);
            });
        });
        if self.is_xwayland_surface(&surface) {
            self.fractional_scale_bound(&surface, &root);
        }
    }
}

//
// ext-foreign-toplevel-list-v1
//
// Exposes every mapped toplevel to external tooling (waybar-style taskbars,
// window switchers, per-window capture) as a handle with title/app_id. The
// handler itself is a bare getter: handle lifetime is driven from the
// toplevel lifecycle in `handlers/xdg_shell.rs` (created in `map_toplevel`,
// closed in `detach_mapped_toplevel`, title/app_id refreshed in
// `handle_commit`), tracked in `Tide::foreign_toplevels`. Read-only by
// design -- this protocol has no activate/close requests, so a bar that
// wants click-to-focus builds that on xdg-activation (already implemented),
// not here.
//

impl ForeignToplevelListHandler for Tide {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.foreign_toplevel_list_state
    }
}

//
// wp-keyboard-shortcuts-inhibit + wp-pointer-gestures
//
// Activate shortcut inhibitors immediately, then honor them only while their
// surface owns keyboard focus. Session locking and VT switching remain ahead
// of this gate in the input filter. Smithay routes advertised pointer gestures
// to gesture objects belonging to the pointer-focused client.
//

impl KeyboardShortcutsInhibitHandler for Tide {
    fn keyboard_shortcuts_inhibit_state(&mut self) -> &mut KeyboardShortcutsInhibitState {
        &mut self.keyboard_shortcuts_inhibit_state
    }

    fn new_inhibitor(&mut self, inhibitor: KeyboardShortcutsInhibitor) {
        inhibitor.activate();
    }
}

impl SecurityContextHandler for Tide {
    fn context_created(&mut self, source: SecurityContextListenerSource, context: SecurityContext) {
        let result = self
            .loop_handle
            .insert_source(source, move |client_stream, _, state| {
                let client_state = crate::state::ClientState {
                    security_context: Some(context.clone()),
                    ..Default::default()
                };
                if let Err(err) = state
                    .display_handle
                    .insert_client(client_stream, std::sync::Arc::new(client_state))
                {
                    tracing::warn!(%err, "Failed to register security-context Wayland client");
                }
            });
        if let Err(err) = result {
            tracing::warn!(%err, "Failed to register security-context listener");
        }
    }
}

//
// zwp_text_input_v3 + zwp_input_method_v2 + zwp_virtual_keyboard_v1
//
// Smithay relays text-input state; virtual keyboards are input devices
// (`virtual_keyboard.rs`). TideWM places
// IME popups through the shared PopupManager; hidden-workspace parents are
// resolved through mapped toplevel ownership, with zero geometry for a
// non-window parent. Input-method and virtual-keyboard globals are hidden from
// security-context listeners, while ordinary text-input remains public.
//

impl smithay::wayland::text_input::TextInputActivation for Tide {}

impl InputMethodHandler for Tide {
    fn new_popup(&mut self, surface: PopupSurface) {
        if let Err(err) = self.popups.track_popup(PopupKind::InputMethod(surface)) {
            tracing::warn!(%err, "Failed to track input-method popup");
        }
    }

    fn dismiss_popup(&mut self, surface: PopupSurface) {
        if let Some(parent) = surface.get_parent().map(|parent| parent.surface.clone()) {
            let _ = PopupManager::dismiss_popup(&parent, &PopupKind::InputMethod(surface));
        }
    }

    fn popup_repositioned(&mut self, _surface: PopupSurface) {}

    fn parent_geometry(&self, parent: &WlSurface) -> Rectangle<i32, Logical> {
        self.mapped_toplevel_window(parent)
            .map(|window| window.geometry())
            .unwrap_or_default()
    }
}

//
// wp-pointer-constraints + wp-relative-pointer
//
// Pointer constraints come in two flavors: locked (pointer frozen in
// place, used for FPS look -- the client gets no motion events but
// receives relative motion through the separate relative-pointer
// protocol below) and confined (pointer visible but can't leave a
// region, used for strategy games and modal menus). The compositor
// decides whether to honor a constraint at `new_constraint` time; the
// actual enforcement -- skipping the regular `motion` call for locked,
// clamping to region for confined -- happens in `input.rs`'s
// `PointerMotion` arm, which is the only path that mutates pointer
// position.
//
// Activation policy: activate the constraint immediately if the pointer
// is currently focused on the constraint's surface (or any subsurface
// of it -- the constraint is set on the toplevel, but pointer focus may
// legitimately land on a subsurface). Otherwise leave it inactive;
// `input.rs` will activate it on the next motion that lands inside the
// region. This matches anvil's own policy. Smithay auto-deactivates
// when the surface loses pointer focus, so we never have to.
//
// Relative-pointer is purely additive: no handler trait, just the
// global. `input.rs` calls `pointer.relative_motion(...)` once per
// motion event and any client that bound `zwp_relative_pointer_v1`
// gets the delta. Existing clients see no change.
//

impl PointerConstraintsHandler for Tide {
    fn new_constraint(&mut self, surface: &WlSurface, pointer: &PointerHandle<Self>) {
        let Some(focus) = pointer.current_focus() else {
            return;
        };
        // Walk from the focused subsurface up to its root, activating if
        // the constraint's surface is anywhere in that chain -- the
        // constraint is typically set on the xdg toplevel while focus may
        // be on a subsurface of it.
        let mut current: Option<WlSurface> = Some(focus);
        while let Some(s) = current {
            if &s == surface {
                with_pointer_constraint(surface, pointer, |c| {
                    if let Some(c) = c {
                        if !c.is_active() {
                            c.activate();
                        }
                    }
                });
                return;
            }
            current = smithay::wayland::compositor::get_parent(&s);
        }
    }

    fn cursor_position_hint(
        &mut self,
        _surface: &WlSurface,
        _pointer: &PointerHandle<Self>,
        _location: smithay::utils::Point<f64, smithay::utils::Logical>,
    ) {
        // The client told us where inside the surface it's rendering the
        // cursor (locked-pointer clients draw their own software cursor).
        // TideWM doesn't currently composite a cursor inside locked
        // pointer state -- the lock hides the system cursor entirely --
        // so there's nothing to do with the hint today. Hook exists for
        // the future water-effects cursor (ripple at the lock point) and
        // for any overlay the user might want.
    }
}

impl smithay::wayland::drm_syncobj::DrmSyncobjHandler for Tide {
    fn drm_syncobj_state(&mut self) -> Option<&mut smithay::wayland::drm_syncobj::DrmSyncobjState> {
        self.drm_syncobj_state.as_mut()
    }
}
