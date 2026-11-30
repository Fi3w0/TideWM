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
    process::{Child, ChildStdin, Stdio},
};

use crate::Smallvil;

/// Internal argv marker used to re-exec TideWM as the settings helper.
pub(crate) const HELPER_FLAG: &str = "--x11-settings-helper";

/// Helper restarts allowed per satellite instance after a lost connection.
const MAX_RESTARTS: u32 = 3;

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
    stdin: ChildStdin,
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
}

impl X11SettingsState {
    /// Brings the helper in line with satellite and the wanted scale. Cheap
    /// when nothing changed, so it runs after every loop dispatch.
    fn sync(&mut self, satellite: Option<Satellite>, enabled: bool, scale: Option<f64>) {
        if self.satellite != satellite {
            self.stop();
            self.satellite = satellite;
            self.restarts = 0;
            self.gave_up = false;
        }
        let Some(display) = self.satellite.as_ref().map(|s| s.display.clone()) else {
            return;
        };
        if !enabled {
            self.stop();
            self.restarts = 0;
            self.gave_up = false;
            return;
        }
        let Some(scale) = scale else {
            return;
        };
        let Some(helper) = self.helper.as_mut() else {
            if !self.gave_up {
                self.helper = start(&display, scale);
            }
            return;
        };
        let values = values::DpiValues::for_scale(scale);
        if helper.sent == values {
            return;
        }
        if let Err(err) = writeln!(helper.stdin, "{scale}") {
            tracing::debug!(%err, "X11 settings helper stopped reading");
            self.stop();
            return;
        }
        helper.sent = values;
        tracing::debug!(scale, "X11 apps scale updated");
    }

    /// SIGCHLD: notices a helper that exited on its own.
    fn reap(&mut self) {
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
        match status.code() {
            Some(helper::EXIT_OK) => {}
            Some(helper::EXIT_X_ERROR) => {
                tracing::warn!("X11 settings helper hit an X error; X11 apps keep satellite's DPI");
                self.gave_up = true;
            }
            _ if self.restarts >= MAX_RESTARTS => {
                tracing::warn!(
                    ?status,
                    "X11 settings helper keeps exiting; X11 apps keep satellite's DPI"
                );
                self.gave_up = true;
            }
            _ => {
                self.restarts += 1;
                tracing::debug!(?status, "X11 settings helper exited; restarting it");
            }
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
        crate::track_child(child);
        return None;
    };
    if let Err(err) = writeln!(stdin, "{scale}") {
        tracing::warn!(%err, "Could not reach the X11 settings helper");
        let _ = child.kill();
        crate::track_child(child);
        return None;
    }
    tracing::info!(
        pid = child.id(),
        display = %display_name,
        scale,
        "Pinned the X11 apps scale"
    );
    Some(Helper {
        child,
        stdin,
        sent: values::DpiValues::for_scale(scale),
    })
}

impl Smallvil {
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
}
