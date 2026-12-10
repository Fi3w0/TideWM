//! External screencast chooser: a program the portal asks to pick a source.
//!
//! With `screencast { chooser_cmd }` set, a portal `Start` runs that program
//! instead of opening the built-in picker. The program gets a JSON request
//! on stdin and answers with one JSON line; see [`protocol`] for the shapes
//! and `DOCUMENTATION.md` for the contract. TideWM knows nothing about what
//! the program is: any shell or script can implement it.
//!
//! The run happens on a worker thread so the compositor never blocks. The
//! worker validates the answer against the request and posts the verdict
//! back through the screencast channel; [`Tide::finish_screencast_chooser`]
//! then answers the portal. Anything that goes wrong (the program is
//! missing, exits badly, times out, or says something invalid) falls back to
//! the built-in picker with a log line and a toast. A cancel from the
//! chooser is a plain cancel.
//!
//! With `screencast { chooser_ipc = true }` the same request goes to a
//! long-running shell over IPC instead of to a spawned program; see
//! [`ipc_mode`]. The answer takes the same validation and the same
//! fallbacks.

mod ipc_mode;
pub(crate) mod offer;
pub mod protocol;
mod runner;

use std::{
    cell::{Cell, RefCell},
    process::Command,
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

pub(crate) use offer::{MONITOR, VIRTUAL, WINDOW};
use protocol::{Verdict, MAX_RESPONSE_BYTES};
use runner::{CancelFlag, Limits, RunError};

use super::{PickResponse as Response, ScreencastEvent, SourceChoice};
use crate::state::Tide;

/// How a chooser run ended, as seen by the compositor thread.
pub(crate) enum Finished {
    Verdict(Verdict),
    Failed(String),
}

type Deliver = Box<dyn FnOnce(Finished) + Send>;

/// The portal request a running chooser will answer. Dropping it cancels
/// the portal request and stops the chooser.
struct Pending {
    token: u64,
    choices: Vec<SourceChoice>,
    prompt: PickerPrompt,
    response: Option<Response>,
    cancel: CancelFlag,
    /// Set when a shell answers over IPC instead of a spawned program.
    ipc: Option<ipc_mode::Awaiting>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if let Some(response) = self.response.take() {
            let _ = response.send(None);
        }
    }
}

/// At most one chooser runs at a time; a newer request replaces it.
#[derive(Default)]
pub(crate) struct Slot {
    pending: RefCell<Option<Pending>>,
    next_token: Cell<u64>,
}

impl Slot {
    fn begin(
        &self,
        choices: Vec<SourceChoice>,
        prompt: PickerPrompt,
        response: Response,
    ) -> (u64, CancelFlag) {
        self.begin_with(choices, prompt, response, None)
    }

    fn begin_with(
        &self,
        choices: Vec<SourceChoice>,
        prompt: PickerPrompt,
        response: Response,
        ipc: Option<ipc_mode::Awaiting>,
    ) -> (u64, CancelFlag) {
        let token = self.next_token.get() + 1;
        self.next_token.set(token);
        let cancel = CancelFlag::default();
        // Replacing drops the old one, which cancels it.
        *self.pending.borrow_mut() = Some(Pending {
            token,
            choices,
            prompt,
            response: Some(response),
            cancel: Arc::clone(&cancel),
            ipc,
        });
        (token, cancel)
    }

    fn take(&self, token: u64) -> Option<Pending> {
        let mut pending = self.pending.borrow_mut();
        if pending.as_ref().is_some_and(|p| p.token == token) {
            pending.take()
        } else {
            None
        }
    }

    /// Drops the pending request, cancelling it. Returns its id when it was
    /// waiting on an IPC shell, so the caller can tell the shell.
    pub(crate) fn clear(&self) -> Option<u64> {
        let pending = self.pending.take()?;
        pending.ipc.is_some().then_some(pending.token)
    }

    #[cfg(test)]
    pub(crate) fn is_pending(&self) -> bool {
        self.pending.borrow().is_some()
    }
}

/// What the portal request says besides its source types: who asks,
/// whether it wants a restore token, and whether it takes several sources.
/// The built-in picker shows the first two and always picks one source.
#[derive(Clone, Debug, Default)]
pub(crate) struct PickerPrompt {
    pub(crate) app_id: Option<String>,
    pub(crate) persist: bool,
    pub(crate) multiple: bool,
}

/// Whether a chooser request offers `region` selections: a chooser is
/// configured and declared region support (`chooser_regions`), and the
/// request allows monitors, since a region narrows one.
pub(crate) fn offers_regions(state: &Tide, source_types: u32) -> bool {
    let screencast = &state.config.screencast;
    let configured = screencast.chooser_ipc || !screencast.chooser_cmd.trim().is_empty();
    configured && screencast.chooser_regions && source_types & MONITOR != 0
}

/// The request and its response channel, handed back when no chooser took
/// the request so the built-in picker can show it.
pub(crate) struct Handoff {
    pub(crate) choices: Vec<SourceChoice>,
    pub(crate) response: Response,
    pub(crate) prompt: PickerPrompt,
}

impl Tide {
    /// Stops a chooser still running for an older request.
    pub(crate) fn cancel_screencast_chooser(&mut self) {
        let superseded = self
            .screencast
            .as_ref()
            .and_then(|screencast| screencast.chooser.clear());
        if let Some(id) = superseded {
            self.close_ipc_chooser_request(id, "superseded");
        }
    }

