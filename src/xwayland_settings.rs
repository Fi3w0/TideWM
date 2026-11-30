//! One UI scale for every X11 app.
//!
//! xwayland-satellite shows X11 windows at native pixels and tells X11
//! toolkits how big to draw through one global value: `Xft.dpi` in the root
//! `RESOURCE_MANAGER` plus the XSETTINGS `Xft/DPI`,
//! `Gdk/WindowScalingFactor` and `Gdk/UnscaledDPI`. Satellite 0.8.3 takes
//! that value from the smallest output scale, so on a 1.0 + 1.25 desk every
//! DPI-aware X11 app draws at 1x and looks small on the 1.25 monitor.
//!
//! TideWM instead publishes the largest output scale, the value KWin picks
//! (`src/workspace.cpp`, `Workspace::updateXwaylandScale`) and that Plasma
//! turns into `Xft.dpi` (`startkde/kded-x11/configurator/configurator.cpp`,
//! `Configurator::sync`). A helper child owns the XSETTINGS selection and
//! keeps `Xft.dpi` there (see `helper.rs`). `xwayland { pin_x11_scale =
//! false }` leaves satellite's own value in place.
//!
//! The compositor side here only decides the scale, starts the helper on
//! satellite's display, writes each new scale to the helper's stdin, and
//! stops it (closing stdin) when satellite goes away or the option is off.

mod helper;
mod values;

use std::{
    io::Write,
    process::{Child, ChildStdin, ExitStatus, Stdio},
    time::{Duration, Instant},
};

use crate::Tide;

/// Internal argv marker used to re-exec TideWM as the settings helper.
pub(crate) const HELPER_FLAG: &str = "--x11-settings-helper";

/// Helper restarts allowed per satellite instance after a failed start or
/// unexpected exit.
const MAX_RESTARTS: u32 = 3;

/// Minimum wait between helper start attempts after a failure or exit.
const RESTART_BACKOFF: Duration = Duration::from_secs(3);

/// Runs the helper process. Invoked only through [`HELPER_FLAG`].
pub(crate) fn run_helper() -> i32 {
    helper::run()
}

/// The scale X11 apps are told about: the largest scale among `scales`.
/// `None` when there is no usable output, so the last value stays.
pub(crate) fn x11_scale(scales: impl IntoIterator<Item = f64>) -> Option<f64> {
    scales
        .into_iter()
        .filter(|scale| scale.is_finite() && *scale > 0.0)
        .reduce(f64::max)
}

struct Helper {
    child: Child,
    /// `None` once writing to stdin failed and we are waiting for `reap` to
    /// collect the child's exit status.
    stdin: Option<ChildStdin>,
    sent: values::DpiValues,
}

/// The satellite instance a helper belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Satellite {
    pid: i32,
    display: String,
}

#[derive(Default)]
pub(crate) struct X11SettingsState {
    helper: Option<Helper>,
    satellite: Option<Satellite>,
    restarts: u32,
    /// Set after an X error or too many restarts; cleared for a new
    /// satellite or when the option is turned off and on again.
    gave_up: bool,
    /// Earliest time the next start attempt may run after a failure or exit.
    retry_after: Option<Instant>,
}

impl X11SettingsState {
    /// Brings the helper in line with satellite and the wanted scale. Cheap
    /// when nothing changed, so it runs after every loop dispatch.
    fn sync(&mut self, satellite: Option<Satellite>, enabled: bool, scale: Option<f64>) {
        self.sync_at(satellite, enabled, scale, Instant::now(), start);
    }

