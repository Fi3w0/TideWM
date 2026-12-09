//! IPC mode: a long-running shell answers the chooser request instead of a
//! spawned program.
//!
//! With `screencast { chooser_ipc = true }`, a portal `Start` becomes a
//! `screencast-choose` event on the IPC socket carrying `{ "id", "request" }`,
//! where `request` is exactly the object a `chooser_cmd` program reads from
//! stdin. The shell answers with the `screencast-answer <id> <response-json>`
//! action (`tidectl screencast answer`), where the response is the object a
//! `chooser_cmd` program prints. [`protocol::validate`] checks it, so the
//! rules are the same in both modes.
//!
//! Only subscribers that named the `screencast-choose` channel count. With
//! none, or when the answer is invalid or the time limit passes, the
//! built-in picker opens for the same request (warning and toast included).
//! One request is pending at a time: a newer one replaces the older, and the
//! older id is then unknown. Ids only grow, so none is reused.

use std::time::Duration;

use serde_json::json;
use smithay::reexports::calloop::{
    timer::{TimeoutAction, Timer},
    LoopHandle, RegistrationToken,
};

use super::{
    offer,
    protocol::{self, Request, Verdict, MAX_RESPONSE_BYTES},
    Finished, Handoff, PickerPrompt, Response, Slot,
};
use crate::{
    ipc::{EventKind, IpcEvent, SUBSCRIBER_PENDING_CAP},
    screencast::SourceChoice,
    state::Tide,
};

/// Byte budget for the request inside an event. A subscriber is dropped
/// when more than [`SUBSCRIBER_PENDING_CAP`] is left unwritten, so a request
/// that fills the whole protocol limit would cost the shell its connection.
/// Windows past the budget are not offered, as with `chooser_cmd`.
const EVENT_REQUEST_BYTES: usize = SUBSCRIBER_PENDING_CAP / 2;

/// The part of a pending request only IPC mode has: what to validate the
/// answer against, and the timer that ends the wait. Dropping it removes the
/// timer, so a superseded request leaves no source behind.
pub(super) struct Awaiting {
    request: Request,
    timer: Option<(LoopHandle<'static, Tide>, RegistrationToken)>,
}

impl Drop for Awaiting {
    fn drop(&mut self) {
        if let Some((handle, token)) = self.timer.take() {
            handle.remove(token);
        }
    }
}

impl Slot {
    /// Whether request `id` is pending and waiting on a shell.
    fn is_waiting(&self, id: u64) -> bool {
        self.pending
            .borrow()
            .as_ref()
            .is_some_and(|pending| pending.token == id && pending.ipc.is_some())
    }

    /// Records the timer that ends the wait for `id`. If the request is
    /// already gone the timer is removed at once.
    fn set_timer(&self, id: u64, handle: LoopHandle<'static, Tide>, token: RegistrationToken) {
        let mut pending = self.pending.borrow_mut();
        match pending
            .as_mut()
            .filter(|pending| pending.token == id)
            .and_then(|pending| pending.ipc.as_mut())
        {
            Some(awaiting) => awaiting.timer = Some((handle, token)),
            None => handle.remove(token),
        }
    }

    /// Checks an answer against the request it names. `None` means no such
    /// request is waiting (unknown, expired, already answered, or not an IPC
    /// request).
    fn judge(&self, id: u64, text: &str) -> Option<Result<Verdict, String>> {
        let pending = self.pending.borrow();
        let pending = pending.as_ref().filter(|pending| pending.token == id)?;
        let awaiting = pending.ipc.as_ref()?;
        if text.len() > MAX_RESPONSE_BYTES {
            return Some(Err("answer is too long".to_string()));
        }
        Some(
            protocol::parse_response(text)
                .and_then(|response| protocol::validate(&awaiting.request, response))
                .map_err(|err| err.to_string()),
        )
    }
}

impl Tide {
    /// Whether a shell asked for chooser requests by name. A subscriber with
    /// no filter does not count: it is a logger, not a picker.
    fn has_chooser_subscriber(&self) -> bool {
        self.ipc
            .subscribers
            .values()
            .any(|subscriber| subscriber.filter.contains(&EventKind::ScreencastChoose))
    }

