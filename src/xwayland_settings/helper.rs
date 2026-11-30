//! The X11 side of `pin_x11_scale`: a small client on satellite's display that
//! acts as the XSETTINGS manager and keeps `Xft.dpi` in `RESOURCE_MANAGER`.
//!
//! Runs as TideWM re-executed with [`super::HELPER_FLAG`], the same way the
//! override-redirect observer does, and reads one scale per line on stdin.
//!
//! Selection takeover follows xsettingsd (`settings_manager.cc`,
//! `SettingsManager::CreateWindow` for the timestamp and
//! `SettingsManager::ManageScreen` for the grab, `SetSelectionOwner` and the
//! `MANAGER` client message). Unlike xsettingsd it does not wait for the old
//! owner's window to be destroyed: xwayland-satellite 0.8.3 keeps its
//! settings window and takes the selection back only when the owner's client
//! closes or its window is destroyed (`src/xstate/selection.rs`, the
//! `xsettings` arm of the XFixes `SelectionNotify` handler). So stopping this
//! helper hands XSETTINGS back to satellite on its own.
//!
//! Satellite rewrites `Xft.dpi` whenever its global scale changes
//! (`XState::update_global_scale`). The helper watches `PropertyNotify` on
//! the root window and writes its own value back, remembering satellite's
//! last value so it can put that back when it stops.

