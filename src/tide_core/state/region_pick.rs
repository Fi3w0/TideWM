//! Runs the region drag (`tide_core::region_pick`) for `pick-region` and
//! the screencast picker's Region card: starting it, feeding it pointer and
//! key input as a modal, and answering whoever asked.
//!
//! One pick runs at a time: a `pick-region` replaces a waiting
//! `pick-window`, `pick-color` or older `pick-region`, and the other way
//! round. While it runs no client sees the pointer or the keyboard. It is
//! refused while the session is locked and cancelled when the lock starts.

use std::time::Duration;

use smithay::{
    input::{keyboard::Keysym, pointer::MotionEvent},
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, SERIAL_COUNTER},
};

use super::{SessionLock, Tide};
use crate::tide_core::region_pick::{PickedRegion, RegionDrag, RegionPick, RegionRequester};

const BTN_LEFT: u32 = 0x110;

impl Tide {
    /// Starts a `pick-region` IPC request. The reply waits for the drag,
    /// Escape, another button or the timeout.
    pub(crate) fn begin_ipc_region_pick(
        &mut self,
        mut stream: std::os::unix::net::UnixStream,
        lease: crate::ipc::ConnectionLease,
        timeout: Option<Duration>,
    ) {
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            crate::ipc::reply_once(&mut stream, Err("the session is locked"));
            return;
        }
        if self.screencast_picker_open() {
            crate::ipc::reply_once(&mut stream, Err("the screencast picker is open"));
            return;
        }
        // One pick at a time; the older one is told why.
        self.finish_pick(Err("replaced by a newer pick request"));
        self.cancel_region_pick("replaced by a newer pick request");
        let timeout = timeout
            .unwrap_or(crate::ipc::PICK_DEFAULT_TIMEOUT)
            .clamp(Duration::from_secs(1), crate::ipc::PICK_MAX_TIMEOUT);
        let timer = self.loop_handle.insert_source(
            Timer::from_duration(timeout),
            |_, _, state: &mut Tide| {
                if let Some(RegionPick {
                    requester: RegionRequester::Ipc { timer, .. },
                    ..
                }) = state.region_pick.as_mut()
                {
                    *timer = None;
                }
                state.cancel_region_pick("timed out waiting for a region");
                TimeoutAction::Drop
            },
        );
        let timer = match timer {
            Ok(token) => Some(token),
            Err(err) => {
                tracing::warn!(%err, "Failed to arm the pick-region timer");
                crate::ipc::reply_once(&mut stream, Err("could not start the pick timer"));
                return;
            }
        };
        self.start_region_pick(RegionRequester::Ipc {
            stream,
            _lease: lease,
            timer,
        });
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
        self.start_region_pick(RegionRequester::Picker);
        true
    }

    fn start_region_pick(&mut self, requester: RegionRequester) {
        self.region_pick = Some(RegionPick {
            requester,
            drag: None,
        });
        // Touches and pen tips go nowhere from here on, and no client keeps
        // the pointer under the overlay.
        self.end_input_sequences();
        self.overview_release_pointer_focus();
        self.request_redraw();
    }

    /// Whether a region pick runs and still has someone to answer. One
    /// whose IPC client hung up ends here, so it cannot swallow input.
    pub(crate) fn region_pick_alive(&mut self) -> bool {
        let gone = match self.region_pick.as_ref() {
            None => return false,
            Some(RegionPick {
                requester: RegionRequester::Ipc { stream, .. },
                ..
            }) => crate::ipc::client_gone(stream),
            #[cfg(feature = "screencast")]
            Some(_) => false,
        };
        if gone {
            self.end_region_pick(Err("client disconnected"));
        }
        !gone
    }

    /// Pointer motion during the pick: the real cursor moves and the drag
    /// follows it, nothing reaches a client.
    pub(crate) fn region_pick_pointer_to(
        &mut self,
        location: Point<f64, Logical>,
        time: smithay::backend::input::InputTime,
    ) {
        if let Some(drag) = self
            .region_pick
            .as_mut()
            .and_then(|pick| pick.drag.as_mut())
        {
            drag.update(location);
        }
        if let Some(pointer) = self.seat.get_pointer() {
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
        self.request_redraw();
    }

    /// A button during the pick. The left press starts the drag on the
    /// output under the pointer and its release accepts the rectangle; a
    /// release with nothing dragged starts over. Any other button cancels.
    pub(crate) fn region_pick_button(
        &mut self,
        button: u32,
        pressed: bool,
        location: Point<f64, Logical>,
    ) {
        if button != BTN_LEFT {
            if pressed {
                // Its release must not reach a client that never saw it.
                self.input.suppressed_pointer_buttons.insert(button);
                self.cancel_region_pick("cancelled");
            }
            return;
        }
        if pressed {
            let output = self
                .space
                .outputs()
                .filter_map(|output| Some((output.name(), self.space.output_geometry(output)?)))
                .find(|(_, geometry)| geometry.to_f64().contains(location));
            if let (Some((name, bounds)), Some(pick)) = (output, self.region_pick.as_mut()) {
                pick.drag = Some(RegionDrag::start(name, bounds, location));
            }
        } else {
            let picked = self
                .region_pick
                .as_mut()
                .and_then(|pick| pick.drag.take())
                .and_then(|drag| drag.picked());
            if let Some(picked) = picked {
                self.accept_region_pick(picked);
            }
        }
        self.request_redraw();
    }

    /// A key during the pick: Escape cancels, Enter accepts the rectangle
    /// being dragged. Every key is the pick's while it runs. Returns false
    /// when no pick runs.
    pub(crate) fn region_pick_key(&mut self, keysym: Keysym) -> bool {
        if !self.region_pick_alive() {
            return false;
        }
        match keysym {
            Keysym::Escape => self.cancel_region_pick("cancelled"),
            Keysym::Return | Keysym::KP_Enter => {
                let picked = self
                    .region_pick
                    .as_ref()
                    .and_then(|pick| pick.drag.as_ref())
                    .and_then(RegionDrag::picked);
                if let Some(picked) = picked {
                    self.accept_region_pick(picked);
                }
            }
            _ => {}
        }
        true
    }

    /// Answers with `picked` when its output is still where the drag saw
    /// it; an output that moved or went away cancels instead.
    fn accept_region_pick(&mut self, picked: PickedRegion) {
        let still_there = self
            .output_by_name(&picked.output)
            .and_then(|output| self.space.output_geometry(&output))
            .is_some_and(|geometry| {
                geometry.loc == picked.origin
                    && picked.rect.loc.x + picked.rect.size.w <= geometry.size.w
                    && picked.rect.loc.y + picked.rect.size.h <= geometry.size.h
            });
        if still_there {
            self.end_region_pick(Ok(picked));
        } else {
            self.cancel_region_pick("the output changed during the pick");
        }
    }

    /// Ends the pick, if one runs, without a region.
    pub(crate) fn cancel_region_pick(&mut self, reason: &str) {
        self.end_region_pick(Err(reason));
    }

    /// Ends whichever pick runs, a click pick or a region drag.
    pub(crate) fn cancel_all_picks(&mut self, reason: &str) {
        self.cancel_pick(reason);
        self.cancel_region_pick(reason);
    }

    /// Ends a pick whose output went away, or whose picker did.
    pub(crate) fn region_pick_output_removed(&mut self, output: &str) {
        let Some(pick) = self.region_pick.as_ref() else {
            return;
        };
        #[cfg(feature = "screencast")]
        let orphaned =
            matches!(pick.requester, RegionRequester::Picker) && self.screencast_picker.is_none();
        #[cfg(not(feature = "screencast"))]
        let orphaned = false;
        if orphaned || pick.drag.as_ref().is_some_and(|drag| drag.output == output) {
            self.cancel_region_pick("the output changed during the pick");
        }
    }

    fn end_region_pick(&mut self, result: Result<PickedRegion, &str>) {
        let Some(pick) = self.region_pick.take() else {
            return;
        };
        if pick.drag.is_some() {
            // Ended with the left button still held (Enter, a lock): its
            // release belongs to nobody.
            self.input.suppressed_pointer_buttons.insert(BTN_LEFT);
        }
        match pick.requester {
            RegionRequester::Ipc {
                mut stream, timer, ..
            } => {
                if let Some(token) = timer {
                    self.loop_handle.remove(token);
                }
                crate::ipc::reply_once(&mut stream, result.map(|picked| picked.to_json()));
                self.queue_pointer_focus_refresh();
            }
            #[cfg(feature = "screencast")]
            RegionRequester::Picker => self.screencast_region_picked(result.ok()),
        }
        self.request_redraw();
    }
}