    /// Starts the configured chooser for a portal request. `None` means the
    /// chooser owns the request now; `Some` hands it back for the built-in
    /// picker (no chooser configured, or it could not be started).
    pub(crate) fn start_screencast_chooser(
        &mut self,
        source_types: u32,
        prompt: PickerPrompt,
        choices: Vec<SourceChoice>,
        response: Response,
    ) -> Option<Handoff> {
        if self.config.screencast.chooser_ipc {
            return self.start_ipc_chooser(source_types, prompt, choices, response);
        }
        let Some(sender) = self.screencast.as_ref().map(|s| s.sender.clone()) else {
            return Some(Handoff {
                choices,
                response,
                prompt,
            });
        };
        self.start_screencast_chooser_with(source_types, prompt, choices, response, move |token| {
            Box::new(move |result| {
                let _ = sender.send(ScreencastEvent::ChooserFinished { token, result });
            })
        })
    }

    /// [`Self::start_screencast_chooser`] with the way a finished run reaches
    /// the compositor thread supplied by the caller.
    pub(crate) fn start_screencast_chooser_with(
        &mut self,
        source_types: u32,
        prompt: PickerPrompt,
        choices: Vec<SourceChoice>,
        response: Response,
        deliver_for: impl FnOnce(u64) -> Deliver,
    ) -> Option<Handoff> {
        let cmd = self.config.screencast.chooser_cmd.trim().to_string();
        let mut argv = crate::split_command(&cmd)
            .unwrap_or_else(|| cmd.split_whitespace().map(str::to_string).collect())
            .into_iter();
        let (Some(program), Some(slot)) = (argv.next(), self.screencast.as_ref()) else {
            return Some(Handoff {
                choices,
                response,
                prompt,
            });
        };

        let mut request = offer::build_request(self, source_types, &prompt, &choices);
        let bytes = request.encode();
        let limits = Limits {
            timeout: Duration::from_millis(u64::from(self.config.screencast.chooser_timeout_ms)),
            max_line: MAX_RESPONSE_BYTES,
        };
        let mut command: Command = crate::child_command(&program);
        command.args(argv);

        let (token, cancel) = slot.chooser.begin(choices, prompt, response);
        let deliver = deliver_for(token);
        let spawned = std::thread::Builder::new()
            .name("tidewm-chooser".into())
            .spawn(move || {
                let finished = match runner::run(command, bytes, &limits, &cancel) {
                    Ok(line) => match protocol::parse_response(&line)
                        .and_then(|response| protocol::validate(&request, response))
                    {
                        Ok(verdict) => Finished::Verdict(verdict),
                        Err(err) => Finished::Failed(err.to_string()),
                    },
                    // A newer request already answered the portal.
                    Err(RunError::Cancelled) => return,
                    Err(err) => Finished::Failed(err.to_string()),
                };
                deliver(finished);
            });
        if let Err(err) = spawned {
            tracing::warn!(%err, "Could not start the screencast chooser thread");
            let mut pending = slot.chooser.take(token)?;
            return Some(Handoff {
                choices: std::mem::take(&mut pending.choices),
                response: pending.response.take()?,
                prompt: std::mem::take(&mut pending.prompt),
            });
        }
        None
    }

    /// Answers the portal from a finished chooser run, or falls back to the
    /// built-in picker when the run failed. A stale `token` is ignored.
    pub(crate) fn finish_screencast_chooser(&mut self, token: u64, result: Finished) {
        let Some(mut pending) = self
            .screencast
            .as_ref()
            .and_then(|screencast| screencast.chooser.take(token))
        else {
            return;
        };
        let prompt = std::mem::take(&mut pending.prompt);
        let (Some(response), choices) = (
            pending.response.take(),
            std::mem::take(&mut pending.choices),
        ) else {
            return;
        };
        let failure = match result {
            Finished::Verdict(Verdict::Cancelled) => {
                let _ = response.send(None);
                return;
            }
            Finished::Verdict(Verdict::Selected {
                selections,
                remember,
            }) => match offer::choices_for(self, &choices, &selections) {
                Some(mut chosen) => {
                    for choice in &mut chosen {
                        choice.remember = remember.unwrap_or(choice.remember);
                    }
                    let _ = response.send(Some(chosen));
                    return;
                }
                None => "a chosen source is no longer available".to_string(),
            },
            Finished::Failed(reason) => reason,
        };
        tracing::warn!(
            reason = %failure,
            "Screencast chooser failed; showing the built-in picker"
        );
        self.toast_chooser_failure();
        self.show_builtin_screencast_picker(choices, response, prompt);
    }

    fn toast_chooser_failure(&mut self) {
        // The failure replaces any toast on screen: it explains why the
        // picker that follows is not the one the user configured.
        if !matches!(self.session_lock, crate::state::SessionLock::Unlocked) {
            return;
        }
        self.toast = crate::toast::Toast::new(
            "Screencast chooser failed, using the built-in picker",
            crate::toast::ToastKind::Error,
            crate::ui_theme::UiTheme::from_config(&self.config),
            self.toast_output_width(),
        );
        self.request_redraw();
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