    fn sync_at(
        &mut self,
        satellite: Option<Satellite>,
        enabled: bool,
        scale: Option<f64>,
        now: Instant,
        starter: impl FnOnce(&str, f64) -> Option<Helper>,
    ) {
        if self.satellite != satellite {
            self.stop();
            self.satellite = satellite;
            self.restarts = 0;
            self.gave_up = false;
            self.retry_after = None;
        }
        let Some(display) = self.satellite.as_ref().map(|s| s.display.clone()) else {
            return;
        };
        if !enabled {
            self.stop();
            self.restarts = 0;
            self.gave_up = false;
            self.retry_after = None;
            return;
        }
        let Some(scale) = scale else {
            return;
        };
        if self
            .helper
            .as_ref()
            .is_some_and(|helper| helper.stdin.is_none())
        {
            self.reap_at(now);
            if self.helper.is_some() {
                return;
            }
        }
        let Some(helper) = self.helper.as_mut() else {
            if self.gave_up || self.retry_after.is_some_and(|deadline| now < deadline) {
                return;
            }
            match starter(&display, scale) {
                Some(helper) => {
                    let failed_write = helper.stdin.is_none();
                    self.helper = Some(helper);
                    if failed_write {
                        self.reap_at(now);
                    }
                }
                None => self.record_failure(now, None),
            }
            return;
        };
        let values = values::DpiValues::for_scale(scale);
        if helper.sent == values {
            return;
        }
        let write_result = helper
            .stdin
            .as_mut()
            .map(|stdin| writeln!(stdin, "{scale}"));
        match write_result {
            Some(Ok(())) => {
                helper.sent = values;
                tracing::debug!(scale, "X11 apps scale updated");
            }
            Some(Err(err)) => {
                tracing::debug!(%err, "X11 settings helper stopped reading");
                helper.stdin = None;
                self.reap_at(now);
            }
            None => {}
        }
    }

    /// SIGCHLD: notices a helper that exited on its own.
    fn reap(&mut self) {
        self.reap_at(Instant::now());
    }

    fn reap_at(&mut self, now: Instant) {
        let Some(helper) = self.helper.as_mut() else {
            return;
        };
        let status = match helper.child.try_wait() {
            Ok(None) => return,
            Ok(Some(status)) => status,
            Err(err) => {
                tracing::debug!(%err, "Could not poll the X11 settings helper");
                return;
            }
        };
        self.helper = None;
        self.handle_exit(status, now);
    }

    fn handle_exit(&mut self, status: ExitStatus, now: Instant) {
        match status.code() {
            Some(helper::EXIT_X_ERROR) => {
                tracing::warn!("X11 settings helper hit an X error; X11 apps keep satellite's DPI");
                self.gave_up = true;
                self.retry_after = None;
            }
            _ => self.record_failure(now, Some(status)),
        }
    }

    fn record_failure(&mut self, now: Instant, status: Option<ExitStatus>) {
        if self.restarts >= MAX_RESTARTS {
            tracing::warn!(
                ?status,
                "X11 settings helper keeps failing; X11 apps keep satellite's DPI"
            );
            self.gave_up = true;
            self.retry_after = None;
        } else {
            self.restarts += 1;
            self.retry_after = Some(now + RESTART_BACKOFF);
            tracing::debug!(
                ?status,
                restarts = self.restarts,
                "X11 settings helper failed; backing off before restart"
            );
        }
    }

    /// Closes the helper's stdin so it restores satellite's `Xft.dpi` and
    /// exits; the shared child reaper collects it.
    fn stop(&mut self) {
        if let Some(Helper { child, stdin, .. }) = self.helper.take() {
            drop(stdin);
            crate::track_child(child);
        }
    }
}

fn start(display_name: &str, scale: f64) -> Option<Helper> {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => {
            tracing::warn!(%err, "Could not resolve TideWM executable for the X11 settings helper");
            return None;
        }
    };
    let mut command = crate::child_command(exe);
    crate::x11_overlay::die_with_parent(&mut command);
    command
        .arg(HELPER_FLAG)
        .env("DISPLAY", display_name)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            tracing::warn!(%err, "Could not start the X11 settings helper");
            return None;
        }
    };
    let Some(mut stdin) = child.stdin.take() else {
        let _ = child.kill();
        return Some(Helper {
            child,
            stdin: None,
            sent: values::DpiValues::for_scale(scale),
        });
    };
    if let Err(err) = writeln!(stdin, "{scale}") {
        tracing::warn!(%err, "Could not reach the X11 settings helper");
        drop(stdin);
        let _ = child.kill();
        return Some(Helper {
            child,
            stdin: None,
            sent: values::DpiValues::for_scale(scale),
        });
    }
    tracing::info!(
        pid = child.id(),
        display = %display_name,
        scale,
        "Pinned the X11 apps scale"
    );
    Some(Helper {
        child,
        stdin: Some(stdin),
        sent: values::DpiValues::for_scale(scale),
    })
}

