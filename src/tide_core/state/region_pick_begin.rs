//! Starting a region pick (`tide_core::region_pick`): for a `pick-region`
//! IPC request, for the `pick-region` action (a keybind or `tidectl
//! action`, answered by an event) and for the screencast picker's Region
//! card. `region_pick` runs it from there.

use std::time::Duration;

use smithay::reexports::calloop::timer::{TimeoutAction, Timer};

use super::{SessionLock, Tide};
use crate::tide_core::region_pick::{RegionPick, RegionRequester};

impl Tide {
    /// Starts a `pick-region` IPC request. The reply waits for the drag,
    /// Escape, another button or the timeout.
    pub(crate) fn begin_ipc_region_pick(
        &mut self,
        mut stream: std::os::unix::net::UnixStream,
        lease: crate::ipc::ConnectionLease,
        timeout: Option<Duration>,
    ) {
        if let Some(reason) = self.region_pick_refusal() {
            crate::ipc::reply_once(&mut stream, Err(reason));
            return;
        }
        let Some(timer) = self.replace_picks_with_timer(timeout) else {
            crate::ipc::reply_once(&mut stream, Err("could not start the pick timer"));
            return;
        };
        self.start_region_pick(RegionPick::new(
            RegionRequester::Ipc {
                stream,
                _lease: lease,
            },
            Some(timer),
        ));
    }

    /// Starts the drag for the Screenshot portal. A sandboxed app must not
    /// take the pointer from a pick the user started, so a running pick
    /// refuses it instead of being replaced. `caption` is shown on every
    /// output to say who asked.
    #[cfg(feature = "screencast")]
    pub(crate) fn begin_portal_region_pick(
        &mut self,
        mut stream: std::os::unix::net::UnixStream,
        caption: String,
    ) {
        if let Some(reason) = self.region_pick_refusal() {
            crate::ipc::reply_once(&mut stream, Err(reason));
            return;
        }
        if self.region_pick_alive() || self.pick_waiting() {
            crate::ipc::reply_once(&mut stream, Err("another pick is running"));
            return;
        }
        let Some(timer) = self.replace_picks_with_timer(None) else {
            crate::ipc::reply_once(&mut stream, Err("could not start the pick timer"));
            return;
        };
        let mut pick = RegionPick::new(
            RegionRequester::Ipc {
                stream,
                _lease: crate::ipc::ConnectionLease::detached(),
            },
            Some(timer),
        );
        pick.caption = Some(caption);
        self.start_region_pick(pick);
    }

    /// Starts the `pick-region` action. Nobody waits for the answer: it
    /// goes out as a `region-picked` or `region-pick-cancelled` event.
    pub(crate) fn begin_action_region_pick(&mut self) -> Result<(), &'static str> {
        if let Some(reason) = self.region_pick_refusal() {
            return Err(reason);
        }
        let timer = self
            .replace_picks_with_timer(None)
            .ok_or("could not start the pick timer")?;
        self.start_region_pick(RegionPick::new(RegionRequester::Event, Some(timer)));
        Ok(())
    }

    /// Starts the drag for the screencast picker's Region card. The picker
    /// stays open, hidden, and hears back through
    /// `screencast_region_picked`. Returns false when it cannot start.
    #[cfg(feature = "screencast")]
    pub(crate) fn begin_picker_region_pick(&mut self) -> bool {
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            return false;
        }
        self.finish_pick(Err("replaced by a newer pick request"));
        self.cancel_region_pick("replaced by a newer pick request");
        self.start_region_pick(RegionPick::new(RegionRequester::Picker, None));
        true
    }

    /// Why a pick cannot start now, if it cannot.
    fn region_pick_refusal(&self) -> Option<&'static str> {
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            Some("the session is locked")
        } else if self.screencast_picker_open() {
            Some("the screencast picker is open")
        } else {
            None
        }
    }

    /// One pick at a time: ends the older one (told why) and arms the new
    /// one's timeout, which is the default one when `timeout` is `None`.
    fn replace_picks_with_timer(
        &mut self,
        timeout: Option<Duration>,
    ) -> Option<smithay::reexports::calloop::RegistrationToken> {
        self.finish_pick(Err("replaced by a newer pick request"));
        self.cancel_region_pick("replaced by a newer pick request");
        let timeout = timeout
            .unwrap_or(crate::ipc::PICK_DEFAULT_TIMEOUT)
            .clamp(Duration::from_secs(1), crate::ipc::PICK_MAX_TIMEOUT);
        let armed = self.loop_handle.insert_source(
            Timer::from_duration(timeout),
            |_, _, state: &mut Tide| {
                if let Some(pick) = state.region_pick.as_mut() {
                    pick.timer = None;
                }
                state.cancel_region_pick("timed out waiting for a region");
                TimeoutAction::Drop
            },
        );
        match armed {
            Ok(token) => Some(token),
            Err(err) => {
                tracing::warn!(%err, "Failed to arm the pick-region timer");
                None
            }
        }
    }

    fn start_region_pick(&mut self, pick: RegionPick) {
        // A move, resize or held button grab would keep the pointer: its
        // release must not be the modal's to eat.
        if let Some(pointer) = self
            .seat
            .get_pointer()
            .filter(|pointer| pointer.is_grabbed())
        {
            pointer.unset_grab(
                self,
                smithay::utils::SERIAL_COUNTER.next_serial(),
                smithay::backend::input::InputTime::now(),
            );
        }
        self.region_pick = Some(pick);
        // Touches and pen tips go nowhere from here on, and no client keeps
        // the pointer under the overlay.
        self.end_input_sequences();
        self.overview_release_pointer_focus();
        self.request_redraw();
    }
}