use std::{
    io::{self, BufRead},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use x11rb::{
    connection::Connection,
    errors::{ConnectionError, ReplyError, ReplyOrIdError},
    protocol::{
        xproto::{
            Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt,
            CreateWindowAux, EventMask, PropMode, Window, WindowClass,
        },
        Event,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use super::values::{rewrite_xft_dpi, xft_dpi_value, DpiValues, XSettings};

/// Clean stop: stdin closed.
pub(crate) const EXIT_OK: i32 = 0;
/// The X server refused a request. Restarting would hit it again.
pub(crate) const EXIT_X_ERROR: i32 = 3;
/// The connection could not be made or was lost.
pub(crate) const EXIT_LOST: i32 = 4;

enum Failure {
    X(String),
    Lost(String),
}

impl From<ConnectionError> for Failure {
    fn from(err: ConnectionError) -> Self {
        Self::Lost(err.to_string())
    }
}

impl From<ReplyError> for Failure {
    fn from(err: ReplyError) -> Self {
        match err {
            ReplyError::ConnectionError(err) => Self::Lost(err.to_string()),
            ReplyError::X11Error(err) => Self::X(format!("{err:?}")),
        }
    }
}

impl From<ReplyOrIdError> for Failure {
    fn from(err: ReplyOrIdError) -> Self {
        match err {
            ReplyOrIdError::X11Error(err) => Self::X(format!("{err:?}")),
            other => Self::Lost(other.to_string()),
        }
    }
}

impl Failure {
    fn exit(self) -> i32 {
        match self {
            Self::X(reason) => {
                eprintln!(
                    "TideWM X11 settings: X error ({reason}); X11 apps keep xwayland-satellite's DPI"
                );
                EXIT_X_ERROR
            }
            Self::Lost(reason) => {
                eprintln!("TideWM X11 settings: X connection lost ({reason})");
                EXIT_LOST
            }
        }
    }
}

struct Atoms {
    selection: Atom,
    settings: Atom,
    manager: Atom,
    net_wm_name: Atom,
    utf8_string: Atom,
}

impl Atoms {
    fn intern(conn: &RustConnection, screen: usize) -> Result<Self, Failure> {
        let intern = |name: &[u8]| -> Result<Atom, Failure> {
            Ok(conn.intern_atom(false, name)?.reply()?.atom)
        };
        Ok(Self {
            selection: intern(format!("_XSETTINGS_S{screen}").as_bytes())?,
            settings: intern(b"_XSETTINGS_SETTINGS")?,
            manager: intern(b"MANAGER")?,
            net_wm_name: intern(b"_NET_WM_NAME")?,
            utf8_string: intern(b"UTF8_STRING")?,
        })
    }
}

struct Manager {
    conn: Arc<RustConnection>,
    atoms: Atoms,
    root: Window,
    window: Window,
    /// False once another XSETTINGS manager took the selection.
    owns_settings: bool,
    settings: XSettings,
    dpi: Vec<u8>,
    /// The `Xft.dpi` value TideWM itself last wrote to `RESOURCE_MANAGER`, so
    /// a later scale change does not save TideWM's own previous value as
    /// satellite's.
    last_written_dpi: Option<Vec<u8>>,
    /// The `Xft.dpi` value someone else last wrote (satellite, normally),
    /// put back on a clean stop. `Some(None)` means there was no line.
    others_dpi: Option<Option<Vec<u8>>>,
    /// Set once the helper hands `Xft.dpi` back, so the root
    /// `PropertyNotify` of that very write is not answered with a reassert
    /// while the process exits.
    stopping: bool,
}

impl Manager {
    fn publish(&mut self, scale: f64) -> Result<(), Failure> {
        let values = DpiValues::for_scale(scale);
        self.dpi = values.resource_dpi().to_string().into_bytes();
        if self.settings.set(values) && self.owns_settings {
            self.write_settings()?;
        }
        self.reassert_dpi()?;
        self.conn.flush()?;
        Ok(())
    }

    fn write_settings(&self) -> Result<(), Failure> {
        self.conn
            .change_property8(
                PropMode::REPLACE,
                self.window,
                self.atoms.settings,
                self.atoms.settings,
                &self.settings.encode(),
            )?
            .check()?;
        Ok(())
    }

    fn read_resources(&self) -> Result<Option<Vec<u8>>, Failure> {
        let reply = self
            .conn
            .get_property(
                false,
                self.root,
                AtomEnum::RESOURCE_MANAGER,
                AtomEnum::STRING,
                0,
                u32::MAX,
            )?
            .reply()?;
        if reply.type_ == u32::from(AtomEnum::NONE) {
            Ok(Some(Vec::new()))
        } else if reply.type_ == u32::from(AtomEnum::STRING) {
            Ok(Some(reply.value))
        } else {
            // Same refusal as satellite's `update_xft_dpi_resource`.
            eprintln!("TideWM X11 settings: RESOURCE_MANAGER has an unexpected type, leaving it");
            Ok(None)
        }
    }

    fn write_resources(&self, resources: &[u8]) -> Result<(), Failure> {
        self.conn
            .change_property8(
                PropMode::REPLACE,
                self.root,
                AtomEnum::RESOURCE_MANAGER,
                AtomEnum::STRING,
                resources,
            )?
            .check()?;
        Ok(())
    }

    /// Writes TideWM's `Xft.dpi` unless the database already holds it, and
    /// records the value it replaces when that value was not written by TideWM.
    /// Comparing first keeps the helper's own write from echoing back into
    /// another write.
    fn reassert_dpi(&mut self) -> Result<(), Failure> {
        if self.stopping {
            return Ok(());
        }
        let Some(resources) = self.read_resources()? else {
            return Ok(());
        };
        let current = xft_dpi_value(&resources);
        if current == Some(self.dpi.as_slice()) {
            return Ok(());
        }
        if should_remember_other_dpi(current, self.last_written_dpi.as_deref()) {
            self.others_dpi = Some(current.map(<[u8]>::to_vec));
        }
        self.write_resources(&rewrite_xft_dpi(&resources, Some(&self.dpi)))?;
        self.last_written_dpi = Some(self.dpi.clone());
        Ok(())
    }

    /// Puts back the value TideWM replaced, if TideWM's is still there.
    fn restore_dpi(&mut self) -> Result<(), Failure> {
        self.stopping = true;
        let Some(previous) = self.others_dpi.take() else {
            return Ok(());
        };
        let Some(resources) = self.read_resources()? else {
            return Ok(());
        };
        if xft_dpi_value(&resources) == Some(self.dpi.as_slice()) {
            self.write_resources(&rewrite_xft_dpi(&resources, previous.as_deref()))?;
        }
        self.conn.flush()?;
        Ok(())
    }
}

/// Whether `current` came from another client (not TideWM's own last write)
/// and should be saved as the value to restore on stop.
fn should_remember_other_dpi(current: Option<&[u8]>, last_written: Option<&[u8]>) -> bool {
    last_written.is_none_or(|written| current != Some(written))
}

fn lock(manager: &Mutex<Manager>) -> MutexGuard<'_, Manager> {
    manager
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn parse_scale(line: &str) -> Option<f64> {
    line.trim()
        .parse::<f64>()
        .ok()
        .filter(|scale| scale.is_finite() && *scale > 0.0)
}

/// Entry point for the helper process. Returns the exit code.
pub(crate) fn run() -> i32 {
    let mut stdin = io::stdin().lock();
    let mut line = String::new();
    // The compositor writes the first scale right after spawning.
    let scale = match stdin.read_line(&mut line) {
        Ok(read) if read > 0 => parse_scale(&line),
        _ => None,
    };
    let Some(scale) = scale else {
        return EXIT_OK;
    };
    drop(stdin);

    let manager = match start(scale) {
        Ok(manager) => Arc::new(Mutex::new(manager)),
        Err(failure) => return failure.exit(),
    };
    let conn = lock(&manager).conn.clone();

    let reader = manager.clone();
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let Some(scale) = parse_scale(&line) else {
                continue;
            };
            if let Err(failure) = lock(&reader).publish(scale) {
                std::process::exit(failure.exit());
            }
        }
        // The compositor closed stdin: `pin_x11_scale` was turned off, or
        // satellite went away. Hand Xft.dpi back before leaving;
        // closing the connection hands XSETTINGS back to satellite.
        let code = match lock(&reader).restore_dpi() {
            Ok(()) => EXIT_OK,
            Err(failure) => failure.exit(),
        };
        std::process::exit(code);
    });

    loop {
        let event = match conn.wait_for_event() {
            Ok(event) => event,
            Err(err) => return Failure::from(err).exit(),
        };
        let result = match event {
            // A new value or a deleted database (`xrdb -remove`): either
            // way, put Xft.dpi back.
            Event::PropertyNotify(event) if event.atom == u32::from(AtomEnum::RESOURCE_MANAGER) => {
                let mut manager = lock(&manager);
                if event.window != manager.root {
                    continue;
                }
                manager
                    .reassert_dpi()
                    .and_then(|()| Ok(manager.conn.flush()?))
            }
            Event::SelectionClear(event) => {
                let mut manager = lock(&manager);
                if event.selection == manager.atoms.selection && manager.owns_settings {
                    // Get out of the way of another manager, as satellite
                    // and xsettingsd do. Xft.dpi stays pinned.
                    eprintln!(
                        "TideWM X11 settings: another XSETTINGS manager took over; leaving it"
                    );
                    manager.owns_settings = false;
                }
                Ok(())
            }
            Event::Error(err) => Err(Failure::X(format!("{err:?}"))),
            _ => Ok(()),
        };
        if let Err(failure) = result {
            return failure.exit();
        }
    }
}