impl Tide {
    /// Keeps the X11 apps scale on the largest output scale. Called after
    /// every event loop dispatch, which covers output hotplug, scale
    /// changes, config reloads and satellite exiting.
    pub(crate) fn sync_x11_settings(&mut self) {
        let satellite = self
            .xwayland_satellite_pid
            .zip(self.xwayland_display.clone())
            .map(|(pid, display)| Satellite { pid, display });
        let scale = x11_scale(
            self.space
                .outputs()
                .map(|output| output.current_scale().fractional_scale()),
        );
        self.x11_settings
            .sync(satellite, self.config.xwayland.pin_x11_scale, scale);
    }

    /// SIGCHLD hook for the settings helper.
    pub(crate) fn reap_x11_settings(&mut self) {
        self.x11_settings.reap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_output_scale_wins() {
        assert_eq!(x11_scale([1.0, 1.25]), Some(1.25));
        assert_eq!(x11_scale([2.0, 1.0, 1.5]), Some(2.0));
        assert_eq!(x11_scale([1.0]), Some(1.0));
        // No output (all unplugged) keeps the last value.
        assert_eq!(x11_scale([]), None);
        assert_eq!(x11_scale([f64::NAN, 0.0, 1.5]), Some(1.5));
    }

    #[test]
    fn no_satellite_or_turned_off_never_starts_a_helper() {
        let mut state = X11SettingsState::default();
        state.sync(None, true, Some(1.25));
        assert!(state.helper.is_none());

        let satellite = Satellite {
            pid: i32::MAX,
            display: ":tidewm-test".into(),
        };
        state.sync(Some(satellite.clone()), false, Some(1.25));
        assert!(state.helper.is_none());
        assert_eq!(state.satellite, Some(satellite));
    }

    #[test]
    fn failed_starts_back_off_and_give_up_after_max_restarts() {
        let mut state = X11SettingsState::default();
        let satellite = Satellite {
            pid: 42,
            display: ":tidewm-test".into(),
        };
        let mut now = Instant::now();
        let mut attempts = 0;

        for expected in 1..=MAX_RESTARTS {
            state.sync_at(Some(satellite.clone()), true, Some(1.25), now, |_, _| {
                attempts += 1;
                None
            });
            assert_eq!(attempts, expected);
            assert_eq!(state.restarts, expected);
            assert!(!state.gave_up);

            // Within the backoff window no retry happens.
            state.sync_at(
                Some(satellite.clone()),
                true,
                Some(1.25),
                now + Duration::from_secs(1),
                |_, _| {
                    attempts += 1;
                    None
                },
            );
            assert_eq!(attempts, expected);

            now += RESTART_BACKOFF;
        }

        // One more failure exhausts MAX_RESTARTS and gives up.
        state.sync_at(Some(satellite.clone()), true, Some(1.25), now, |_, _| {
            attempts += 1;
            None
        });
        assert_eq!(attempts, MAX_RESTARTS + 1);
        assert!(state.gave_up);

        now += RESTART_BACKOFF;
        state.sync_at(Some(satellite.clone()), true, Some(1.25), now, |_, _| {
            attempts += 1;
            None
        });
        assert_eq!(attempts, MAX_RESTARTS + 1);
    }

    #[test]
    fn unexpected_exit_ok_counts_against_restarts_and_backs_off() {
        use std::os::unix::process::ExitStatusExt;

        let mut state = X11SettingsState::default();
        let now = Instant::now();
        let ok_status = ExitStatus::from_raw(0);

        for expected in 1..=MAX_RESTARTS {
            state.handle_exit(ok_status, now);
            assert_eq!(state.restarts, expected);
            assert!(!state.gave_up);
            assert_eq!(state.retry_after, Some(now + RESTART_BACKOFF));
        }

        state.handle_exit(ok_status, now);
        assert!(state.gave_up);
        assert!(state.retry_after.is_none());

        // An X error gives up immediately without waiting for MAX_RESTARTS.
        let mut x_err_state = X11SettingsState::default();
        x_err_state.handle_exit(ExitStatus::from_raw(helper::EXIT_X_ERROR << 8), now);
        assert!(x_err_state.gave_up);
        assert!(x_err_state.retry_after.is_none());
    }
}