    /// Announces the request to subscribed shells. `None` means a shell owns
    /// it now; `Some` hands it back for the built-in picker.
    pub(super) fn start_ipc_chooser(
        &mut self,
        source_types: u32,
        prompt: PickerPrompt,
        choices: Vec<SourceChoice>,
        response: Response,
    ) -> Option<Handoff> {
        if self.screencast.is_none() {
            return Some(Handoff {
                choices,
                response,
                prompt,
            });
        }
        if !self.has_chooser_subscriber() {
            tracing::warn!(
                "Screencast chooser_ipc is on but no shell subscribed to screencast-choose; showing the built-in picker"
            );
            self.toast_chooser_failure();
            return Some(Handoff {
                choices,
                response,
                prompt,
            });
        }

        let mut request = offer::build_request(self, source_types, prompt.app_id.clone(), &choices);
        let bytes = request.encode_within(EVENT_REQUEST_BYTES);
        let Ok(request_json) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            return Some(Handoff {
                choices,
                response,
                prompt,
            });
        };
        let timeout = Duration::from_millis(u64::from(self.config.screencast.chooser_timeout_ms));

        let slot = &self.screencast.as_ref()?.chooser;
        let (id, _) = slot.begin_with(
            choices,
            prompt,
            response,
            Some(Awaiting {
                request,
                timer: None,
            }),
        );
        if !self.arm_ipc_chooser_timer(id, timeout) {
            // Without a time limit a silent shell would hold the portal open.
            let mut pending = self.screencast.as_ref()?.chooser.take(id)?;
            return Some(Handoff {
                choices: std::mem::take(&mut pending.choices),
                response: pending.response.take()?,
                prompt: std::mem::take(&mut pending.prompt),
            });
        }

        self.emit_ipc_event(IpcEvent::ScreencastChoose {
            data: json!({ "id": id, "request": request_json }),
        });
        if !self.has_chooser_subscriber() {
            // The shell went away while the event was written.
            self.finish_screencast_chooser(
                id,
                Finished::Failed("the shell disconnected before it could answer".to_string()),
            );
        }
        None
    }

    fn arm_ipc_chooser_timer(&mut self, id: u64, timeout: Duration) -> bool {
        let handle = self.loop_handle.clone();
        let inserted = handle.insert_source(
            Timer::from_duration(timeout),
            move |_, _, state: &mut Tide| {
                state.ipc_chooser_timed_out(id);
                TimeoutAction::Drop
            },
        );
        match inserted {
            Ok(token) => {
                if let Some(screencast) = &self.screencast {
                    screencast.chooser.set_timer(id, handle, token);
                }
                true
            }
            Err(err) => {
                tracing::warn!(%err, "Could not arm the screencast chooser timeout");
                false
            }
        }
    }

    pub(crate) fn ipc_chooser_timed_out(&mut self, id: u64) {
        let waiting = self
            .screencast
            .as_ref()
            .is_some_and(|screencast| screencast.chooser.is_waiting(id));
        if !waiting {
            return;
        }
        self.close_ipc_chooser_request(id, "timeout");
        self.finish_screencast_chooser(
            id,
            Finished::Failed("timed out waiting for the shell's answer".to_string()),
        );
    }

    /// Tells shells a request they were shown is over without their answer,
    /// so a picker can close.
    pub(super) fn close_ipc_chooser_request(&mut self, id: u64, reason: &str) {
        self.emit_ipc_event(IpcEvent::ScreencastChooseClosed {
            data: json!({ "id": id, "reason": reason }),
        });
    }

    /// Applies a shell's `screencast-answer`. A valid answer, a cancel
    /// included, answers the portal request and returns `Ok`. An invalid one
    /// is an error for the shell and opens the built-in picker for the same
    /// request. An unknown or already answered id is an error and changes
    /// nothing.
    pub(crate) fn answer_screencast_chooser(
        &mut self,
        id: u64,
        response: &str,
    ) -> Result<(), String> {
        let judged = self
            .screencast
            .as_ref()
            .and_then(|screencast| screencast.chooser.judge(id, response));
        match judged {
            None => Err(format!("no chooser request {id} is waiting for an answer")),
            Some(Ok(verdict)) => {
                self.finish_screencast_chooser(id, Finished::Verdict(verdict));
                Ok(())
            }
            Some(Err(reason)) => {
                self.close_ipc_chooser_request(id, "rejected");
                self.finish_screencast_chooser(id, Finished::Failed(reason.clone()));
                Err(format!("invalid chooser answer: {reason}"))
            }
        }
    }
}

#[cfg(test)]
#[path = "ipc_mode_tests.rs"]
mod tests;