fn start(scale: f64) -> Result<Manager, Failure> {
    let (conn, screen) =
        crate::x11_overlay::connect_with_retry().map_err(|err| Failure::Lost(err.to_string()))?;
    // Xwayland may reset right after satellite starts it, which drops every
    // client. Wait out that window the same way the overlay observer does.
    std::thread::sleep(Duration::from_millis(500));
    let conn = Arc::new(conn);
    let root = conn.setup().roots[screen].root;
    let atoms = Atoms::intern(&conn, screen)?;

    // xsettingsd `CreateWindow`: a 1x1 override-redirect window, and a
    // property change on it to learn a server timestamp for MANAGER.
    let window = conn.generate_id()?;
    conn.create_window(
        0,
        window,
        root,
        -1,
        -1,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        x11rb::COPY_FROM_PARENT,
        &CreateWindowAux::new()
            .override_redirect(1)
            .event_mask(EventMask::PROPERTY_CHANGE),
    )?
    .check()?;
    conn.change_property8(
        PropMode::REPLACE,
        window,
        atoms.net_wm_name,
        atoms.utf8_string,
        b"TideWM XSETTINGS",
    )?
    .check()?;
    let timestamp = loop {
        match conn.wait_for_event()? {
            Event::PropertyNotify(event) if event.window == window => break event.time,
            Event::Error(err) => return Err(Failure::X(format!("{err:?}"))),
            _ => {}
        }
    };

    let mut manager = Manager {
        conn: conn.clone(),
        settings: XSettings::new(DpiValues::for_scale(scale)),
        dpi: DpiValues::for_scale(scale)
            .resource_dpi()
            .to_string()
            .into_bytes(),
        atoms,
        root,
        window,
        owns_settings: false,
        last_written_dpi: None,
        others_dpi: None,
        stopping: false,
    };
    manager.write_settings()?;
    manager.owns_settings = take_selection(&manager, timestamp)?;

    // Root PropertyChange: satellite's Xft.dpi rewrites arrive here.
    conn.change_window_attributes(
        root,
        &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )?
    .check()?;
    manager.reassert_dpi()?;
    conn.flush()?;
    Ok(manager)
}

/// xsettingsd `ManageScreen`, minus the wait for the old owner's window.
fn take_selection(manager: &Manager, timestamp: u32) -> Result<bool, Failure> {
    let conn = &manager.conn;
    let selection = manager.atoms.selection;
    conn.grab_server()?;
    let taken = conn
        .set_selection_owner(manager.window, selection, x11rb::CURRENT_TIME)
        .map_err(Failure::from)
        .and_then(|cookie| Ok(cookie.check()?));
    conn.ungrab_server()?;
    taken?;
    let owner = conn.get_selection_owner(selection)?.reply()?.owner;
    if owner != manager.window {
        eprintln!(
            "TideWM X11 settings: could not own the XSETTINGS selection; only Xft.dpi is set"
        );
        return Ok(false);
    }
    let message = ClientMessageEvent::new(
        32,
        manager.root,
        manager.atoms.manager,
        [timestamp, selection, manager.window, 0, 0],
    );
    conn.send_event(false, manager.root, EventMask::STRUCTURE_NOTIFY, message)?
        .check()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::{parse_scale, should_remember_other_dpi};

    #[test]
    fn scale_lines_must_be_positive_finite_numbers() {
        assert_eq!(parse_scale("1.25\n"), Some(1.25));
        assert_eq!(parse_scale(" 2 "), Some(2.0));
        for bad in ["", "0", "-1", "NaN", "inf", "max"] {
            assert_eq!(parse_scale(bad), None, "{bad}");
        }
    }

    #[test]
    fn remembers_other_dpi_only_when_not_written_by_tidewm() {
        // Before TideWM writes anything, both a value and an absent line are remembered.
        assert!(should_remember_other_dpi(Some(b"96".as_slice()), None));
        assert!(should_remember_other_dpi(None, None));
        // Updating TideWM's own pinned DPI must not overwrite satellite's saved value.
        assert!(!should_remember_other_dpi(
            Some(b"120".as_slice()),
            Some(b"120".as_slice()),
        ));
        // A value written by satellite (or a removed database) is remembered.
        assert!(should_remember_other_dpi(
            Some(b"108".as_slice()),
            Some(b"120".as_slice()),
        ));
        assert!(should_remember_other_dpi(None, Some(b"120".as_slice())));
    }
}
